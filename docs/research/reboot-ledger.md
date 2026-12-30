# 续装中断后重读注册表账本（B137）

> 以下实测和输出来自 `e49210e3`。合入当前树后重跑的范围见第 1 批夜报。

微软 [MoveFileExW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw) 说明了延后删除、改名的登记位置和执行次序。
[真 Windows Server 2025 的答案](../../tools/nt-answers/reboot.windows-2025.txt)里，删除已有和不存在的名字都能登记，允许覆盖的目标前面有感叹号。
如何接续做到一半的操作，按底座自己的[注册表账本](../adr/0318-one-registry-as-a-ledger.md)和[重启续装第 3 条](../adr/0321-restart-when-nothing-is-running.md)核对。真机题只问到登记。

[上次的中断测试](reboot.md#断点盘符和故意改错)在同一个内存注册表上重试。这次在[宿主单元测试](../../base/crates/host/src/reboot.rs)里让登记、执行、接手、收尾分别打开同一份 `registry.ledger`。
每次新建注册表，种子里有 Session Manager 键，没有待办值。重开后能读出清单，才算登记成功。收尾再开一次，要求清单、`reboot.todo` 和 `reboot.drives` 都已去掉，且无文件再动。

## 怎么看有没有做重或漏做

| 情形 | 要看到什么 |
|---|---|
| 一次覆盖，在五处分别停下 | 刚抄好时登记项还在。取走清单、记下文件身份后，目标仍是旧版，临时文件是新版。改名后和收尾时，目标已是新版。每次接手后再放同名新稿，都要保住。 |
| 先后登记两张逐字相同的删除清单 | 第一张删完第一项后中断，在原名放新稿再登记。代为收尾的子进程只完成第一张，第二张仍能逐字读回。等到下一次全新开门，第二张才删新稿。 |
| 记下删除对象后中断 | 原件还在就删。原件移到别处、原名来了新稿，两份都要留。记下时没有文件、接手时才有的也要留。三次都要继续完成下一项改名。 |
| 第二条进度只剩 1、20、39 字节 | 第一条已经换好，原名放新稿。重新补记第二条后立即再停，进度本须与截短前逐字节相同。再开后第二项删除、第三项改名都完成，新稿仍在。 |
| 非空目录占住草稿名 | 建本失败后核对清单原文和两份文件。挪开目录再开，换好新版，目录里的原件仍在。 |

## 实测

两种架构都跑了上面五项。另在 arm64 的独立副本中同时故意改错三处，单跑三道新题，得到以下输出。

```text
test reboot::tests::a_blocked_draft_leaves_the_list_for_the_next_open ... FAILED
test reboot::tests::a_torn_note_is_rewritten_before_the_next_move ... FAILED
test reboot::tests::resuming_a_delete_recognizes_the_original_file ... FAILED
test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 776 filtered out; finished in 0.06s
```

- 草稿建不成也撤登记，重开读到 `left: None`。
- 在残段后面追加，第一轮 `只留下 1 字节` 就查出整本内容不一致。
- 该跳过的删除只要原名有人用就再做一次，结果只剩 `{"app": "新版", "另存": "原件"}`，少了 `"旧稿": "新稿"`。

工作树没有改动运行时代码。以下为宿主 reboot、hive 和 NT reboot、registry 的结果。两边都跳过 400 线程的题，x86_64 另有一个默认忽略的手动计时题。

| 架构 | 宿主 | NT |
|---|---|---|
| aarch64 | 36 过，0 败 | 47 过，0 败 |
| x86_64 | 38 过，0 败，1 忽略 | 47 过，0 败 |

另跑了默认忽略的计时题，`test hive::tests::cost_of_an_empty_day ... ok`。本轮只改测试，未作性能比较。
日志里的 `Permission denied (os error 13)` 来自原有的账本压缩题，它把自己的临时目录设成只读，再确认旧账可用。

```bash
set -e
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p "$CARGO_TARGET_DIR"
h=$(mktemp -d "$CARGO_TARGET_DIR/ledger.XXXXXX")
trap 'rm -rf "${h:?}"' EXIT
unset KEAINIE_BASE_HOME
export KEAINIE_HOME="$h" TMPDIR="$h" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
cd base
for arch in aarch64 x86_64; do
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- reboot:: hive:: --skip one_of_many_goes_on_with_what_was_left --test-threads=1
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- reboot:: registry:: --test-threads=1
done
```

## 沙盒外复测

单元测试在同一进程里顺序关账、开账，用返回错误和截短进度本模拟中断。未验真实断电、盘满、跨进程争用或打开时的并发改名。

在可读系统字体、能跑配套底座的测试机上，从带 `rt` 的仓库根运行下面这段。用 [M10 的小程序](../../tools/milestones/install/restart.c)登记两组共 14 件，另开进程遇到占位目录应保留原件，移开后连续两次检查都应答「不对的 0 个，单子空了」。只试顺序接手，不触发系统重启。

```sh
set -eu
mkdir -p target-cx
h=$(mktemp -d "$PWD/target-cx/reopen.XXXXXX")
trap 'rm -rf "${h:?}"' EXIT
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export TMPDIR="$h" KEAINIE_HOME="$h/home" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir "$KEAINIE_HOME"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
(cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host)
x86_64-w64-mingw32-gcc -O1 -static -municode -o "$h/restart.exe" tools/milestones/install/restart.c -ladvapi32 -luser32
run_restart_case() {
    "$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$h/restart.exe" "$@" </dev/null
}
run_restart_case list 2
d="$KEAINIE_HOME/base"
mkdir "$d/reboot.new"
printf keep > "$d/reboot.new/mine"
run_restart_case
test "$(cat "$d/drive_c/捏捏重启/0 app.exe")" = old
test "$(cat "$d/drive_c/捏捏重启/0 新")" = new
mv "$d/reboot.new" "$h/saved"
for i in 1 2; do
    answer=$(run_restart_case check 2)
    printf '%s\n' "$answer"
    test "$(printf %s "$answer" | tr -d '\r')" = "不对的 0 个，单子空了"
done
test "$(cat "$h/saved/mine")" = keep
test ! -e "$d/reboot.todo" && test ! -e "$d/reboot.drives"
```
