# 0355 一扇窗口没响应，别的窗口还能操作

- 日期：2026-12-27
- 状态：试做（B181）。[等待表和实测](../research/hangs.md)，[待答问题](../research/questions-for-windows.md#hangsb181)。
- 依据：ADR 0202 的事实和代价。不开常驻看门线程，红点按下、确实要等另一线程时才看队列。

## 依据

微软 [IsHungAppWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-ishungappwindow)、
[消息队列](https://learn.microsoft.com/windows/win32/winmsg/about-messages-and-message-queues)、
[DisableProcessWindowsGhosting](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-disableprocesswindowsghosting)。
顶层窗口失去响应时，系统能代用户移动、调整和关闭。程序可以为整个进程永久关掉替身。
[SendMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-sendmessagew)、
[SendMessageTimeoutW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-sendmessagetimeoutw)
和[真 Windows 2025](../../tools/nt-answers/window/windows-2025.tsv) 的 thr_hung_*、thr_timeout_zero、thr_timeout_while_busy
区分应用自己要求的等待、判断失去响应和发出前检查。不能给全部 SendMessage 加五秒超时。

## 决定

1. 沿用 ADR 0276 的 NSWindow 和最后一帧。苹果 [NSAlert 的窗口表单](https://developer.apple.com/documentation/appkit/nsalert)
   只挡住所属窗口。AppKit 主线程发出红点事件就返回。输入线程查可见、可用的顶层窗口及关闭项，
   用 IsHungAppWindow 同一把尺子（五秒不看完整输入，正在等完整输入除外）。符合时异步开表单，等用户选，别的窗口仍走原来的键鼠通道。
   等待、撤销都不投关闭。只有明确选结束、整只 HWND、Mac 窗口和本次停顿起点仍一致，才走本进程已有的退出路径。
   提示说明程序的所有窗口都会关闭，可能丢失未保存的改动。没有用窗口标题拼提示。默认等待、按钮文案和退出码沿用本项目的取舍。
   补丁 0517 通过底座约定的 NtUserCallNoParam 子号关掉替身，此后仍投 SC_CLOSE，IsHungAppWindow 照答。
2. 底座内部跨线程通知采用 SendMessageTimeout 的思路。看得见部分输入的按 Queue::quiet 处理。正在等别的线程回信、
   或只等 QS_SENDMESSAGE 的随时做得了来信，不算没响应（Queue::silent）。
   已经失去响应就跳过等待，否则给五秒，期间接来信不重置期限。截止时还没动手的普通请求撤销。
   程序自己调的 ShowWindow、SetWindowPos、SetWindowLong、SetParent、SetWindowRgn 不在内，照旧等到对面做完：
   微软 [ShowWindowAsync](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-showwindowasync) 和 SWP_ASYNCWINDOWPOS 才是给不想等的用的。
   已经进入回调且借了调用方指针的要等归还，不能让对面碰已释放的内存。当前线程执行中的程序代码也不能抢断。
   [EnableWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-enablewindow) 的 WM_CANCELMODE 不能否决禁用。
3. [DestroyWindow](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-destroywindow)、
   [WM_DESTROY](https://learn.microsoft.com/windows/win32/winmsg/wm-destroy)、[WM_NCDESTROY](https://learn.microsoft.com/windows/win32/winmsg/wm-ncdestroy)
   和 [farchild 的 close](../../tools/nt-answers/farchild/windows-2025.txt) 要求连带收尾。跨线程弹窗、子树的两步交创建线程，
   超时仍留在它的队列。醒来核对整只句柄和主从关系，已换父亲或换主的跳过。直接毁别人线程的窗口仍拒绝。
4. 跨进程父子通知用带 SMTO_ABORTIFHUNG 的 SendMessageTimeout。窗口操作沿用一秒传输余量。
   排队、收、发共用截止时刻，没消息队列或无法另开线程也照做。苹果 setsockopt(2) 的超时按次计算，故每段只给剩余时间。
   专线读到半包就超时则整条放掉。短问答和前台通知沿用原预算，分别二十秒和半秒，父子状态同步仍为一百毫秒。

## 边界

以上是底座保护自身的等待预算和 Mac 交互选择。Windows 在多久后落实禁用、同进程忙孩子何时从树上消失，
须等 hangs.c 的答案再校准。没有增加可枚举的 Windows 替身句柄，不接管应用自绘的假标题栏。
同一条 Windows 线程卡在程序内部时，不能替它执行窗口过程。Mac 真窗口、跨进程尚待外验。
