# 弹出菜单给按钮和选区让位（B187）

微软《[TrackPopupMenuEx](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-trackpopupmenuex)》
和《[TPMPARAMS](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-tpmparams)》把要避开的矩形按屏幕坐标交给菜单。
[真 Windows 2025 的「躲开」七组](../../tools/nt-answers/pointers/windows-2025.txt)问的是 CalculatePopupWindowPosition。
50×40 的弹窗在 (200,200)，避开 (180,180) 到 (260,220)，先横向时左边落在 260，先纵向时上边落在 220。
右对齐时改成右边贴 180，底对齐时下边贴 180。往左、往上空间不足就换边。菜单本身的工作区边界沿用
[Window/menutall_pop_*](menu-edge.md)。这两份答卷没有直接问带矩形的菜单，单独留了[真机题](questions-for-windows.md#self-a-077b187)。

## 先看能不能盖住

起点 ef37e3be2。[入口](../../base/crates/host/src/calls/track.rs)只用到前五个参数。第六个指向 TPMPARAMS，
原先有无这一块，弹窗位置都一样。用[新题](../../tools/nt-answers/menuexclude.c)在 WM_ENTERIDLE 里取窗口和第一项的矩形，
用 MenuItemFromPoint 查第一项中心，再给自己的窗口投下键、回车。下面三组先旧后新，两个位数相同。

~~~text
Exclude/plain_center_00	at=512,384 box=512,384,632,434 item=515,387,629,409 hit=1 ret=41 cover=1 failed=1
Exclude/plain_center_00	at=512,384 box=537,384,657,434 item=540,387,654,409 hit=1 ret=41 cover=0 failed=0
Exclude/own_edge_08	at=10,384 box=0,384,135,448 item=3,387,132,416 hit=1 ret=41 cover=1 failed=1
Exclude/own_edge_08	at=10,384 box=20,384,155,448 item=23,387,152,416 hit=1 ret=41 cover=0 failed=0
Exclude/scroll_edge_40	at=512,758 box=512,652,632,758 item=515,672,629,694 hit=1 ret=41 cover=1 failed=1
Exclude/scroll_edge_40	at=512,758 box=512,642,632,748 item=515,662,629,684 hit=1 ret=41 cover=0 failed=0
~~~

第一组原来盖住 25×15 像素，挪开后窗口和菜单项一起右移 25。第二组指定右对齐，左边被挡，就放到右侧。
最后一组限制菜单高 120，量完连滚动箭头实际高 106。指定点下面放不下，原先往上翻完还盖着 10 行，现在下边贴在 748。

- 进菜单循环前读一次大小和 RECT，避免把程序的地址留到回调后再用。32 位和 64 位都是 20 字节。
  [指定点和矩形](../../base/crates/host/src/calls/dpi.rs)按 ADR 0339 在同一台显示器上换算，矩形不参与选屏。
- 初始化、量自绘项和确定滚动范围后，先按[原来的落点](../../base/crates/nt/src/menuplace.rs)试摆。
  空矩形、贴边、已经错开的都保留。相交时按横纵优先和对齐方向找能放下的一边。换边和换轴都避不开时保留原落点。
  试摆用 64 位计算。取定落点才建弹窗、排各项和滚动箭头，沿用同一套命中和绘制坐标。

## 无头验收

普通、自绘、限高各 28 组。每种横纵各九种对齐、四个屏边、六个对照（空、相接、未传）。
check 只核有空间时不遮盖、对照位置、首项命中和选中命令。三行计数是[底座回归条件](../../tools/nt-answers/menuexclude.expected.txt)。
两种位数各 84 组，失败 66→0，原来通过的 18 组仍通过。新增长度补问前，另 18 组连同计分组合计 102 行。
补问后默认输出 106 行，两个位数逐行一致。三组无头显示器替身每屏加一行工作区，分别 321、214、214 行，两个位数逐行一致，
七个工作区每位 588 组均通过。小题 17 份 33 个跑法，合计达到下限 806 行。

长度不对还沿用忽略参数的处理。回调改原矩形、首选轴两头没有空位、占满工作区、居中和混合缩放时的准确落点待真机。
无头替身不能验证真实显示器、系统合成和实际鼠标。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。

## 在有 rt 的 Mac 验收副本根复跑

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
export SMALL_JOBS=1 SMALL_STRICT=1 SMALL_COUNT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD KEAINIE_BASE_TEST_DISPLAYS
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/exclude.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
mkdir "$d/home"
export TMPDIR="$d" KEAINIE_HOME="$d/home"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/menuexclude.c -luser32 -o "$d/$a.exe"
    for layout in single left-up 1,2 2,1; do
        args=()
        case $layout in
            single) unset KEAINIE_BASE_TEST_DISPLAYS; n=106 ;;
            *) export KEAINIE_BASE_TEST_DISPLAYS="$layout"; args=(screens); n=214
               if [ "$layout" = left-up ]; then n=321; fi ;;
        esac
        file="$d/$a-$layout"
        (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe" "${args[@]}") | tr -d '\r' > "$file"
        test "$(wc -l < "$file")" -eq "$n"
        cmp "$d/x86_64-$layout" "$file"
        grep -E '^Exclude/(screen_|plain_center_00)' "$file"
    done
done
unset KEAINIE_BASE_TEST_DISPLAYS
bash tools/nt-answers/small.sh "$d/keainie-base" "$KEAINIE_BASE_RT" "$d/small" menuexclude.c accelmenu.c menudepth.c menureply.c menupos.c menucancel.c guimode.c chromium/sysmenu.c buttonpress.c focusgone.c dragcancel.c activating.c keydrag.c captionmore.c captioncancel.c dailyplace.c hidpi.c |
    awk '{print; n++; sum+=$2; floor+=$3; if ($2 !~ /^[0-9]+$/ || $2+0<$3+0) bad=1} END {print n,sum,floor; exit bad || n!=33}'
~~~
