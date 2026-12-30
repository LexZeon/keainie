# 一扇窗口自己的绘图上下文（B139⑧，2026-12-28）

> 这是旧提交 `70fc2c63` 的记录。本次合入、复测和保留项见第三批。

微软 [Window Class Styles](https://learn.microsoft.com/windows/win32/winmsg/window-class-styles) 里的 CS_OWNDC 指定每扇窗口各有一个设备上下文（DC）。
[Private Display Device Contexts](https://learn.microsoft.com/windows/win32/gdi/private-display-device-contexts)、
[GetDC](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getdc) 和
[ReleaseDC](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-releasedc) 说明它一直保留到窗口销毁，程序选过的画刷、字体和颜色等仍有效。
[GetDCEx](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getdcex) 的 DCX_CACHE 可以要求公用 DC。
[BeginPaint](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-beginpaint) 临时把绘制范围限制到更新区。
本轮只做本进程的 CS_OWNDC，沿用 [ADR 0277](../adr/0277-paint-into-the-mac-window.md) 的窗口画面和 [ADR 0289](../adr/0289-regions-and-clipping.md) 的裁剪规则。

## 改了什么

- 原来 GetDC、BeginPaint 和擦背景各建一份，放回时收走。程序如果只在初始化时选一次黑画刷，重画时就成了默认白刷。
- [建窗口](../../base/crates/host/src/calls.rs)时按类样式把是否私有记在窗口上。[第一次取](../../base/crates/host/src/calls/paint/private.rs)才占 GDI 表的一项和一份属性。
  在窗口表锁外建，建完再按完整窗口号登记。两条线程都建了就留下先登记的，窗口已经没了就收回。销毁走 remove_window，旧 DC 的完整句柄不能收走同格的新 DC。
- GetDC、普通客户区 GetDCEx、BeginPaint 和擦背景用同一份。保留底座的选入对象、程序裁剪和 SaveDC 记录，也保留 gdi32 在程序内存里直接改的属性。
  挪窗后再取刷新可见矩形。锁住窗口时临时给空范围。公用 DC、整窗 DC 和内存 DC 仍各自领取、放回。
- [更新区](../../base/crates/host/src/calls/paint/clip.rs)与程序自己的裁剪分开。进重画时记矩形，有几块就另记形状。擦背景时可以重入，进一层存外面那层，退一层恢复它。
  两把表锁都放开了才发消息。最外层画完去掉更新区，把画面交出去。ReleaseDC 不代替 EndPaint。

## 两种位数的答卷

[同一份题](../../tools/nt-answers/owndc.c)建两扇同类窗口，第一扇设黑刷、固定宽度字体、文字颜色和裁剪，SaveDC 后改背景模式。放回再拿，另取公用 DC 和第二扇窗的 DC。
原树两种位数都答下面两行。当时还没有加 GetPixel，不能据此说测到了旧版的像素。

~~~text
own release=1 same=0 brush=0 font=0 color=0 mode=0 clip=0
own paint=0 erase=0 color=0 visible=101 after=11 saved=0 restore=0 opaque=1
~~~

改后，先涂白，标两块要更新的地方，再用选着的刷子涂整个客户区。从公用 DC 读回横纵坐标同为 5、20、35 的三个点。两个黑点之间留白。
画完以后，20 回到程序能画的范围，70 仍被程序的裁剪挡住。改过的背景色还在，原来那次 SaveDC 也能恢复。
两种位数各八行逐字相同，节选如下。common 是不带类样式的对照。

~~~text
own release=1 same=1 brush=1 font=1 color=1 mode=1 clip=1
own cache=1 default=1 other=1 inherited=0 owner=1
own paint=1 erase=1 color=1 visible=101 pixels=000000,ffffff,000000 after=10 saved=1 restore=1 opaque=1
own first_gone=1 second_same=1 both_gone=1
common paint=0 erase=0 color=0 visible=101 pixels=ffffff,ffffff,ffffff after=11 saved=0 restore=0 opaque=1
owndc OK
~~~

[窗口集成题](../../base/crates/host/tests/windows.rs)还用同一把刷子再画一次，中间变黑。窗口销毁后再画失败。
底座两架构各过宿主绘图及 GDI 34 项、NT 窗口、绘图、区域及 GDI 106 项，各跳过两项手工计时。x86_64 窗口 10 项通过。
滚动题已有提示「底座还没做 NtUserScrollDC 的 和 Mac 画的标题栏、边框之间的拷贝（子号 0）」。

## 复测和余项

备好配套 rt、两套 MinGW、Python 3 和 Rust，在 Mac 仓库根运行。脚本离线编底座，在 target-cx 里建临时家，跑完清掉。

~~~bash
bash tools/nt-answers/owndc.sh
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验无窗口同进程，没验跨进程、真桌面、多屏和实际绘图软件。
特殊裁剪标志的 GetDCEx 仍单开，传进来的区域仍沿用原有处理。两线程同时作画的先后没有结论，测试只核对同时首次领取。
[真机补题](questions-for-windows.md#b139-私有-dc-和类-dc)问 CS_CLASSDC 换窗和销毁次序，也记录 ReleaseDC 的具体返回值和擦背景句柄。尚无这份真机答卷。
