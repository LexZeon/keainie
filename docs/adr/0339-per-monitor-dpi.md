# 0339 底座按窗口落在哪块屏选 DPI

- 日期：2026-12-27
- 状态：试做。接着 [0331](0331-base-hidpi.md)，取代其中所有屏幕沿用主屏倍数的决定。

## 依据

微软的[高清桌面程序说明](https://learn.microsoft.com/en-us/windows/win32/hidpi/high-dpi-desktop-application-development-on-windows)区分不感知、系统感知和每显示器感知。
[GetDpiForWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getdpiforwindow) 看窗口的感知，
[GetDpiForMonitor](https://learn.microsoft.com/en-us/windows/win32/api/shellscalingapi/nf-shellscalingapi-getdpiformonitor) 的有效 DPI 还受调用方感知影响。
[MonitorFromWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-monitorfromwindow) 选交集最大的屏，最小化时看还原位置。
[EnumDisplayMonitors](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumdisplaymonitors) 给了 DC 就在 DC 的坐标里取交集。

[WM_DPICHANGED](https://learn.microsoft.com/en-us/windows/win32/hidpi/wm-dpichanged) 带新 DPI 和建议矩形，程序可用 SetWindowPos 采纳。
V2 顶层窗口可以在 [WM_GETDPISCALEDSIZE](https://learn.microsoft.com/en-us/windows/win32/hidpi/wm-getdpiscaledsize) 改建议大小。
子窗口先[从下往上](https://learn.microsoft.com/en-us/windows/win32/hidpi/wm-dpichanged-beforeparent)收到通知，父窗口处理后再[从上往下](https://learn.microsoft.com/en-us/windows/win32/hidpi/wm-dpichanged-afterparent)通知。

苹果 CoreGraphics 的 CGDisplayBounds 给点，[显示模式的像素宽](https://developer.apple.com/documentation/coregraphics/cgdisplaymode/pixelwidth)
和宽度用来算倍数。AppKit 的[窗口移动通知](https://developer.apple.com/documentation/appkit/nswindow/didmovenotification)
和[屏幕配置变化通知](https://developer.apple.com/documentation/appkit/nsapplication/didchangescreenparametersnotification)
分别报告拖动和显示配置变动。

## 决定

- 默认按每块屏的模式取一倍或两倍。系统 DPI 保留启动时主屏的值。不感知的仍画 96 DPI。
  这两类窗口的画面按原来的点数交给 AppKit，显示时由它缩放。每显示器感知的顶层窗口建窗和移动都重新选屏。
- 窗口表保留 0331 的单位。比较交集时先把各屏换到同一扇窗口的单位。
  对程序给出的像素桌面从主屏开始，按相接的边拼入相邻屏。换屏幕坐标先减本屏原点，换单位，再加另一边的原点。
  这样主屏右边 1000 点接两倍副屏时，副屏第一列是 1000，光标、弹窗和桌面截图都用这一列。
  拼接方法是底座对 Mac 桌面的映射选择。三块以上不规则排列还要实测。
- AppKit 的回调只送事件。显示配置变了就重读整组范围和倍数，通知各窗口的所属线程。
  可见窗口整扇落在桌面外时，底座把它放回最近工作区。和程序自己挪窗一样，重算后有效 DPI 变了才发消息。
  在窗口过程外取子树快照，放锁后回调。程序可以改大小、重入、销毁窗口，回来要核对位置、归属和布局是否还有效。
- 建议矩形用目标屏上的位置和原来的点数，V2 返回 TRUE 时采用它填回的尺寸。切换窗口单位、更新画面后由程序决定是否采纳。
  和原来同倍数、配置没变的桌面仍用缓存，查矩形不取显示器锁。没有改借来的 Wine。

## 等答案

[双屏题](../../tools/nt-answers/dpiscreens.c) 记录隐藏窗口跨屏时的建议原点、刚好各占一半时的归属、
询问大小与子窗口通知的相对次序、回调里查父子 DPI 的结果，以及进程和线程声明不同的显示器查询。
这些细节还没有真 Windows 的答案。测试只核对文档约束和本地坐标能否往返，实测范围见[高清屏记录](../research/hidpi.md)。

## 补记（B187，2026-12-28）

Apple NSWorkspace 的 [didWakeNotification](https://developer.apple.com/documentation/appkit/nsworkspace/didwakenotification)
和 [screensDidWakeNotification](https://developer.apple.com/documentation/appkit/nsworkspace/screensdidwakenotification)
与 AppKit 的屏幕参数通知是不同的入口。微软 [WM_DISPLAYCHANGE](https://learn.microsoft.com/en-us/windows/win32/gdi/wm-displaychange)
报告显示变化，[WM_POWERBROADCAST](https://learn.microsoft.com/en-us/windows/win32/power/wm-powerbroadcast) 报告电源事件。

沿用[恢复通知](../research/macfeel.md)的两个时点。自动恢复时、屏幕醒来或用户首次输入时分别重查一次。
若拿不到有效的屏幕列表或边界，沿用旧布局，避免把窗口搬到兜底屏。已有布局相同时保留原快照，
避免打断重入中的 DPI 处理。恢复重查只在布局有变时补排窗口事件。显式屏幕参数通知仍单独处理。
这是底座衔接两种通知的选择。没有推定 Windows 两种消息的相对顺序。见[替身实测](../research/multi.md)。
