# 多选建盘时盘符被占（B171）

2026-12-28。Server 2025 的 [dragreal](../../tools/nt-answers/dragreal/windows-2025.tsv) 在 Enter 和 Drop 都答 `files=2`，
[drives](../../tools/nt-answers/drives/windows-2025.tsv) 的 added_type 和 removed_type 分别答 `mask=1` 和 `mask=0`。
Mac 上怎样处理已经建好的共享由 [ADR 0327 第三条](../adr/0327-file-drop.md) 和 [ADR 0350 第三条](../adr/0350-file-panels.md) 定。
同环境的程序可能已经在用它。后面一项失败就停止，整批不交，前面的可写共享保留。

## 这次查哪一步

[建盘前复查](drive-changes.md)的第二盘断链在整批核对前已经存在，应当连第一盘都不建。
这次按 Apple symlinkat(2)，在[单个盘符最后查空后](../../base/crates/host/src/calls/file_drop/paths.rs)才写入同名链接。
[测试夹具](../../base/crates/host/src/calls/file_drop/paths/fixture.rs)只在单测中编译。当前线程按计划抢一次盘符，调用原有建链方法，系统实际返回错误。
面板、拖入和换盘题共用一个隔离流程，每题单开临时家，子进程写完题名才算跑到，父进程收尾。
换盘题已去掉忽略标记。改前 aarch64 的路径和原面板序列共 21 过、3 忽略，共用夹具后 22 过、2 忽略，再加下面两题。

- [面板](../../base/crates/host/src/calls/panels.rs)按 0435 的 40 字节头选三处文件。X 被另一个含同名文稿的目录占用。
  第一次状态为 2，过滤器仍为 1，128 个 UTF-16 单元仍全为 0xa55a，取第二次没有旧答复。盘符目录只有 Y 和 X。
  重选状态为 3，过滤器为 2，顺序为 Y、W、V，逐字核对路径和双零结尾。Y 链接文件号没变，X 和 W 上的二.txt 分别读回「别处」和「乙」。
- [拖入](../../base/crates/host/src/calls/file_drop/paths/nested.rs)选三处新文件和 S 盘原件，四份同名、内容不同。
  用断链占号，核对原计划不能再次提交，同次拖动不能换名再交。重拖才可换名，核对每个盘的链接原文，按给出的顺序读回四份内容。

| 占号时机 | 已建新盘 | 重拖盘序 |
|---|---|---|
| 写 Y 时 | 无 | X、W、V、S |
| 写 X 时 | Y | Y、W、V、S |
| 写 W 时 | Y、X | Y、X、V、S |

## 验证

临时把建链出错后的停止改成继续。aarch64 拖入首次冲突后有 4 项，面板有 3 项，两题都应当只有 2 项。
得到 `test result: FAILED. 0 passed; 2 failed`，已撤销这处故意改错。正式运行逻辑不变。
两种架构各跑十轮 [sequence](../../base/tests/panels.mk)，每轮四题、四次同名冲突，均得到以下输出。

~~~text
底座：给拖入文件分配盘符失败：File exists (os error 17)
第二盘占用 (false, 1)，转向 (false, 0)，换目录 (false, 0)
面板第二盘占号，首次取消，重选 Y W V，X 原件保留
test result: ok. 4 passed; 0 failed; 0 ignored
~~~

## 沙盒外复测

在有两个 Rust 目标、两套 MinGW 和配套 rt 的 Mac 验收副本根目录运行。取消本轮只查测试文件所在卷的限制，
复跑隔离题后再用两种位数的[面板原卷](../../base/tests/panels-pe.py)验正常路径。原卷不会主动占号。
完整启动会扫描工作目录外的字体，本轮未跑 PE。没有实测真实面板、访达、外接卷、盘满或另一进程并发建盘。
同线程确定次序不能推算并发冲突概率。程序收到名字后仍可能换件。

~~~bash
set -eu
unset KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_BASE_PANEL_TEST KEAINIE_BASE_BATCH KEAINIE_BASE_HOME
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/drive-check.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/managed" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/user" "$work/trash"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib --no-run) >"$work/build" 2>&1 || { cat "$work/build"; exit 1; }
    bin=$(sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))$/\1/p' "$work/build")
    test -x "$bin"
    HOME="$work/user" make -j 3 -f base/tests/panels.mk sequence BIN="$bin" >"$work/log" 2>&1 || { cat "$work/log"; exit 1; }
    grep '4 passed; 0 failed' "$work/log"
    test "$(grep -c 'os error 17' "$work/log")" -eq 4
done
make -j 1 -f base/tests/panels.mk pe
~~~
