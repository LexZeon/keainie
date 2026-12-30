# 多层菜单里的灰色命令（B133⑤）

[真 Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)里，accel_ctrl_f 和 accel_grayed 都先初始化菜单栏和子菜单。
后者消耗按键却没有 WM_COMMAND。accel_pagedown 的命令不在菜单里，直接收到 WM_COMMAND。
menu_info_inner、bits_radio_inside_submenu 从上层按号查、改子菜单项。menu_remove_popup 把摘下和删除分开，menu_window_destroyed 里菜单栏和子菜单一起失效。
微软《[GetMenuDefaultItem](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getmenudefaultitem)》的 GMDI_GOINTOPOPUPS
沿默认项往下找，《[DestroyMenu](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-destroymenu)》要求连子菜单一起销毁。

## 原因和改法

[原实现](../adr/0310-menus-and-accelerator-tables.md)为免回指转圈，查找和销毁只递归到固定深度。
菜单栏算第 0 层，快捷键走了 16 步就不再查。程序即使把末项变灰，底座也会当成菜单外命令直接发送。
另一条按号查项的路多走一步，第 16 层还能读到灰色状态，同一项按键却能执行。销毁也从第 17 层开始漏。

[菜单表](../../base/crates/nt/src/menu.rs)改用栈记录在哪一项下探、回来后接着查哪里。查找期间不换表，已走过的格子不用再进。
按号查项保持原顺序，先下探，带子菜单的同号项留作本层兜底。快捷键仍先找本层直接命令。
[宿主](../../base/crates/host/src/calls/menu.rs)取出句柄、位置、状态后放锁才通知窗口，初始化后重新查状态。
默认项只沿一条路径走。销毁先摘下本格再找孩子，遇到共享或回指不会重复扣 USER 计数。
单测另造 1024 层，每层两项指向同一张子菜单，末层回指根。查不到的命令也能返回，销毁后计数从 1025 降到 0。
旧句柄指向的格子交还后再用，沿旧链接查不到新菜单，销毁旧树也不影响新菜单。

## 两种位数的同进程实测

[新题](../../tools/nt-answers/menudepth.c)从菜单栏往下挂 1、2、14～18、24～26、32、64 层。
每个深度 8 组，4 组快捷键，1 组查改，3 组销毁。窗口隐藏，只构造 F6 的 MSG。
基线 ee76e4052 和改后都用同一份题。两种位数结果相同，表里是每种位数的失败组数。

| 检查 | 组数 | 改前 | 改后 |
|---|---:|---:|---:|
| 原本启用、灰色、初始化末层时禁用或恢复 | 48 | 16 | 0 |
| 从根改数据、改状态、单选、查默认项、插删 | 12 | 7 | 0 |
| 整树销毁、删除分支、拆下分支保留 | 36 | 13 | 0 |

以下各组先旧后新。sent 是窗口收到的命令数，live 是还有效的句柄数。

~~~text
MenuDepth/key_16_1	ret=1 init=0 popup=0 order=0 sent=1 wrong=0 failed=1
MenuDepth/key_16_1	ret=1 init=1 popup=16 order=0 sent=0 wrong=0 failed=0
MenuDepth/find_17	data=0 gray=0 radio=0 default=0 edit=0 failed=1
MenuDepth/find_17	data=1 gray=1 radio=1 default=1 edit=1 failed=0
MenuDepth/drop_64_0	ok=1 live=48 failed=1
MenuDepth/drop_64_0	ok=1 live=0 failed=0
~~~

[小题预期](../../tools/nt-answers/menudepth.expected.txt)检查底座已接受的菜单，按深度汇总。
真机已知的是浅层原卷。本轮各对上菜单、单选和快捷键原卷 56 行。
Windows 接受多深、途经的子菜单是否都初始化、位置怎样报，见[补问](questions-for-windows.md#self-a-073b133)。
不按底座结果设 Windows 建树限制，不对回指和同号命令的优先级作新推断。跨进程和实屏未验。

## 复跑

在带 rt 的 Mac 验收副本根目录用 Bash 跑，给 target-cx 留足空间。原卷的按键只进无头底座。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/menudepth.XXXXXXXX")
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
    sed -n '/^static void bi_items(/,/^static void bi_app_id(/{ /^static void bi_app_id(/!p; }' tools/nt-answers/w_bits.h
    printf 'int main(void) { probe_menu(); bi_radio(); probe_accel(); return 0; }\n'
} > "$d/original.c"
for a in x86_64 i686; do
    build_case menudepth
    run_case menudepth check | diff -u tools/nt-answers/menudepth.expected.txt -
    run_case menudepth > "$d/$a-depth"
    test "$(wc -l < "$d/$a-depth")" -eq 108
    cmp "$d/x86_64-depth" "$d/$a-depth"
    grep -E 'key_16_1|find_17|drop_64_0' "$d/$a-depth"
    "$a-w64-mingw32-gcc" -O1 -static -Itools/nt-answers "$d/original.c" -lgdi32 -luser32 -o "$d/$a-original.exe"
    run_case original > "$d/$a-original.txt"
    diff -u <(grep -E '^Window/(menu_|bits_radio_|accel_)' tools/nt-answers/window/windows-2025.tsv | grep -v '^Window/menu_default_gray' | LC_ALL=C sort) <(LC_ALL=C sort "$d/$a-original.txt")
    wc -l "$d/$a-original.txt"
done
export SMALL_JOBS=1 SMALL_COUNT=1
bash tools/nt-answers/small.sh "$d/keainie-base" "$KEAINIE_BASE_RT" "$d/small" menudepth.c menureply.c menupos.c menucancel.c guimode.c chromium/sysmenu.c buttonpress.c focusgone.c dragcancel.c activating.c keydrag.c captionmore.c |
    tee "$d/score" | awk '{print; n++; sum+=$2; floor+=$3; if ($2 !~ /^[0-9]+$/ || $2+0<$3+0) bad=1} END {print n,sum,floor; exit bad || n!=24}'
~~~
