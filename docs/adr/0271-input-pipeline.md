# 0271 键盘、鼠标输入走一条路：SendInput 进输入队列，键的状态、光标、消息里的时间和位置照真 Windows

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0240](0240-message-queue-and-real-windows-triangle.md)（消息队列投递的那一半）、[0258](0258-dispatch-and-translate.md)（派发、TranslateMessage）、
  [0261](0261-raw-input-registration.md)（原始输入的登记）

## 背景

新一组底座要把 Mac 真的键盘鼠标接进来（困难地图那一行；顾问建议先接输入，再定 OpenGL、Vulkan 那一半）。查下来，底座的 Mac 主线程转的是
CoreFoundation 的 run loop，从来不取 AppKit 的事件，窗口根本收不到按键鼠标；底座这一侧也还没有「输入」：消息队列只有投递的消息，
没有键的状态、光标位置，MSG 里的 pt 是 0。

所以分两轮：这一轮先把底座里的那条路做好，程序的 `SendInput` 走它，真 Windows 能答题；下一轮 Mac 窗口的事件接到同一条路上。

## 决定

1. **两份键的状态**（`base_nt::input`）：「此刻的」全系统一份（`Keyboard`，GetAsyncKeyState 看它），按键、鼠标键一来就变；
   每条线程一份「自己看到的」（GetKeyState、GetKeyboardState），取走按键、鼠标按键消息时才变。翻转位每次按下翻一下，按着不放不翻。
   左右两个的键（Shift、Ctrl、Alt）连同不分左右的那个一起记；消息的 wParam 给不分左右的，队列里另带着分左右的那个，
   线程取走时照它更新（真 Windows 只给 VK_RSHIFT 时消息里扫描码是 0，GetKeyState 照样分得清左右）。
2. **按键换成消息**：lParam 照文档的 Keystroke Message Flags；扫描码、扩展位照 SendInput 给的放，不自己补（只给虚拟键时扫描码就是 0）；
   只给扫描码时虚拟键照美式键盘反查。系统键：按着 Alt、没按 Ctrl 时的键和 F10；松开 Alt 本身时，按下 Alt 以后来过别的键的系统键消息
   就是 WM_KEYUP，没来过是 WM_SYSKEYUP；第 29 位是这次变了以后 Alt 还按着。
3. **输入另排一队**（`base_nt::queue`）：投递的都取不到了才取输入的（文档「About Messages and Message Queues」），WM_QUIT 在两队都取完以后；
   GetQueueStatus 认 QS_KEY、QS_MOUSEMOVE、QS_MOUSEBUTTON，PeekMessage 认 PM_QS_*。和队尾还没取的那条合并：
   同一个窗口的鼠标移动只留最后一次，滚轮把转的量加起来。
4. **鼠标**：底座记着光标位置（GetCursorPos、SetCursorPos）。光标真挪了，光标下面那个看得见的顶层窗口收到 WM_MOUSEMOVE；
   鼠标键给光标下面的窗口，坐标是客户区里的，wParam 是变了以后按着的 MK_ 位；滚轮给键盘焦点，lParam 是屏幕坐标。
   SendInput 的相对移动不加速，绝对坐标照主屏 0 到 65535。
5. **消息里的时间、位置**：MSG 的 pt 是投递那一刻的光标位置；取消息时把时间、位置写进 TEB 的 `Win32ClientInfo`（借来的 user32 的
   GetMessageTime、GetMessagePos 直接读它）。消息的时间用最近一次写进共享数据页的 TickCount：按这一刻现算的比程序读到的
   GetTickCount 快一格，程序拿 GetTickCount 减它会是负的。
6. ClientToScreen、ScreenToClient（`NtUserCallHwndParam` 的 0、23 号，对接表钉着版本）：子窗口沿父窗口一层层加上去。

依据：文档「SendInput」「KEYBDINPUT」「MOUSEINPUT」「Keyboard Input Overview」「WM_KEYDOWN」「WM_SYSKEYDOWN」「GetKeyState」「GetAsyncKeyState」
「GetKeyboardState」「WM_LBUTTONDOWN」「WM_MOUSEWHEEL」「SetCursorPos」「GetMessagePos」「MSG」「GetQueueStatus」，和真 Windows 2022、2025 答的
`Window/input_*` 33 道（新题，`w_input.h`；GitHub 的 Windows 运行器是交互桌面 WinSta0，窗口能当前台，SendInput 进得去）。

## 结果

- 底座上 33 道输入题和真 Windows 一字不差（改之前 `SendInput` 答 0，一条消息都没有）。
- 先写的测试：`base_nt::input` 里 lParam 的各位、按住不放、扩展位只看给的；只按 Alt、Alt+A、Ctrl+Alt+A、F10 四串按键和真 Windows 的消息号、
  wParam、lParam 一字不差；左右 Shift；扫描码来回；鼠标的 MK_ 位和坐标。队列里投递的先取、PM_QS_* 只要哪几种、没取走的不改线程看到的键、
  WM_QUIT 在最后；移动、滚轮合并，隔着别的窗口的不合。窗口表里光标下面是哪个客户区。

## 还没做

- Mac 窗口的事件（下一轮）：主线程取 NSEvent，按键、鼠标、滚轮接到这条路上；锁鼠标、相对移动；键盘布局、输入法。
- KEYEVENTF_UNICODE（VK_PACKET 换成字符）、鼠标的侧键（XBUTTON）、横向滚轮、鼠标捕获（SetCapture）、非客户区的鼠标消息、
  Z 序和子窗口里的命中、SetCursorPos 跟着挪 Mac 的光标、32 位程序的 INPUT。
