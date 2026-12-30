# 0273 前台、焦点、计时器：SetForegroundWindow、SetFocus、SetTimer 照真 Windows，换前台时别的线程在自己取消息时收到，Mac 那边不硬抢

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0233](0233-showing-a-window.md)（显示窗口）、[0240](0240-message-queue-and-real-windows-triangle.md)（投递的消息队列）、[0271](0271-input-pipeline.md)（输入管道）、
  [0272](0272-mac-events-into-the-input-pipeline.md)（Mac 窗口的事件）

## 背景

ADR 0272 以后 Mac 窗口里的键盘鼠标进得来了，可游戏常用的三样还答「没做」：SetForegroundWindow、SetFocus、SetTimer
（`macinput.c` 因此只能用 PeekMessage 加 Sleep 转）。底座的激活只会「第一个窗口显示时激活它」，原来的活动窗口失去激活、
焦点从一个窗口换到另一个、别的线程的窗口当前台都没做；队列里没有计时器，GetMessage 等不到 WM_TIMER，
MsgWaitForMultipleObjectsEx、PostThreadMessage 也答「没做」。建窗口时给了 WS_VISIBLE 的，底座不显示。

顾问审 0272 时提醒：SetForegroundWindow 照真 Windows 的前台锁规矩出题；Mac 那边用协作式的 `activate`，别强抢别的程序的焦点。

## 先出题

`tools/nt-answers/w_focus.h`（窗口题的一段）：同一条线程开两个顶层窗口 a、b，另一条线程开 c，记下每个窗口按什么次序收到
WM_ACTIVATE、WM_NCACTIVATE、WM_ACTIVATEAPP、WM_SETFOCUS、WM_KILLFOCUS、WM_IME_SETCONTEXT、WM_IME_NOTIFY、WM_WINDOWPOSCHANGING/CHANGED
（两条线程各记各的，等的时候转消息），窗口、线程换成名字打；计时器的答的号、WM_TIMER 的各项、到点前不来、不取只攒一条、
排在投递的后面、换间隔、撤掉、没有窗口的、带回调的、别的线程的窗口、不在的窗口、PM_NOREMOVE、只要某几种、GetMessage 等得到。
时间只打对不对得上。GitHub 的 Windows Server 2022、2025 各跑两遍，答案一样；跟时机有关的两处（PM_NOREMOVE 看过、取走以后马上再取
有没有，2022、2025 和两次跑答得不一样）从题里去掉。

真 Windows 答的（摘要）：

- SetFocus 给本线程另一个顶层窗口：先激活它——原来的活动窗口 WM_NCACTIVATE(0)、WM_ACTIVATE(WA_INACTIVE, 新的)，新的
  WM_WINDOWPOSCHANGING、WM_WINDOWPOSCHANGED（Z 序真变了才有）、WM_NCACTIVATE(1)、WM_ACTIVATE(WA_ACTIVE, 原来的)，DefWindowProc 把焦点给它；
  接着 SetFocus 照样再换一次（KILLFOCUS、SETFOCUS 都发给它自己），答的是那时的焦点。
- 换焦点：原来的 WM_KILLFOCUS(新的)、WM_IME_SETCONTEXT(0)，新的 WM_IME_SETCONTEXT(1)，换了窗口时原来的 WM_IME_NOTIFY(关状态窗口)、
  新的 WM_IME_NOTIFY(开状态窗口)，最后新的 WM_SETFOCUS(原来的)。WM_IME_NOTIFY 是两边的 WM_IME_SETCONTEXT 都发完以后才来的，
  不在 DefWindowProc 里。焦点已经在它身上的什么也不发；SetFocus(NULL) 只拿走。不在的窗口答 0、错误码 1400，别的线程的窗口答 0、错误码 5。
- SetForegroundWindow 给别的线程的窗口：自己这条线程 WM_NCACTIVATE(0)、WM_ACTIVATE(WA_INACTIVE, 0)、每个顶层窗口 WM_ACTIVATEAPP(0, 那条线程)、
  拿走焦点，GetActiveWindow、GetFocus 变 0；那条线程 Z 序、每个顶层窗口 WM_ACTIVATEAPP(1, 这条线程)、WM_NCACTIVATE(1)、WM_ACTIVATE(WA_ACTIVE, 0)、
  焦点。已经是前台的答 TRUE、什么也不发；0 和不在的窗口答 FALSE、错误码 1400。
- SetTimer：窗口计时器答给的号，别的线程的窗口也设得上（WM_TIMER 到那条线程）；没有窗口的给新号，WM_TIMER 的窗口是 0、wParam 是号；
  带回调的 lParam 是回调，DispatchMessage 调回调、不进窗口过程。不取只攒一条，排在投递的后面，PM_QS_POSTMESSAGE 取得到、PM_QS_INPUT 取不到。
  KillTimer 撤不掉时答 FALSE、错误码不动；不在的窗口两样都是 1400。PM_NOREMOVE 看到的那一条变成一条投递的：撤掉计时器以后还取得到，
  后投的排在它后面。

## 决定

1. **Z 序**（`base_nt::window`）：顶层窗口按 Z 值排，新建的在最上面；激活时挪到最上面，本来就在上面的不挪、不发 WM_WINDOWPOSCHANGED；
   按线程、从上往下列顶层窗口（WM_ACTIVATEAPP 发给它们）；子窗口往上找顶层窗口。
2. **换前台、激活、焦点**（`calls.rs` 的 `set_foreground`、`activate_here`、`deactivate_here`、`focus`、`change_focus`）照上面的次序。
   ShowWindow、SetWindowPos 要激活的也走换前台。SetFocus 给不是活动窗口的先激活它的顶层窗口：这条线程有前台（或者谁都没有）时换前台，
   不然只换这条线程的活动窗口。DefWindowProc 收到 WM_IME_SETCONTEXT 不再自己发 WM_IME_NOTIFY，由换焦点那里在两边都发完以后发。
3. **别的线程在自己身上收**：窗口过程要在窗口自己的线程上调。换前台时对面线程要激活、失去激活的，放一件「系统给的事」进它的队列
   （`base_nt::queue::Event`，文档「About Messages and Message Queues」里的 system internal events），它下次 PeekMessage、GetMessage 时
   先做完再取消息；等着的 GetMessage 被叫醒，MsgWaitForMultipleObjectsEx 要 QS_SENDMESSAGE 时也醒。以后 Mac 那边点窗口、程序切到后台
   也走这条路。
4. **计时器**（`base_nt::queue`）：不在队列里排，到点只记一笔（QS_TIMER），别的（投递的、输入、WM_QUIT）都取不到了才在取的那一刻生成
   WM_TIMER，下一回从到点那刻接着数、错过的不补（真 Windows 2025 的 `timerorder.c` 的 anchor；2026-12-30 以前从取走那刻算）；PM_NOREMOVE 看到的变成一条投递的。时间由底座在取消息、问状态之前给（中断时间、TickCount、光标）。
   间隔夹到 10 毫秒到 0x7FFFFFFF（文档「SetTimer」）。线程计时器的号从 0x7FFF 往下给，不和程序常用的小号撞。窗口销毁时它的计时器跟着撤。
   GetMessage 没有可取的时最多等到下一个计时器到点。系统调用只答 32 位，窗口计时器拿指针当号的会被截断（低 32 位是 0 的答 1）。
5. **几样跟着补的**：MsgWaitForMultipleObjectsEx（句柄和队列一起等，没句柄的只等队列；`wait::changed` 的那一套，投递时也叫一下；
   等全部的 MWMO_WAITALL 还没做）、PostThreadMessage（没有消息队列的线程答 1444）、CallWindowProc 要的参数（带回调的 WM_TIMER 走它）、
   建窗口时给了 WS_VISIBLE 的建好就显示、激活（文档「CreateWindowExW」）。
6. **Mac 那边不硬抢**（顾问的意见）：显示、激活有 Mac 那一半的窗口时摆到这个程序的窗口最前；程序不在前台时用 macOS 14 起的协作式
   `activate`（以前的系统用 `activateIgnoringOtherApps:NO`），让不过来就让 Dock 图标跳一下（`requestUserAttention:` 的
   NSInformationalRequest，对应 Windows 后台程序要前台时任务栏按钮闪），不再用 `activateIgnoringOtherApps:YES`。

## 结果

- 先写的测试：队列的计时器（到点前没有、不取只一条、取走重新算、投递的先取、只要输入的和范围外的取不到、换间隔、线程计时器的号、
  撤掉、窗口销毁、PM_NOREMOVE 变成投递的）、MsgWaitForMultipleObjectsEx 什么时候醒、顶层窗口的 Z 序。
- 新题 29 道（焦点、前台 12 道，计时器 17 道）在底座上全对：窗口 285 / 315 → 314 / 344，旧题没有新错。改前底座答这三个调用「没做」，
  29 道一道也不对。整卷 2046 / 2107、按调用 62 / 72、三角形 12 / 12、小游戏 47 / 47、Mac 输入 42 / 42、管道 20 / 20、真程序 46 / 47、
  经运行时 ntdll 的测试 7 / 7 不变，棘轮过。
- 队列里先投递的、再输入的、再 WM_QUIT、最后计时器的次序和以前的 `priority_*` 两道一致；那两道还错着，缺的是 WM_PAINT（InvalidateRect、BeginPaint）。

## 还没做

- Mac 那边换了前台（用户切到别的程序、点了这个程序的另一个窗口）还没告诉 Windows 那一边：要用这次的「系统给的事」发 WM_ACTIVATEAPP(0)、
  WM_ACTIVATE 这些，GetForegroundWindow 答 0；那以后 SetForegroundWindow 才能照前台锁答 FALSE。点窗口激活（WM_MOUSEACTIVATE）同一条路。
- SetActiveWindow、最小化的窗口不给焦点、WM_SYSTIMER、计时器的容差（合并）、MWMO_WAITALL、别的线程同步发来的消息（SendMessage）。
- 只发消息的窗口（HWND_MESSAGE）现在也算顶层窗口，会收到 WM_ACTIVATEAPP。
- 显示窗口时 WM_ACTIVATEAPP 的 lParam：真 Windows 给原来的前台线程（控制台那条），底座没有，给 0（`Window/show_detail` 本来就没对）。
