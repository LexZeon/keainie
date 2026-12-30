# 重启换文件时，记下名字再打开，中间换了一份

> 这里记录的是原分支的实测。本次合入和复测见第 1 批夜报。

[微软 MoveFileExW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw) 规定延迟操作按登记顺序做。
[真 Windows Server 2025 的答卷](../../tools/nt-answers/reboot.windows-2025.txt)里删除的目标为空，允许覆盖的目标以 `!` 开头。
真机题只问到登记。[ADR 0321 第 3、4 条](../adr/0321-restart-when-nothing-is-running.md)规定底座怎么认出没做完的那一笔，做不成继续下一笔。
这里验的是这条本地约定。没有推断 Windows 开机时碰到换件会怎样。

## 原来漏在哪里

`Here::walk` 查了名字，把文件号和创建时间写入 `reboot.todo`，等它落盘，再开源文件。
如果这时另一个程序把自己的文件存到这个名字上，按名字打开会拿到新文件。即使刚从中断接手、做过一次身份核对，核对到打开之间也有这个空当。
在现成的 `At::Noted(0)` 把 temp 改名为 saved，再写一份内容为「用户」的 temp。改前 ARM 结果如下。

```text
test reboot::tests::deletion_leaves_a_newcomer_after_note ... FAILED
  left: {"app": "旧版", "saved": "待换"}
test reboot::tests::replacement_leaves_a_newcomer_after_note ... FAILED
  left: {"app": "用户", "saved": "待换"}
```

依据 Apple fstat(2)，现在从实际打开的句柄取文件号和创建时间，和记下的源文件核对。在这次打开期间还能比设备号。
对不上走原件已不在的分支，既不设关时删，也不把新文件挪给旧程序。MacFile 和打开文件的代码合用一处 fstat，保留各自的错误转换。
旧单子只给创建时间留八个字节，纳秒数保留低 64 位，与发布版一致。用微软 FILETIME 起点 1601 年加 1 纳秒构造 Mac 时间，检查调试版也能记。

## 断开再接上

每次用新建的注册表从 [磁盘账本](../adr/0318-one-registry-as-a-ledger.md)接上。先记一次没有待办，登记后必须失效。
两种换件各测初次做、记完身份中断后再做。核对三份内容、后面的 last 确实删掉、登记项和两个临时文件都已清。
普通覆盖另停五次，每次只停在一处。中断后先查文件和重新读出的登记项，再接手，做完再次从磁盘核对。

| 停下的位置 | 注册表里还有单子 | app 的内容 | 接手后 |
|---|---|---|---|
| 刚抄好单子 | 有，逐字节相同 | 旧 | 换成新 |
| 刚取走登记项、刚记下源文件 | 无 | 旧 | 换成新 |
| 刚改完名、收尾前 | 无 | 新 | 在 temp 放另一份，保留它，app 仍是新 |

## 2026-12-28 复测

底座两个目标全目标 Clippy 禁警告通过，根目录和底座格式通过。单线程选测如下，宿主含重启、账本、文件名、目录句柄、改名和删除，NT 含重启、注册表和文件。
两边都跳过要起 400 条线程的 `one_of_many_goes_on_with_what_was_left`，x86_64 另有默认忽略的手工计时 `cost_of_an_empty_day`。

| 目标 | base-host | base-nt |
|---|---|---|
| aarch64 | 109 passed, 0 failed | 68 passed, 0 failed |
| x86_64 | 111 passed, 0 failed, 1 ignored | 68 passed, 0 failed |

用 [restart.c](../../tools/milestones/install/restart.c) 验正常更新。先后启动的两个程序分别写和查，每种位数八组，每组七笔，包含互换、覆盖和删后补回同名文件。
另用 32 位程序登记换掉自己，交给 64 位程序。输出摘录如下，另用 cmp 确认内容和新版逐字节相同，临时名、单子和盘符记录都没留下。

```text
i686.exe list → 0
i686.exe check → 不对的 0 个，单子空了
x86_64.exe list → 0
x86_64.exe check → 不对的 0 个，单子空了
app.exe swap → 1
app.exe which → x86_64
app.exe which → x86_64
```

另跑 `bash night-tools/small.sh reboot.c`，64 位和 32 位均为 `reboot.c  47  47`。末列是原下限。
两份各输出 100 行，对照对应的 95 行真卷按重复次数计各有 47 行相同。例如删除的路径相同，真卷有记号「1」共 88 字节，底座没有记号共 84 字节。
这次只改执行待办的过程，未改登记时的字节和接口返回值。

## 复跑

在有 rt 的仓库根目录执行。默认跑重启单测和上面的单进程验收。按下方原文复跑，aarch64 重启单测 14 项、x86_64 16 项和两种位数的程序都通过。沙盒外传 `outside` 改跑 M10 的 restart 组，含占着文件、半途停进程和并发接手。

```bash
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/restart044.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME" "$work/bin"
(cd base && cargo build -j 3 --offline --locked --target x86_64-apple-darwin -p base-host)
bin=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
base="$work/bin/keainie-base"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
if [ "${1:-}" = outside ]; then
    M10_ONLY=restart bash tools/milestones/M10-install.sh "$base" "$ntdll" "$work/material"
    exit
fi
for arch in aarch64 x86_64; do
    (cd base && cargo test -j 3 --offline --locked --target "$arch-apple-darwin" -p base-host --lib reboot:: -- --test-threads=1)
done
for bits in i686 x86_64; do
    "$bits-w64-mingw32-gcc" -O1 -static -municode "-DEDITION=\"$bits\"" -o "$work/$bits.exe" tools/milestones/install/restart.c -ladvapi32 -luser32
done
cd "$work"
probe() {
    local expected=$1 result
    shift
    result=$("$base" --ntdll-start "$ntdll" "$@" </dev/null | tr -d '\r')
    printf '%s %s → %s\n' "${1##*/}" "$2" "$result"
    test "$result" = "$expected"
}
for bits in i686 x86_64; do
    probe 0 "$work/$bits.exe" list 8
    probe '不对的 0 个，单子空了' "$work/$bits.exe" check 8
done
state=$KEAINIE_HOME/base
c=$state/drive_c
cp i686.exe "$c/app.exe"
cp x86_64.exe "$c/next.tmp"
probe 1 "$c/app.exe" swap 'C:\next.tmp'
probe x86_64 "$c/app.exe" which
probe x86_64 "$c/app.exe" which
cmp x86_64.exe "$c/app.exe"
test ! -e "$c/next.tmp" && test ! -e "$state/reboot.drives" && test ! -e "$state/reboot.todo"
```

## 还没验到的地方

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没验跨进程传句柄、真断电、外接盘、网络卷和真实安装包。
断点用测试钩子返回中断，注册表和文件真实落盘，进程没被杀。身份从准备执行这一笔时开始记，登记到执行之间同名文件的变化不在这次保护范围内。
同一文件原地改写、文件号复用且创建时间相同、最后核对到目录操作间的换名，仍不能保证识别。MSI 回滚另验。
