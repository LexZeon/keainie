# 客户区铺满窗口时，默认过程还画什么（B221）

[真 Windows 2025 原卷](../../tools/nt-answers/ncclip/windows-2025.tsv)里，Clip/bare_bars_all 的客户区和整窗一样大，仍有 289 个点变色。
[原题](../../tools/nt-answers/ncclip.c)让窗口在 WM_NCCALCSIZE 带参数时直接答 0，留下整个窗口。重算后把窗口 DC 涂成一种颜色，
再分别请默认过程画边框、激活窗口，或只动一条滚动条。每次换一扇新窗口，大小 180×140。

## 为什么分两种画法

微软 [WM_NCCALCSIZE](https://learn.microsoft.com/windows/win32/winmsg/wm-nccalcsize) 说明程序可以把整个窗口留给客户区。
[WM_NCPAINT](https://learn.microsoft.com/windows/win32/gdi/wm-ncpaint) 给出要画的区域。
原先底座一律从窗口减去客户区，剩下空集，程序即使主动要求默认过程画也什么都看不见。
反过来，只凭两个矩形相等就画，会连只改了样式、还没重算的旧客户区也盖掉。

[摆窗](../../base/crates/host/src/calls.rs)时，只有带参数的 WM_NCCALCSIZE 确实交回整窗才随矩形记下样式。
平移沿用，新的重算替换。改了窗口种类、标题、边框或滚动条样式而未重算，仍按原先的客户区裁。
[默认绘制](../../base/crates/host/src/calls/paint/frame.rs)只在 WM_NCPAINT 或确实要重画的 WM_NCACTIVATE 使用这份记录。
窗口表里只取数据，放锁后才取区域、查菜单和画图。先在屏幕坐标里和给的区域相交，再挪到窗口原点。

- 子窗画标题和外框。普通顶层窗口的标题仍留给 Mac。带标题的顶层普通菜单画菜单栏和下面一行。只有细边和菜单的 bare_menu_all 仍不画。
- 有竖条和细边时画一圈细边。两条都有时，按默认布局留给交角的地方画底色，没把两条槽移到客户区里。单独移动滑块仍走原来的裁剪。
- 无标题的粗框在激活时画，普通 WM_NCPAINT 不画。这里只改窗口 DC 的内容，不改客户区、命中测试和 Mac 窗口位置。

## 同进程、无头单屏

起点 c6227e4ef。两种位数各对照同一份 Windows 原卷，按行名和顺序核过。每份 319 行，269→298 行完全相同，
原来正确的没有变错。新增的 29 行按交角 8、带竖条的细边 12、子窗标题 3、菜单 4、粗框 2 分组。
下表是各组客户区中变色的像素数。all 画全部，corner 给左上 90×50，two 给两块不相连的区域，sync 同步请求左上 30×30。

| Clip/ | 改前 | 改后 | 真机 |
|---|---:|---:|---:|
| bare_bars_two | 0 | 289 | 289 |
| bare_borderbar_all | 0 | 636 | 636 |
| bare_top_borderbar_corner | 0 | 139 | 139 |
| bare_borderbar_sync | 0 | 59 | 59 |
| bare_caption_all | 0 | 5886 | 5886 |
| bare_over_menu_corner | 0 | 1558 | 1558 |
| bare_over_menu_activate | 0 | 3280 | 3280 |
| bare_top_thick_activate | 0 | 4284 | 4284 |
| bare_caption_corner | 0 | 2412 | 2420 |
| bare_caption_two | 0 | 351 | 367 |
| bare_caption_sync | 0 | 792 | 800 |

[还差的 21 行](../../tools/nt-answers/ncclip/known)全在有标题栏的子窗。Told/caption_0 的区域在两个上角各少 8 个点。
Clip/caption_empty 给空区域，原卷也有 16 个点异色。原题只在画完后读颜色，分不清第一次涂底没涂到和默认过程后来画到了区域外。
没据此改 DC 的形状或在指定区域外补点。

[补题](../../tools/nt-answers/ncfull.c)在涂底后和画完后各读一次。底座两种位数各 24 行逐字相同，所有组 outside=0。
以下仅为底座观察。只改标题样式、标题和双条并用、角上每个点的归属[待真机核对](questions-for-windows.md#self-a-075b221)。

~~~text
Full/full_1	180x140 missed=0 upper=0000,0000 changed=0 outside=0 corner=0
Full/bars_3	180x140 missed=0 upper=0000,0000 changed=63 outside=0 corner=63
Full/late_0	180x140 missed=0 upper=0000,0000 changed=0 outside=0 corner=0
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
~~~

[窗口入口测试](../../base/crates/host/tests/windows.rs)用四种样式自答整窗，平移后检查左边、条槽、交角、标题和中央六处，再给左上角的区域，最后恢复默认重算。
串行小题 11 题共 15 个跑法，均达到登记下限，共对上 2559 行。两份 ncclip 各与单独跑的同位数输出逐字相同。

只验进程内的窗口画面。部分伸入边框、另给形状、镜像布局、凹边和自绘菜单保持原处理。没验实屏、跨进程和系统主题差异。

## 复验

在有 rt 和两套 MinGW 的 Mac 验收副本根运行。小题看得分和下限，补题只比较两种位数。运行时每次用新家。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/nc-full.XXXXXX")
export KEAINIE_HOME="$work/home" TMPDIR="$work" SMALL_JOBS=1 SMALL_STRICT=1
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${work:?}"' EXIT
bash night-tools/small.sh ncclip.c repaint.c movepaint.c updateclip.c mixpaint.c reshape.c scrollsmall.c taskpaint.c captionmore.c scrollpage.c chromium/sysmenu.c
for a in x86_64 i686; do
    home=$(mktemp -d "$work/h.XXXXXX")
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/ncfull.c -lgdi32 -luser32 -o "$work/$a.exe"
    (cd "$home" && KEAINIE_HOME="$home" "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe") > "$work/$a.txt"
    rm -rf "${home:?}"
done
cmp "$work/x86_64.txt" "$work/i686.txt"
cat "$work/x86_64.txt"
~~~
