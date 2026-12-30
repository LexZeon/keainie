# 最小化以后，快捷键还交给谁（B133⑤）

微软《[TranslateAcceleratorW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-translateacceleratorw)》区分普通菜单命令、窗口菜单命令和菜单之外的快捷键。
普通菜单的 WM_COMMAND 在窗口最小化时停发，菜单外的快捷键仍发。窗口菜单用 WM_SYSCOMMAND，两种命令的高字都标 1。
[真机窗口卷](../../tools/nt-answers/window/windows-2025.tsv)的 accel_ctrl_f、accel_grayed、accel_pagedown 分别问过子菜单、灰项和菜单外的键。
sysmenu_overlapped 有六个命令和一道分隔线，sysmenu_noclose 没有「关闭」。sysmenu_change、sysmenu_revert 还问过追加命令和还原。

## 分流和回调

在 44353a697 上，快捷键只在普通菜单栏里找。窗口自己的「关闭」即使变灰，仍会发出普通命令 0xf060。
另一个方向，普通命令只看有没有变灰，不看窗口是否已最小化。

- [宿主](../../base/crates/host/src/calls/menu.rs)先走原来的菜单栏查找。没找到就查窗口自己那份菜单。
  程序可以用 [GetSystemMenu](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getsystemmenu) 取得、改动或还原它。
  还没装入窗口菜单时，仅遇到原卷里六个系统命令号才请 user32 装，仍查那一项是否存在。
  [查找](../../base/crates/nt/src/menu.rs)跳过 MFT_SEPARATOR，避免分隔线截走 0 号。
- 按 [WM_INITMENUPOPUP](https://learn.microsoft.com/windows/win32/menurc/wm-initmenupopup) 给系统菜单标高字。
  放开表锁才发消息，回来再查菜单、子菜单句柄和命令状态。回调中重新启用的可以执行，变灰的只消耗按键。
  若原菜单已经销毁，不再拿旧句柄发通知。沿用普通菜单先查的次序，未按猜测交换同号优先级。

## 无头单屏实测

[新题](../../tools/nt-answers/accelmenu.c)只构造发给自己窗口的 MSG，F6 走 W 版，字符 q 走 A 版。每组先隐藏，再最小化，最后还原。
窗口过程截住两种命令。check 看返回值、窗口状态、命令种类、次数和命令号上下两半。四种状态依次为启用、变灰、初始化时变灰、初始化时启用。
下表是每种位数各自的结果，64 和 32 位输出相同。按[文档预期](../../tools/nt-answers/accelmenu.expected.txt)分 16 行计分，真 Windows 尚未答新题。

| 命令来自 | 组数 | 改前失败 | 改后失败 |
|---|---:|---:|---:|
| 两种菜单都没有 | 6 | 0 | 0 |
| 普通菜单栏直接命令 | 12 | 2 | 0 |
| 普通子菜单 | 24 | 4 | 0 |
| 窗口菜单追加的命令 | 24 | 24 | 0 |
| 窗口菜单的关闭项 | 24 | 24 | 0 |
| 未先取窗口菜单，直接用关闭号 | 6 | 6 | 0 |

以下每对先旧后新。cmd 和 sys 分别数 WM_COMMAND 和 WM_SYSCOMMAND。

~~~text
AccelMenu/child_0_1_0	min=1 ret=1 init=1 popup=1 sysbit=0 cmd=1 sys=0 wp=4310,1 lp=0 failed=1
AccelMenu/child_0_1_0	min=1 ret=1 init=1 popup=1 sysbit=0 cmd=0 sys=0 wp=0,0 lp=0 failed=0
AccelMenu/close_1_0_0	min=0 ret=1 init=0 popup=0 sysbit=0 cmd=1 sys=0 wp=f060,1 lp=0 failed=1
AccelMenu/close_1_0_0	min=0 ret=1 init=1 popup=1 sysbit=1 cmd=0 sys=0 wp=0,0 lp=0 failed=0
AccelMenu/lazy_0_0_0	min=0 ret=1 init=0 popup=0 sysbit=0 cmd=1 sys=0 wp=f060,1 lp=0 failed=1
AccelMenu/lazy_0_0_0	min=0 ret=1 init=1 popup=1 sysbit=1 cmd=0 sys=1 wp=f060,1 lp=0 failed=0
~~~

无参数各 103 行。另 7 组是两份菜单同号、在初始化时还原窗口菜单，只看题能运行，未用结果判 Windows 行为。
系统菜单初始化的确切参数、回调中改菜单和命令的 lParam 见[补问](questions-for-windows.md#self-a-076b133)。
原卷各对上 54 行（menu 21、accel 22、sysmenu 11）。菜单、激活和拖动相关小题串行共 26 份，622/622。
沙盒提示「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只测同进程，不含跨进程、真实键盘和 Mac 窗口。

## 复验

在带 rt 的 Mac 验收副本根目录运行，先给 target-cx 留足空间。原卷只摘三个入口，sysmenu 到 bad 为止。
按下面的步骤分开实测，整段另查 Bash 语法。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
export SMALL_JOBS=1 SMALL_STRICT=1 SMALL_COUNT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/accelmenu.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
mkdir "$d/home"
export TMPDIR="$d" KEAINIE_HOME="$d/home"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
stage() {
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
    test -n "$out"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
}
build_case() {
    "$a-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static "tools/nt-answers/$1.c" -lgdi32 -luser32 -o "$d/$a-$1.exe"
}
run_case() {
    (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a-$1.exe" "${@:2}") | tr -d '\r'
}
stage
{
    printf '#include <windows.h>\n#include <stdio.h>\n#include <string.h>\n#include "w_menu.h"\n#include "w_accel.h"\n'
    sed '/Window\/sysmenu_bad/q' tools/nt-answers/w_sysmenu.h
    printf '}\nint main(void) { probe_menu(); probe_accel(); probe_sysmenu(); return 0; }\n'
} > "$d/original.c"
for a in x86_64 i686; do
    build_case accelmenu
    run_case accelmenu check | diff -u tools/nt-answers/accelmenu.expected.txt -
    run_case accelmenu > "$d/$a-full"
    test "$(wc -l < "$d/$a-full")" -eq 103
    test "$(grep -c 'failed=0$' "$d/$a-full")" -eq 103
    cmp "$d/x86_64-full" "$d/$a-full"
    grep -E '^AccelMenu/(child|close|plain)_0_1_0' "$d/$a-full"
    "$a-w64-mingw32-gcc" -O1 -static -Itools/nt-answers "$d/original.c" -lgdi32 -luser32 -o "$d/$a-original.exe"
    run_case original > "$d/$a-original.txt"
    diff -u <(grep -E '^Window/(menu_|accel_|sysmenu_)' tools/nt-answers/window/windows-2025.tsv | grep -v '^Window/menu_default_gray' | LC_ALL=C sort) <(LC_ALL=C sort "$d/$a-original.txt")
    wc -l "$d/$a-original.txt"
done
bash tools/nt-answers/small.sh "$d/keainie-base" "$KEAINIE_BASE_RT" "$d/small" accelmenu.c menudepth.c menureply.c menupos.c menucancel.c guimode.c chromium/sysmenu.c buttonpress.c focusgone.c dragcancel.c activating.c keydrag.c captionmore.c |
    tee "$d/score" | awk '{print; n++; sum+=$2; floor+=$3; if ($2 !~ /^[0-9]+$/ || $2+0<$3+0) bad=1} END {print n,sum,floor; exit bad || n!=26}'
~~~
