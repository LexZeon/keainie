# 长文档的滚动条位置（B221）

微软 [SCROLLINFO](https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-scrollinfo) 的 nPage 是 UINT，位置和两端是 int。
[SetScrollInfo](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setscrollinfo) 把位置夹在最小值和最后一页的开头之间。
[WM_HSCROLL](https://learn.microsoft.com/windows/win32/controls/wm-hscroll) 和 [WM_VSCROLL](https://learn.microsoft.com/windows/win32/controls/wm-vscroll)
只带位置的低 16 位。收到 SB_THUMBTRACK 时，要靠 [GetScrollInfo](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getscrollinfo)
的 SIF_TRACKPOS 读完整位置。程序自己决定要不要把正文也滚到那里。

真 Windows 2025 的[窗口卷](../../tools/nt-answers/window/windows-2025.tsv)中，scroll_set_pos_high 把 0～99、页长 10 的位置夹到 90。
ba_v_thumb_click 原地按下松开，只报一次拖动，位置是 30。ba_drag 和 ba_drag_follow 都从 30 到 42、54，前者的正文仍在 30，后者跟到 54。
ba_ctl_drag 是独立控件，发给父窗口。[原题](../../tools/nt-answers/w_bars.h)正是收到拖动通知后用 nTrackPos 决定正文的位置。

## 从像素换回行号

[底座的计算](../../base/crates/nt/src/scroll.rs)原来先把页长转成 i32，再减一。页长恰好是 2147483648 时，调试版在这里溢出。
现在先在无符号数里扣一格，页长零仍算零，再用 64 位减。另一个问题在拖动时，算出离最小值的距离就转成 i32，
负数开头的大范围里这个距离可能超过 INT_MAX。现在加回最小值后才转。原地按下松开保留原位置，避免把一格像素代表的上万行重新选一次。

[窗口和控件](../../base/crates/host/src/calls/scroll/bar.rs)在首条通知前也记下滑块位置。按住时，像素区间和完整位置一起保留。
[查询](../../base/crates/host/src/calls/scroll.rs)按窗口、方向、是否控件找到正在拖的滑块，只在有最后一格且要查时填它。
程序在通知里另设 nPos，仍能读本次拖到的位置。读取时只复制当前状态，调用窗口过程前已放锁。

## 改前和改后

起点 8e17aa6a0。x86_64 单测改前一处报 `attempt to subtract with overflow`，另一处拖到全范围正中得到 -2147483648，预期 0。
[新题](../../tools/nt-answers/scrolltrack.c)把自己的隐藏窗口摆到光标旁，给本线程投普通消息、移动和松开。没有移动真实鼠标。
窗口自带和独立控件各测横竖两条。短范围、长范围、跨零各试写回或不写回原来的正文位置，每次连做正拖、反拖、原地松手。
两种位数各 72 组，四类条各 14 组失败降到 0 组。[四行约束](../../tools/nt-answers/scrolltrack.expected.txt)是底座回归用的，尚无新题的 Windows 答卷。

以下每对先是改前，后是改后。第一次按下读 first，最后一次拖动读 last，回写原位置后读 write，松手通知里读 release，返回后读 outside。

~~~text
Track/wh_0_1_0 pos=765432 first=444434 last=767658 write=-1 release=767658 outside=767658 count=2 end=1 failed=1
Track/wh_0_1_0 pos=765432 first=765432 last=765432 write=-1 release=765432 outside=765432 count=1 end=1 failed=0
Track/wh_1_1_32 pos=765432 first=765432 last=1090882 write=765432 release=765432 outside=765432 count=3 end=1 failed=1
Track/wh_1_1_32 pos=765432 first=765432 last=1090882 write=1090882 release=765432 outside=765432 count=2 end=1 failed=0
~~~

无参数再加 24 组 INT_MIN 到 INT_MAX 和 4 组整段一页。改后两种位数各 100 行相同。用这个范围检验内部换算，Windows 是否接受这么宽的范围、
松手时读取的是哪个位置、没有实际按键时的通知数仍待[真机补问](questions-for-windows.md#self-a-068b221)。未测跨进程和实屏操作。

## 复验

在有 rt、MinGW-w64 和 timeout 的 Mac 验收副本根目录运行。只在本次新建的目录里跑。小题输出最后两列是得分和下限。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/scroll.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/scrolltrack.c -luser32 -o "$d/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 30 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe") |
        tr -d '\r' > "$d/$a.txt"
    test "$(grep -c 'failed=0$' "$d/$a.txt")" -eq 96
    test "$(grep -c 'page=2147483648 pos=0$' "$d/$a.txt")" -eq 4
    grep 'Track/wh_0_1_0 ' "$d/$a.txt"
done
cmp "$d/x86_64.txt" "$d/i686.txt"
SMALL_JOBS=1 SMALL_STRICT=1 SMALL_COUNT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/answers" \
    scrolltrack.c scrollpage.c scrollsmall.c richsmall.c ncclip.c edit/scroll.c edit/scrollmargin.c movepaint.c reshape.c repaint.c guimode.c dragcancel.c |
    tee "$d/scores"
awk '$2+0 < $3+0 {bad++} {got+=$2; want+=$3} END {print NR,got,want; exit (bad || NR<16)}' "$d/scores"
~~~

本轮同进程无头单屏，16 个跑法 1973/1973。reshape 另用 cmp 核对 186 行。scrollsmall 317/331、ncclip 269/319、richsmall 14/21 仍只到原下限。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。跨进程未验。

根和底座格式、底座两种架构的全目标 Clippy 禁警告通过。两边各过 NT 130 项（scroll、scroll_area、metrics、paint、window，另跳过手动计时 far_child_cost），
宿主 8 项（scroll、trackpad、drag），window_calls 6 项。x86_64 另过 windows 中按 thumb、scroll、paint、momentum、set_window_pos、restyled 筛出的 10 项。
其中 scrolling_stays_inside_the_picture_and_uncovers_children 提示已有的限制「底座还没做 NtUserScrollDC 的 和 Mac 画的标题栏、边框之间的拷贝（子号 0）」。

加完字段掩码、旧结构和另一方向的检查后，从起点另取 base 复编。第一次临时副本只取 crates，缺 dlls/webview/wire.h，补齐 base 后通过。
用最终题重跑改前的 check、drag，两种位数各自和第一遍逐字相同。本文的 1973 是下限之和。复验命令按实际步骤整理，另用 bash -n 检查语法。
