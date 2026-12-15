# 0275 普通窗口也有 Mac 那一半：显示时建、隐藏时收、销毁时关；DestroyWindow、ShowWindow(SW_HIDE) 照真 Windows

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0233](0233-showing-a-window.md)（显示窗口）、[0238](0238-real-mac-window-for-dxmt.md)（Mac 那一半）、
  [0272](0272-mac-events-into-the-input-pipeline.md)（Mac 窗口的事件）、[0273](0273-foreground-focus-timers.md)（前台、焦点）

## 背景

ADR 0272、0273 以后 Mac 窗口里的键盘鼠标进得来，前台、焦点、计时器也照真 Windows 了，可 Mac 那一半（`NSWindow`）只有 DXMT
借窗口记录时才建：普通的 GDI 窗口在 Mac 上根本没有窗口，收不到键盘鼠标（`macinput.c` 为此在窗口上建了一个 D3D11 交换链）。
查下来还缺两样，不补就不能给每个窗口建：

- 底座没做 `NtUserDestroyWindow`：DestroyWindow 答「没做」（FALSE），窗口一直在表里、计时器照走；建了 Mac 窗口就关不掉。
  旧题 `Window/destroy`、`destroy_detail` 一条消息也没有，`owner_after_destroy` 答错；`after_destroy` 是碰巧对的——
  底座的 IsWindow（`NtUserCallHwnd` 子号 10）也没做，一直答 0。
- ShowWindow 只认显示的几种，SW_HIDE 什么也不做：Mac 那一半收不回来，活动窗口藏起来以后也不换。

## 先出题

`tools/nt-answers/w_destroy.h`（窗口题的一段，`probe_focus()` 以后）：

- `destroy_tree`：前台的顶层窗口 p 带一个子窗口 c、一个被它拥有的弹出窗口 o，后面还有一个顶层窗口 q；销毁 p，
  记每个窗口按什么次序收到哪些消息（0x0090、WM_WINDOWPOSCHANGING/CHANGED 的标志、WM_DESTROY、WM_NCDESTROY、WM_PARENTNOTIFY、
  激活、焦点），前台、活动、焦点交给谁，四个还在不在；
- `destroy_hidden`（看不见的）、`destroy_twice`、`destroy_bad`、`destroy_other_thread`、`destroy_queue`（投递给它的消息、它的计时器）；
- `hide_active`：SW_HIDE 隐藏活动窗口；
- `hide_flags`：第一遍发现刚隐藏时 WM_WINDOWPOSCHANGED 多给的 0x20000000 主窗口有、被拥有的弹出窗口没有，加一道分辨：
  普通的、没主人的弹出窗口、有主人的、工具窗口、有主人但 WS_EX_APPWINDOW 的五种，各 SW_SHOWNA、再 SW_SHOWNA、SW_HIDE 一次。

GitHub 的 Windows Server 2022、2025 各跑两遍，8 道新题两版一样，用 `take-section.py --add` 插进两份存的答案。

## 真 Windows 答的

- DestroyWindow：顶层窗口先收 0x0090（文档没有这个号，wParam、lParam 都是 0，子窗口不收）；看得见的先隐藏
  （WM_WINDOWPOSCHANGING 带 SWP_HIDEWINDOW|SWP_NOACTIVATE|SWP_NOZORDER|SWP_NOMOVE|SWP_NOSIZE、窗口在 0,0 0x0，
  WM_WINDOWPOSCHANGED 带真的位置）；它拥有的窗口整个销毁完（自己的 0x0090、隐藏、WM_DESTROY、WM_NCDESTROY）；
  它是活动窗口的，接着激活下一个（次序和 SetForegroundWindow 一样）；最后 WM_DESTROY 先父后子、WM_NCDESTROY 先子后父。
  子窗口不另外隐藏，没有 WM_PARENTNOTIFY。没有下一个可激活的（`destroy_detail`）：WM_NCACTIVATE(0)、WM_ACTIVATE(WA_INACTIVE, 0)、
  WM_ACTIVATEAPP(0, 别的线程)、焦点拿走，WM_NCACTIVATE(0) 后面没有 WM_GETICON（已经藏起来了，不画标题栏）。
- 不在的、销毁过的答 FALSE、错误码 1400；别的线程的答 FALSE、错误码 5，窗口还在。投递给它的消息、它的计时器都取不到了。
- SW_HIDE：WM_SHOWWINDOW(FALSE, 0)，WM_WINDOWPOSCHANGING 带 SWP_HIDEWINDOW|SWP_NOSIZE|SWP_NOMOVE，WM_WINDOWPOSCHANGED 多了
  SWP_NOZORDER；接着激活下一个。不是活动窗口的多带 SWP_NOACTIVATE。原来看得见的答 24（再显示一个看得见的也答 24）。
- 多给的那一位：刚显示的 0x10000000 工具窗口没有，别的都有；刚隐藏的 0x20000000 工具窗口、有主人的没有，带 WS_EX_APPWINDOW 的有。

## 决定

1. **DestroyWindow**（`Calls::destroy`）照上面的次序。窗口过程在 WM_DESTROY 里又销毁它的，不再从头来一遍（记着正在销毁的）。
   WM_NCDESTROY 发完才从表里拿掉：投递的消息、计时器、前台、活动、焦点里是它的清掉，Mac 那一半关掉（放了锁再关，关要等主线程）。
2. **下一个活动窗口**（`Windows::next_active`）：看得见、没禁用、不是 WS_EX_NOACTIVATE 的顶层窗口，不是它自己、不是它拥有的；
   它的主人合适就先给主人（对话框关了回到主窗口），不然给 Z 序最上面的。一个也没有，前台离开这个程序：WM_ACTIVATEAPP 的 lParam
   给 4（`OUTSIDE_THREAD`：真 Windows 给接着拿前台的那个程序的线程；底座里没有别的程序的窗口，线程号从 0x104 起、进程号是 Mac 的进程号乘 4，
   4 不会撞上）。子窗口的 Z 值以前取顶层窗口里最大的加一，兄弟之间一样大，改成取全表最大的加一。
3. **SW_HIDE** 和 SetWindowPos 的 SWP_HIDEWINDOW 都走 `place`：清 WS_VISIBLE、不激活自己、WM_WINDOWPOSCHANGED 加 SWP_NOZORDER；
   多给的那一位照 `show_hide_extra`（五种窗口的表）。
4. **Mac 那一半**：顶层窗口刚显示时建（`place` 里，没有就建，有就摆出来），刚隐藏时 `orderOut:`，销毁时关。显示时是前台窗口的
   成为 key 窗口、请 Mac 协作式地让这个程序到前台，不激活的（SW_SHOWNOACTIVATE、SWP_NOACTIVATE）只 `orderFront:`；
   看不见的窗口被激活时不往前摆（不然 Mac 那边先露出来）。
5. **不开 Mac 窗口的开关**：环境变量 `KEAINIE_BASE_HEADLESS` 有值时不建 Mac 那一半，窗口照样建、照样收发消息，和 Wine 的 null
   显示驱动一个意思。`round.sh` 跑窗口题时开着：题里几十扇窗口不往屏幕上弹、不抢前台，答案也不跟着有没有人在用这台 Mac 变；
   Mac 那一半由 Mac 输入题管。
6. **Mac 输入题改用普通窗口**：`macinput.c` 去掉 D3D11 交换链，3 秒改用 SetTimer、GetMessage 等，最后 DestroyWindow；
   期望里 `MacInput/device ok` 那一行没了（42 行变 41 行）。`macinput.sh` 不再要 DXMT。

## 排除的

- 只在 ShowWindow 里建 Mac 那一半：SetWindowPos 带 SWP_SHOWWINDOW 也会显示，放在两条路都走的 `place` 里。
- 窗口题也开真 Mac 窗口跑：每轮几十扇窗口弹出来、抢前台；以后 Mac 那边的激活（程序被切到后台）要同步回 Windows，
  有人在用这台 Mac 时答案会跟着变。
- 无边框的弹出窗口照 Windows 样式建成没边框的 NSWindow：AppKit 默认没边框的窗口成不了 key 窗口，键盘、挪鼠标的事件可能就不来了，
  要先有自己的 NSWindow 子类（`canBecomeKeyWindow`），下一轮和关闭按钮一起做。

## 结果

- 先写的测试：`base_nt::window` 的子窗口、拥有的、下一个活动窗口（`children_owned_and_next_active`）、五种窗口多给的那一位
  （`extra_bit_when_shown_or_hidden`）；宿主这一层销毁唯一的窗口、隐藏活动窗口的整串消息（`tests/windows.rs` 的
  `destroying_the_only_window`、`hiding_the_active_window_activates_the_next`）。以前的「已经看得见答 1」改成 24。
- 窗口题 314 / 344 → **325 / 352**：8 道新题全对，旧题 `destroy`、`destroy_detail`、`owner_after_destroy` 也对了，没有新错。
- **Mac 输入 41 / 41**：普通窗口收得到键盘、鼠标、滚轮了（以前要借 D3D 交换链）。
- 整卷 2046 / 2107、按调用 62 / 72、三角形 12 / 12、小游戏 47 / 47（D3D 拿到的是显示时就建好的 Mac 窗口）、管道 20 / 20、
  真程序 46 / 47、经运行时 ntdll 的测试 7 / 7 不变，棘轮过；底座测试两种架构、clippy 两种架构都过。
- round.sh 现在存下窗口题的错误输出，列出底座说「还没做」的调用：14 种，大多是画（BeginPaint、EndPaint、GetDC、InvalidateRect、
  ValidateRect、CreateCompatibleDC、OpenDCW），正好是这一组第三轮要做的。按子号分派的四种调用（CallOneParam、CallTwoParam、
  CallHwnd、CallHwndParam）不认识的子号也每种说一次，不再悄悄答 0。

## 没做的

- Mac 窗口的关闭按钮：现在点了 Mac 那一半自己关掉，程序不知道。下一轮：NSWindow 子类实现 `windowShouldClose:`（AppKit 文档
  「NSWindow performClose:」：窗口自己实现了也问它），给 Windows 那边发 WM_SYSCOMMAND(SC_CLOSE)，DefWindowProc 照文档变成 WM_CLOSE、
  DestroyWindow；同一个子类让没边框的窗口成得了 key 窗口，Mac 窗口照 Windows 样式（标题栏、关闭、最小化、能不能拖大小）。
- 直接销毁子窗口时给父窗口的 WM_PARENTNOTIFY（文档有，还没出题）。
- 普通窗口画的东西还到不了 Mac 窗口上（BitBlt、WM_PAINT 到屏幕），Mac 窗口现在是空的。
- 被拥有的窗口在 Mac 上浮在主人上面（`addChildWindow:ordered:`）。
