# 跨屏枚举窗口 DC（B187）

## 依据和范围

微软 [EnumDisplayMonitors](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumdisplaymonitors)、
[MonitorEnumProc](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nc-winuser-monitorenumproc) 规定，给了 DC 就用该 DC 的坐标，取可见区、传入的裁剪矩形和各屏的交集。
真 Windows [2022](../../tools/nt-answers/window/windows-2022.tsv) 和 [2025](../../tools/nt-answers/window/windows-2025.tsv) 的
Window/dm_enum_window_dc_clip 收到另一个 DC，矩形是 10,10,50,60。Window/dm_enum_offscreen_dc 左上角裁到 50,40。
原题是单屏。[多屏题](multi.md) 以前只在没传 DC 时检查接缝。这次把两种条件合在一起。

## 先测再改

在 54a4d490f 上只加 NT 测试。旧代码先用 32 位整数做屏幕坐标减原点，没到取交集就停了。

```text
test monitor::tests::monitor_clips_at_coordinate_limits ... FAILED
attempt to subtract with overflow
```

窗口位置和视口偏移各自能装进 LONG，加起来可能装不下。现在先用 64 位合并，算出每条边在 DC 里的位置，
到 RECT 可表示的范围才裁。空交集跳过。给回调另建 DC 时，交集加回原点后必在原屏内。
传入矩形和每块屏都用已有的 paint::intersect，取逻辑外框和 GetClipBox 共用一处。
单测按 64 位先求交再缩窄作对照，横竖各 9 个位置，3 种裁剪，每组同时查主、左、上三屏。

## 两种位数的接缝

[小题](../../tools/nt-answers/multi.c) 在每条接缝建 80×80 窗口，60 像素在主屏。先设 DC 裁剪，再给枚举传另一块，两者交集是 (9,7) 到 (75,73)。
首版题误把 IntersectClipRect 的返回值当成 GetClipBox 的种类。照 Window/clip_intersect 的 `answer=3 box=2` 改题，旧底座再跑六组都过。
第一次回调答 FALSE，另给一块碰不到的，再枚举两侧，检查原 DC 裁剪仍在。普通回调 24 行、接缝计数和总结果各 6 行，改前后逐字相同。

**2026-12-30 更正**：下面这段平移视口的是照文档推的，推错了。真 Windows 上枚举显示器一概不看视口、缩放、旋转、从右往左，
给的矩形和回调收到的都从窗口里的像素量（[farmonitor.c](../../tools/nt-answers/farmonitor.c)，63 行）。代码和 multi.c 都改过来了，下面的留作当时的记录。

改后再用 SetViewportOrgEx 平移两轴 2147483520，传入的逻辑矩形反向挪同样距离。
两种位数各跑 1,2、2,1、left-up 三组，分别 1、1、2 条接缝。平移后共 16 次回调。
每次回调都问 GetClipBox 和 PtVisible，检查左上、右下最后一点以及紧挨四条边的外侧。以下节选自 64 位。

```text
dc 0 stop=1 rect=9,7,60,73 box=9,7,60,73 kind=2
dc 0 stop=0 rect=9,7,60,73 box=9,7,60,73 kind=2
dc 1 stop=0 rect=60,7,75,73 box=60,7,75,73 kind=2
shift 0 stop=0 rect=-2147483511,-2147483513,-2147483460,-2147483447 box=9,7,60,73 kind=2
shift 1 stop=0 rect=-2147483460,-2147483513,-2147483445,-2147483447 box=60,7,75,73 kind=2
viewport moved=1 ok=1 seen=3
seams=1 errors=0
result errors=0 changes=4 powers=6 offers=5 menus=2
```

## 复测

在有配套 rt、MinGW 和两套 Rust 目标的克隆根目录跑。台子每轮在 target-cx 里另建临时家并清理。

~~~bash
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
export TMPDIR="$CARGO_TARGET_DIR/tmp"
mkdir -p "$TMPDIR"
(cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host)
python3 -I -B tools/dpi-probe/multi.py
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验同进程、矩形裁剪和纯平移。
混合倍数的实际屏幕、非矩形裁剪、旋转缩放和跨进程未验。Windows 极端平移是否被接受、回调 DC 自身的坐标和裁剪范围见[补问](questions-for-windows.md#self-a-003b187)。
这里没有据台子的结果改回调 DC 的映射或选屏次序。
