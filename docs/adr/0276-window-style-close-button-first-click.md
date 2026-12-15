# 0276 Mac 窗口照 Windows 样式、关闭按钮交给程序、点后台窗口的第一下照真 Windows

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0272](0272-mac-events-into-the-input-pipeline.md)（Mac 窗口的事件）、[0273](0273-foreground-focus-timers.md)（前台、焦点）、
  [0275](0275-gdi-windows-mac-half-destroy-hide.md)（普通窗口的 Mac 那一半、DestroyWindow）

## 背景

ADR 0275 以后普通窗口也有 Mac 那一半，可是有四处和真 Windows 不一样：

- **Mac 窗口的样子是写死的。** 一律有标题栏和关闭、最小化按钮，只有「能不能拖大小」跟着 WS_THICKFRAME。没边框的弹出窗口（全屏游戏最常用）
  也被套上了标题栏。
- **关闭按钮不归程序管。** Mac 那边自己把窗口收了，程序不知道。
- **底座没做关窗口那几条消息。** DefWindowProc 不认 WM_SYSCOMMAND、WM_CLOSE，一律答 0，程序没法用默认的办法关窗口；
  `SendMessageW`（NtUserMessageCall 的 0x2b1）一律答 0，窗口过程根本收不到。以前的题碰巧都没用到。
- **鼠标不经过命中测试。** 鼠标消息直接交给程序，没有 WM_NCHITTEST、WM_SETCURSOR；点后台窗口不激活它（没有 WM_MOUSEACTIVATE）；
  落点只看顶层窗口，盖住时也不看 Z 序。

顾问对这一轮提了两条（2026-12-14）：
- 关闭按钮一律答「不关」，把 WM_SYSCOMMAND(SC_CLOSE) 投给窗口的线程，Mac 主线程不等程序回答；
- 点后台窗口的第一下照程序对 WM_MOUSEACTIVATE 的回答。

## 先出题

`tools/nt-answers/w_close.h`，10 道：

| 题 | 怎么问 |
|---|---|
| `close_syscommand` | 前台的 p（后面还有 q）收 SendMessage 发来的 WM_SYSCOMMAND(SC_CLOSE)，记两扇窗口按次序收到的每条消息 |
| `close_refused` | 窗口过程收到 WM_CLOSE 不交给 DefWindowProc |
| `close_message` | 直接发 WM_CLOSE |
| `close_posted` | 投递 SC_CLOSE，取消息时才关 |
| `activate_*`（5 道） | a 在前台，用 SendInput 在后台窗口 b 的客户区点一下左键；b 对 WM_MOUSEACTIVATE 分别答默认的、MA_ACTIVATE、MA_ACTIVATEANDEAT、MA_NOACTIVATE、MA_NOACTIVATEANDEAT |
| `activate_child` | 点在 b 的子窗口上 |

第一遍 `activate_activate` 两版答得不一样：光标挪过去那一下的 WM_MOUSEMOVE 什么时候到不一定，2022 上算进了点击里，2025 没有。
题改成等这条移动到了、派发完再开始记，第二遍 2022、2025 十道答得一字不差，插进存的答案。

## 真 Windows 答的

**关窗口：**
- SC_CLOSE 交给 DefWindowProc，先发 WM_CLOSE；WM_CLOSE 再交给 DefWindowProc，销毁窗口。后面的次序和 DestroyWindow 一样，
  SendMessage 答 0。
- 投递来的 SC_CLOSE 结果一样。
- 窗口过程不把 WM_CLOSE 交给 DefWindowProc，窗口就不关。

**鼠标消息：** 线程从输入队列取到一条，交给程序之前先按次序发这几条：
1. 先问 WM_NCHITTEST，lParam 是屏幕坐标。
2. 是按下鼠标键、窗口所在的顶层窗口又不是前台窗口时，问 WM_MOUSEACTIVATE。
   - wParam 是顶层窗口；lParam 低 16 位是命中测试的结果，高 16 位是消息号。
   - 程序答 MA_ACTIVATE、MA_ACTIVATEANDEAT 时激活顶层窗口：次序和 SetForegroundWindow 一样，只是 WM_ACTIVATE 带 WA_CLICKACTIVE（2）。
   - 激活了的，松开键以后还有一条光标原地的 WM_MOUSEMOVE。
   - 程序答「吃掉」（MA_ACTIVATEANDEAT、MA_NOACTIVATEANDEAT）时，这一下按键不交给程序，松开那一下照旧交给程序。
3. 再发 WM_SETCURSOR：wParam 是光标下的窗口，lParam 和上面一样。被吃掉的那一下也有。
4. 点在子窗口上：
   - 消息给子窗口；
   - 子窗口的 DefWindowProc 把 WM_MOUSEACTIVATE、WM_SETCURSOR 原样交给父窗口；
   - 激活的是父窗口，焦点也给父窗口。

## 决定

1. **Mac 窗口的样子照 Windows 的样式。** `cocoa::style_mask`（AppKit 文档「NSWindow.StyleMask」）：

   | Windows 的样式 | Mac 窗口 |
   |---|---|
   | WS_CAPTION 两位都有 | 有标题栏（Titled） |
   | 再加 WS_SYSMENU | 有关闭按钮 |
   | 再加 WS_MINIMIZEBOX | 有最小化按钮（文档：最小化按钮要和 WS_SYSMENU 一起才有） |
   | WS_THICKFRAME | 能拖大小 |
   | 没有标题栏 | 不要 Mac 的边框（Borderless） |

2. **我们自己的 NSWindow 子类 `KeainieWindow`。** 用公开的 `objc_allocateClassPair`、`class_addMethod` 建。
   - `canBecomeKeyWindow`、`canBecomeMainWindow` 答 YES：AppKit 默认没边框的窗口成不了 key 窗口，没边框的游戏窗口就收不到键盘。
   - `windowShouldClose:` 一律答 NO，把「点了关闭按钮」交给输入线程，由它给窗口的线程投一条 WM_SYSCOMMAND(SC_CLOSE)。
     关不关由程序的 DefWindowProc 和程序自己定；Mac 主线程不等程序，程序卡住时红点照样能点。
3. **DefWindowProc 做了五种：**
   - WM_SYSCOMMAND 的 SC_CLOSE：发 WM_CLOSE；
   - WM_CLOSE：销毁这条线程的窗口；
   - WM_NCHITTEST：客户区里答 HTCLIENT，别处答 HTNOWHERE；
   - WM_MOUSEACTIVATE：子窗口先交给父窗口，父窗口答 0 就激活；
   - WM_SETCURSOR：子窗口先交给父窗口；光标不在自己身上时答 FALSE。
4. **`SendMessageW`（0x2b1）。**
   - 这条线程的窗口：把窗口过程和参数填进 user32 给的 `win_proc_params`，由 user32 在程序里自己调。返回值是完整的 64 位
     （DefWindowProc 那条路要经系统调用的 32 位状态，这条路不用）。
   - 别的线程的窗口、广播：说一次「还没做」。
5. **取消息时做鼠标那一套。**
   - 队列取出一条消息时，顺带说它是不是从输入队列来的（`take_marked`）。程序自己投递的鼠标消息不做命中测试。
   - 放开队列的锁以后，照上面的次序发消息；程序答了吃掉的，PeekMessage、GetMessage 接着取下一条。
   - 滚轮给的是焦点，不做这一套（还没量）。
6. **鼠标落点照 Z 序，再往子窗口里找。** `client_at` 先找光标下面、看得见的顶层窗口里 Z 序最上面的，再一层层找盖住那一点、
   看得见的子窗口；以前遇到盖住的窗口先给前台的，不看 Z 序，也不进子窗口。
7. **ClientToScreen 修好了子窗口。** 表里的客户区本来就是屏幕坐标，以前子窗口又一层层加了一遍父窗口的，算重了
   （`activate_child` 查出来的：光标挪不到子窗口上）。
8. **Mac 输入题加一步「点关闭按钮」。**
   - 脚本的 `close` 找有关闭按钮、看得见的我们的窗口，照点了关闭按钮那样问 `windowShouldClose:`。
   - 程序依次收到 SC_CLOSE、WM_CLOSE、WM_DESTROY，后两条是窗口被 DefWindowProc 销毁时来的。
   - 样式换错、没有关闭按钮的，就收不到这三条。

## 排除的

- **`performClose:`。** AppKit 文档：窗口答 NO 时它要响一声，每轮跑题都响一声不合适。改成直接问我们实现的 `windowShouldClose:`。
- **把 SC_CLOSE 当系统给的事、取消息时发给窗口过程。** 投递的走程序自己的消息循环，程序在循环里过滤消息
  （IsDialogMessage、TranslateAccelerator）时看得到；真 Windows 投递的 SC_CLOSE 结果和发的一样（`close_posted`）。
- **在 Mac 那边用 `acceptsFirstMouse:`。** 主线程的事件循环在 AppKit 派发之前就取到了点击（ADR 0272 的 `nextEventMatchingMask`），
  第一下总能交给 Windows 那边，由程序对 WM_MOUSEACTIVATE 的回答决定，用不着它。

## 结果

整轮检查 r326 的数，填在提交说明里。

- 新题 10 道全对：关窗口 4 道、点后台窗口 6 道。
- **Mac 输入从 41 / 41 到 44 / 44**：多的三条是点关闭按钮以后收到的 SC_CLOSE、WM_CLOSE、WM_DESTROY。
- 宿主测试多了子窗口的 ClientToScreen，样式换算有单元测试，鼠标落点的测试改成照 Z 序、带子窗口。

## 没做的

- **Cmd-Q、Dock 的「退出」。** 顾问第 2 条，单独一轮：照真 Windows 注销时的 WM_QUERYENDSESSION、WM_ENDSESSION 出题，
  程序拖着不退也保证进程最后结束。
- **无边框全屏。** 顾问第 4 条，单独一轮：
  - 窗口层级用 NSFloatingWindowLevel 对应 WS_EX_TOPMOST；
  - 在前台时用 presentationOptions 让菜单栏、Dock 自动隐藏；
  - 有刘海的屏照程序要的整块矩形给。
- **SendMessage 给别的线程的窗口。** 要等那条线程取消息时调、这边等着，还要处理互相发的。要先出题。
- **非客户区。** 标题栏、边框的命中测试，WM_NCLBUTTONDOWN 这些都还没做（Mac 那一半自己有边框）。
- **光标的样子。** WM_SETCURSOR 的 DefWindowProc 还不设光标。
- **WM_SYSCOMMAND 的别的命令。** 最小化、最大化、移动、改大小都还没做。
