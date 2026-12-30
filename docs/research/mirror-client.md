# 从右往左的客户区（B139②）

[真 Windows 2025 的 Shape/mirror](../../tools/nt-answers/shape/windows-2025.tsv) 和 [32 位卷](../../tools/nt-answers/shape32/windows-2025.tsv) 有同一组数。
[题目](../../tools/nt-answers/shape.c) 把宽 200 的弹窗放在 (350,100)，从右边留 60 列、高 80 行。
GetRandomRgn 的系统区域减去 ClientToScreen 给的原点，得到 −60..0。GetClipBox 问同一块，答 0..60。
点窗口左边第 10 列落在背景，点第 190 列落在窗口。加宽到 240 后，GetWindowRgn 读回 40..100。

## 三种横坐标

[窗口形状](../../base/crates/nt/src/shape.rs)已经从右量过一次，窗口表里这块在 140..200。整块平移到屏幕上就是 490..550，形状、命中和读回这条路保持原样。
问题出在另两处。原点仍用 350，客户区 DC 也沿用普通布局。直接翻转可见部分还会把新原点错放在裁剪框的边上。

- [客户区换算](../../base/crates/host/src/calls/coordinates.rs)按微软 [MapWindowPoints](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-mapwindowpoints) 处理。客户坐标 0 对着右边界 550。两端方向不同时横坐标加偏移后取反。恰好两个点按矩形整理左右，三个点保持次序。方向和客户区从同一次查表取，先换算到调用者的 DPI。
- [创建和挪动](../../base/crates/host/src/calls.rs)照微软 [Extended Window Styles](https://learn.microsoft.com/windows/win32/winmsg/extended-window-styles) 的 WS_EX_LAYOUTRTL 和 WS_EX_NOINHERITLAYOUT。孩子在父客户区里的位置和孩子本身的布局分开算。父窗从右量 3，子窗宽 177，实际屏幕范围 370..547，映回来是 3..180。[组合框原卷](../../tools/nt-answers/edit/comboitem.windows-2025.txt) 的 5 s2 x400000 w1 f0 正是这种不对称的情形，编辑框在 3..80，按钮在 81..98。
- [绘图换算](../../base/crates/host/src/calls/paint/map.rs)按照微软 [SetLayout](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-setlayout)。客户区第 0 个像素落在第 199 列。区域用两条边界，翻转轴始终由整块客户区定。只画 158..162 时逻辑裁剪框为 38..42。私有 DC 再取和 RestoreDC 还原时按现在的宽度重算，保留程序选的布局。

## 同进程实测

[窗口入口](../../base/crates/host/tests/windows.rs)和[客户区 DC](../../base/crates/host/src/calls/paint/private.rs)三项测试在改动前都失败。以下是 x86_64 断言的实得和预期。

~~~text
  left: [350, 100]
 right: [550, 100]
  left: [140, 0, 200, 80]
 right: [0, 0, 60, 80]
  left: (3, 0)
 right: (96, 0)
~~~

基线的 edit/comboitem 两份各 414/414，hidpi 150/150。首轮合跑时 dcmem 两份各 65/71。逐行比到 after、delete_dc、delete_bitmap、select_other、mixed_up 和 ordinary_deleted。
目录内 wine/src 的 objects.c 没有 [0596](../../base/wine-patches/0596-gdi32-deleted-type.patch) 的处理，和 [gap-b](gap-b.md) 的旧结果相同。
为保持读写都在工作目录，只给这份源码临时打上已有的 0596，在 wine/build 里 make -j3 两种位数的 gdi32，去调试信息换进 rt。两份都回到 71/71。无新增 Wine 补丁。

第二轮 15 题共 22 份，按 small.txt 合计得 3137 行，底 3137 行。比较两轮去掉回车的输出，只有两份 dcmem 不同。第二轮两种位数的 dcmem、edit/comboitem 分别和原卷逐字相同。结束后还原本轮临时换过的 7 个文件，逐字节核对了备份。

| 题名 | 64 位得分 | 32 位得分 |
|---|---:|---:|
| chromium/deskparent | 53 | 52 |
| dailyplace | 11 | 11 |
| dcmem | 71 | 71 |
| edit/comboheight | 12 | — |
| edit/comboitem | 414 | 414 |
| edit/relayout | 16 | 16 |
| hidpi | 150 | — |
| mixpaint | 150 | — |
| movepaint | 562 | — |
| ncclip | 269 | — |
| parentbg | 94 | 94 |
| placement | 24 | 24 |
| repaint | 434 | — |
| reshape | 183 | — |
| updateclip | 12 | — |

## 还差什么

- 微软 [ScreenToClient](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-screentoclient) 提醒镜像时用 MapWindowPoints。单独的 ScreenToClient 照旧。[补题](questions-for-windows.md#self-a-031b139)另问它、ChildWindowFromPoint 边界、改宽通知、WINDOWPLACEMENT 和整窗 DC。鼠标消息坐标、整窗 DC 默认布局和跨进程输入没有改。
- Shape/mirror 整行还比较初次设形状和改宽后的屏幕采样。本轮只在宿主测坐标和裁剪，没有据此提高 shape.c 下限。自动审批拒绝另提取该组单跑的组合命令，提示 approval request failed。沙盒内有「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，跨进程、实屏和实际应用没验。

在有 rt 的干净 Mac 副本根复验，含跨进程的 shape 和 farchild。小题脚本只列得分，farchild 的下限为零，还要逐行对照输出。实屏另用隔离桌面。

~~~bash
set -eu
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/rtl.XXXXXX")"
unset KEAINIE_BASE_HOME
bash night-tools/dll.sh gdi32
bash night-tools/small.sh shape.c farchild.c edit/comboitem.c edit/comboheight.c edit/relayout.c chromium/deskparent.c hidpi.c updateclip.c movepaint.c ncclip.c repaint.c mixpaint.c reshape.c dcmem.c parentbg.c placement.c dailyplace.c
rmdir "$KEAINIE_HOME"
~~~
