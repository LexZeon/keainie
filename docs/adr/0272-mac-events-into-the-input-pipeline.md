# 0272 Mac 窗口里的键盘、鼠标进来：主线程转 AppKit 的事件循环，一条输入线程交给 ADR 0271 那条路

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0237](0237-mac-main-thread-for-mac.md)（Mac 的主线程留给框架）、[0238](0238-real-mac-window-for-dxmt.md)（窗口在 Mac 上的那一半）、
  [0258](0258-dispatch-and-translate.md)（TranslateMessage）、[0271](0271-input-pipeline.md)（输入管道）

## 背景

ADR 0271 把底座里的输入管道做好了，程序的 SendInput 走它，和真 Windows 一字不差。可 Mac 的主线程一直只转 CoreFoundation 的 run loop
（`CFRunLoopRun`），从来不取 AppKit 的事件：AppKit 的事件只有有人调 `nextEventMatchingMask:…` 才从窗口服务器取进来，没人取的话
窗口收不到键盘鼠标，过一会儿还会被当成「没有响应」。

## 决定

1. **主线程换成 AppKit 的事件循环**（`main_thread::use_event_pump`、`cocoa::pump`）：头一个窗口摆出来、`finishLaunching` 以后，
   叫停正转着的 run loop，主线程改转自己的循环：`nextEventMatchingMask:NSEventMaskAny untilDate:distantFuture inMode:NSDefaultRunLoopMode dequeue:YES`，
   每个事件包在自己的 autorelease pool 里。交给主线程的事照样做：取事件时转的 run loop 也在「通用」那组模式里，ADR 0237 的源挂在那儿。
   开出去的线程做完时放一个 NSEventTypeApplicationDefined 事件叫醒它。不开窗口的程序不受影响（还是 CFRunLoop，不装 AppKit）。
2. **换成 Windows 的说法**（`mac_input`）：
   - 键：Mac 的键码（苹果 SDK 公开的 `HIToolbox/Events.h` 的 `kVK_*`，是键的位置）按美式键盘的同一个位置换成虚拟键，扫描码照文档的
     扫描码表（补上了 F13 到 F24、102 键键盘多的那个键）；小键盘 Enter 是带扩展位的回车。Option 当 Alt。
     Command 组合键留给 Mac（交给 AppKit），Command、Fn、音量、Clear、JIS 的英数和かな不交给程序。
   - 修饰键：AppKit 只给 flagsChanged（哪个键变了、变了以后的修饰键位），按没按自己记：位没了左右都算松开，位还在就是这个键翻一下；
     Caps Lock 每按一下只来一次，交给程序时按下再松开。
   - 鼠标：`locationInWindow` 换到屏幕上（`convertPointToScreen:`）、上下翻过来；挪、拖都是挪，左、右、中键（buttonNumber 2）按下松开。
     窗口要 `setAcceptsMouseMovedEvents:YES` 才有挪的事件。鼠标事件照样交给 AppKit（标题栏、边框、关闭按钮要它）；按键不交（没有视图收，会「嘟」一声）。
   - 滚轮：`deltaY` 是行，一行 120（文档「WM_MOUSEWHEEL」的 WHEEL_DELTA），不够一个单位的留到下一次。
3. **一条专门的输入线程**：主线程只往通道里放、马上回来，输入线程拿底座的锁走 ADR 0271 那条路（和 SendInput 共用 `press`、`move_cursor`、
   `mouse_button`、`wheel`）。Windows 的线程可能正拿着窗口表、窗口那一半的锁等主线程建窗口（`on_main`），主线程不碰这些锁就不会互相等死。
   真 Windows 也是一条专门的线程把硬件输入分给各线程的队列。这条线程和主线程一样排（`QOS_CLASS_USER_INTERACTIVE`）。
4. **TranslateMessage 看线程看到的键**（ADR 0258 当时还没有按键状态）：美式布局，Shift、Caps Lock 换大小写和上档的符号，
   只按 Ctrl 时字母出控制字符 1 到 26、`[` `\` `]` 出 27 到 29、回车出 10、退格出 127，Ctrl+Alt 不出字。
5. **每轮自动跑的题**（`tools/nt-answers/macinput.c`、`macinput.sh`，round.sh 的「Mac 输入」）：环境变量 `KEAINIE_BASE_FAKE_INPUT`
   给一个脚本，头一个窗口摆出来以后照它用 CoreGraphics 公开的 `CGEventCreate*` 造事件，`eventWithCGEvent:` 换成 NSEvent，
   `postEvent:atStart:` 放进 AppKit 的队列：和真的键盘鼠标走同一条路（事件循环、换算、输入线程、管道、TranslateMessage），
   不碰真的光标，也不需要辅助功能权限。期望的消息照 ADR 0271 真 Windows 答过的规矩手写。

## 结果

- 先写的测试：键码对照（字母、数字、符号、回车和小键盘 Enter、退格和向前删除、方向键、F1/F10/F13、小键盘、左右 Shift、Option、右 Control，
  不交的键，每个交的键都有扫描码）；修饰键的按下松开（左右交替、位没了一起松开、Caps Lock）；滚轮的余数；TranslateMessage 的 Shift、Caps Lock、Ctrl。
- 「Mac 输入」42 / 42，连跑三次一样：A、Shift+A（WM_CHAR 'A'）、Option+A（WM_SYSKEYDOWN、WM_SYSCHAR、松开 Alt 是 WM_KEYUP）、方向键（扩展位）、
  回车、按住不放（第 30 位）、左右 Ctrl 和 Shift、挪鼠标、左中右键（先挪过去再按，客户区坐标、MK_ 位）、滚轮 ±120 和 3 行 360，
  最后线程看到的 Shift、Alt、A 和光标位置。

## 还没做

- 普通（GDI）窗口在 Mac 上还没有窗口（ADR 0238），现在只有 D3D 程序的窗口收得到键盘鼠标；真键盘、真鼠标（经窗口服务器）的实测。
- 点别的窗口激活它（WM_MOUSEACTIVATE，要在窗口那条线程上做）、SetForegroundWindow、SetFocus、SetTimer 这几个调用。
- 键盘布局（法式、德式按布局换虚拟键和字符，`UCKeyTranslate`）、输入法、死键；侧键、横向滚轮、触控板的精细滚动；
  锁鼠标和相对移动（原始输入 WM_INPUT）；Retina 上点和像素的换算；Command 设成 Windows 键或 Ctrl 的选项。

## 后来

- 2026-12-14 [ADR 0273](0273-foreground-focus-timers.md)：SetForegroundWindow、SetFocus、SetTimer 做了；Mac 那边显示、激活不再用 `activateIgnoringOtherApps:YES` 硬抢，改用协作式的 `activate`，让不过来就让 Dock 图标跳一下（顾问审 0272 的意见）。
- 2026-12-14 [ADR 0275](0275-gdi-windows-mac-half-destroy-hide.md)：普通窗口也有 Mac 那一半了，Mac 输入题去掉 D3D11 交换链，改用 SetTimer、GetMessage 等（41 行期望，少了 `MacInput/device` 那一行）。
