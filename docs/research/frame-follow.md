# 窗口改大小时子窗和画面的落点（B221）

[真 Windows 2025 的 movepaint 卷](../../tools/nt-answers/movepaint/windows-2025.tsv)在 clean_calc100、200、300 各问八次。
[原题](../../tools/nt-answers/movepaint.c)先让默认过程算客户区，再分别答 WVR_HREDRAW、WVR_VREDRAW、WVR_REDRAW。
按微软 WM_NCCALCSIZE 和 NCCALCSIZE_PARAMS，宽、高变化决定要不要全部重画。子窗跟到哪里，另看这份卷的三个记录。

- clean_calc100_taller 只加高。父窗左上角 (200,150)，客户区从 (203,153) 起，b 在客户区的 (130,100)。
  b 收 WM_NCPAINT 时，原题用区域外框减去 GetWindowRect 的左上角。真机给 [-130,-100,70,90]，
  对照 clean_plain_taller 的 [-133,-103,67,87]。父窗原地加高，b 的屏幕起点从 (333,253) 变成 (330,250)。
- clean_calc300_shrink_move 把父窗挪到 (230,170) 并缩小。新客户区从 (233,173) 到 (387,297)。
  a 原在 (10,10)，自己还有一圈边框。按旧外框算，a 的客户区从 (211,161) 起，裁掉左 22 列、上 12 行。
  真机 a 的 GetUpdateRgn、擦背景和 BeginPaint 都是 [22,12,58,38]，取 (3,3) 也读不到颜色。
  b 露出 57×47，刚好是 (387,297) 减 (330,250)。只平移欠画区解释不了取色和裁剪。
- clean_calc200_wider 只加宽，和只加高的 calc100 一样，没触发整窗重画。
  原客户区 194×154，从旧外框起摆，仍落在新客户区里的有 191×151。真机右边和下边各有一条欠画区，
  原来底座只留了一条。卷里原来的像素涂的是同一种颜色，逐点搬移另问。

[摆窗](../../base/crates/host/src/calls.rs)只在已显示的非镜像顶层窗改大小、左上边距不变、只答上述标志、
后两个矩形保持原值时用旧外框原点。切换显示状态、带 SWP_FRAMECHANGED、SWP_NOCOPYBITS、SWP_NOREDRAW 的继续走原路。
收到答复后算一次，落下时子孙和[照搬画面](../../base/crates/host/src/calls/paint/carry.rs)共用这个位置。
要全部重画时仍移动子孙。其余情况先平移旧客户区再裁到新客户区，按内容和画布的位移差判断是否要拷像素。
照搬前沿用移窗时收起插入符的处理，以免把反色的一块也搬进去。没有新增持锁回调。

## 先测后改

起点 5ff0ecf9a，初编 x86_64 base-host 用 14.46 秒。无头单屏，64 位 small.sh 报 movepaint.c 562 562。
另编 32 位，去掉回车后与 64 位输出逐字相同。改后各跑两遍，其中最后一遍收窄了适用范围。
两种位数各 580 行都与同一份真机卷 cmp 一致，原有 562 行未丢。只抬原有 64 位下限。移除 known 里已对上的 74 行旧例外。

[入口回归](../../base/crates/host/tests/windows.rs)旧树的第一处差异如下。

~~~text
  left: Some([333, 253, 433, 333])
 right: Some([330, 250, 430, 330])
~~~

测试先走 BeginPaint 清掉首显时的边框。初版拿 GetUpdateRect 比客户区，连欠画的边框也算进去了，
普通加高时 b 得 [0,0,64,80]。改查原题记录的 rcPaint，得 [0,54,64,80]。另在 a 上涂 3×3 黑块，
验证只移动子窗却不搬像素时会漏掉的点。这是底座内的相互核对。改后原卷节选如下。

~~~text
MovePaint/clean_calc100_taller	nc[0,0,200,190] erase[0,0,194,184] ; top [191,0,194,151][0,151,194,184] a 0 b [64,0,67,54][0,54,67,80] ; MMM-MMM ; paint[0,0,194,184] b.paint b.nc[-130,-100,70,90] b.erase[0,0,67,80][0,0,67,80]
MovePaint/clean_calc300_shrink_move	nc erase[0,0,154,124] ; top [0,0,154,124] a [22,12,58,38] b [0,0,57,47] ; EEE--E- ; paint[0,0,154,124] a.paint a.nc a.erase[22,12,58,38][22,12,58,38] b.paint b.nc b.erase[0,0,57,47][0,0,57,47]
~~~

64 位相邻卷按非空行逐行对照，列为题、匹配、真机行数、本机行数。taskpaint 多出 END。
reshape 按原循环分 11 段，拼接后还用 cmp 逐字比较。一开始临时计分用的 Counter.total 在本机 Python 没有，改为合计各行次数后重跑。

~~~text
updateclip 12 12 12
mixpaint 150 150 150
ncclip 269 319 319
repaint 434 450 450
taskpaint 60 60 61
reshape 186 186 186
~~~

[framefollow.c](../../tools/nt-answers/framefollow.c) 无参数 24 行、again 18 行，两种位数各自一致。
底座连改两次宽时，子窗和点都挪了两次。是否累加、改源或目标、镜像和早已欠一角的情况[等真机](questions-for-windows.md#self-a-059b221)。
没有按补题改其他组合。以下只是底座的输出。

~~~text
Again/0_0 calc 203,153,437,307 200,150,400,310 203,153,397,307 owed3 0,0,234,154 points011 mark(77,57) screen 210,160,270,200 relative 7,7,67,47 parent 0,0,234,154
Again/0_1 calc 203,153,457,307 200,150,440,310 203,153,437,307 owed3 0,0,254,154 points001 mark(74,54) screen 207,157,267,197 relative 4,4,64,44 parent 0,0,254,154
~~~

## 沙盒外复验

在有 rt、MinGW-w64、timeout 和足够空间的 Mac 验收副本根运行。下面把本机分步跑的命令合在一起。
沙盒内报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
只测同进程，另需核对跨进程父子窗、实屏拖动和连续改大小。新题只比较两种编法。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/follow.XXXXXXXX")
export KEAINIE_HOME="$d/home" TMPDIR="$d"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
run_probe() {
    (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@") | tr -d '\r'
}
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O1 -static tools/nt-answers/movepaint.c -lgdi32 -luser32 -o "$d/$a.exe"
    run_probe "$d/$a.exe" > "$d/$a.tsv"
    cmp "$d/$a.tsv" tools/nt-answers/movepaint/windows-2025.tsv
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/framefollow.c -lgdi32 -luser32 -o "$d/$a-follow.exe"
    run_probe "$d/$a-follow.exe" > "$d/$a-follow"
    run_probe "$d/$a-follow.exe" again > "$d/$a-again"
    test "$(wc -l < "$d/$a-follow")" -eq 24
    test "$(wc -l < "$d/$a-again")" -eq 18
done
for q in follow again; do cmp "$d/x86_64-$q" "$d/i686-$q"; done
x86_64-w64-mingw32-gcc -O1 -static tools/nt-answers/reshape.c -lgdi32 -luser32 -o "$d/reshape.exe"
for part in shape{0..4} outer{0..4} order; do run_probe "$d/reshape.exe" "$part"; done > "$d/reshape"
cmp "$d/reshape" tools/nt-answers/reshape/windows-2025.tsv
SMALL_JOBS=1 SMALL_STRICT=1 SMALL_COUNT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/check" updateclip.c mixpaint.c ncclip.c repaint.c taskpaint.c farchild.c
~~~

## Rust 检查和收尾

根目录和 base 各过 cargo fmt --all --check。底座按 x86_64-apple-darwin、aarch64-apple-darwin 串行跑
`cargo clippy --offline --locked -j 3 --all-targets --target <目标> -- -D warnings`，两次均通过。
同样的架构和编译限制跑 cargo test，单线程。每种架构 base-nt 的 window、paint、shape、region、xform、gdi、scroll、scroll_area、menu、caret
共过 186 项。base-host 的 calls 下 shape、paint、dpi、scroll、edit、abroad、relate、family、menu、cursor、coordinates 和 gdi 共过 136 项。
两组共略过三项手动计时。gdi 和 window_calls 集成测试各过 9、6 项。另有 x86_64 的 windows，略 stage_*、idle_window 和 placement_cost。

~~~text
test result: ok. 63 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 28.16s
~~~

复验脚本用 bash -n 查过语法，整段未在沙盒外运行。自动审批拒绝清理本轮的 target-cx/home-self-a-059 和 target-cx/small.fLFgo2，
只报 approval request failed，没给具体原因，未重试。测试记录在 target-cx/a059。分段清 Cargo 编译缓存后 target-cx 为 1430652 KiB。
