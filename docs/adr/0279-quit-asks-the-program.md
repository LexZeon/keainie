# 0279 Cmd-Q、Dock 的「退出」、注销照 Windows 结束会话的规矩：先问程序，答应了才结束

- 状态：已采纳
- [0324](0324-quit-closes-windows-first.md) 改了「决定」第 2 条里只退出这个程序的头一步和第 6 条的输入题：Cmd-Q、程序坞的「退出」先试关窗口，没窗口、藏到托盘或卡住才照这里问。拒绝后再按一次的强制、注销和关机照旧。
- 日期：2026-12-14
- 相关：[0272](0272-mac-events-into-the-input-pipeline.md)（Mac 窗口的事件）、[0273](0273-foreground-focus-timers.md)（系统给线程的事）、
  [0276](0276-window-style-close-button-first-click.md)（关闭按钮交给程序；那一篇「没做的」第一条就是这一轮）

## 背景

底座没有应用委托，也没有菜单：

- **Cmd-Q 什么也不做。** AppKit 的快捷键来自菜单，没有菜单就没人接。
- **Dock 的「退出」直接把进程关掉。** AppKit 默认马上退出，Windows 程序什么也收不到，没存的东西就丢了。
- **注销、关机时也一样。**

Windows 这边有现成的规矩（文档「WM_QUERYENDSESSION」「WM_ENDSESSION」「Shutting Down」）：

- 先给顶层窗口发 WM_QUERYENDSESSION，lParam 说为什么：ENDSESSION_CLOSEAPP（要关掉这个程序）、ENDSESSION_LOGOFF（注销）、0（关机）。
- 都答 TRUE 才结束。接着发 WM_ENDSESSION(TRUE)，程序处理完以后随时可以被结束（文档：用不着自己 DestroyWindow、PostQuitMessage）。
- 有一个答 FALSE 就不结束，发 WM_ENDSESSION(FALSE)。
- 文档写着 DefWindowProc 对 WM_QUERYENDSESSION 答 TRUE。

## 先出题

1. **`tools/nt-answers/w_endsession.h`，算分 1 道 `Window/endsession_default`。**
   - DefWindowProc 收到 WM_QUERYENDSESSION，lParam 给 0、LOGOFF、CLOSEAPP、CRITICAL|LOGOFF 四种，各答什么。
   - 再用 SendMessage 发 WM_QUERYENDSESSION、WM_ENDSESSION(TRUE) 给交给 DefWindowProc 的窗口，看各答什么、窗口还在不在、收到了哪些消息。
2. **`tools/nt-answers/endsession.c`，不算分，探路用。**
   - 用公开的重启管理器（文档「RmShutdown」）关一个子进程。子进程有两个顶层窗口，看得见的 p 和看不见的 q。
   - 记两扇窗口按次序收到什么、RmShutdown 答什么、子进程的退出码。
   - 三种情形：都答应；p 不答应；p 不答应、强制关。

**真 Windows 2022、2025 答的 `endsession_default` 一字不差**（`query=1,1,1,1 send=1 end=0 window=1 seen=11 16`）：

- DefWindowProc 对四种 lParam 都答 1，对 WM_ENDSESSION 答 0。
- 窗口收到 WM_ENDSESSION(TRUE) 以后还在：DefWindowProc 不销毁它，也不发别的消息。

**重启管理器那一组**（`tools/nt-answers/endsession/`，两版、各跑两遍一字不差）：

- 第一版 RmShutdown 卡住，整个任务到 15 分钟被杀，什么也没留下。第二版带看门狗（40 秒不回来就 `RmCancelCurrentTask`）、每种情形答完马上打。
  第一遍的答案里多了一步没想到的 WM_CLOSE，第三版加了「答应了、可是 WM_CLOSE 不关」两种。
- **问的次序照 Z 序，看不见的也问。** 后建的 q（看不见）在上面，先问 q 再问 p；lParam 是 1（ENDSESSION_CLOSEAPP）。
- **都答应**：q、p 收到 WM_ENDSESSION(TRUE)，接着 q、p 一个个收到 WM_CLOSE。交给 DefWindowProc 就销毁了，程序自己退，退出码是程序自己的（5）。
- **p 不答应**（q 先问，答应了）：q、p 都收到 WM_ENDSESSION(FALSE)，不答应的那个也收；RmShutdown 答 351（ERROR_FAIL_SHUTDOWN），程序接着跑。
- **p 不答应、强制关**：照都答应那样，WM_ENDSESSION(TRUE)、WM_CLOSE。
- **答应了、WM_CLOSE 不关**：重启管理器等 30 秒。不强制时答 351，程序还在；强制时把进程结束掉，**退出码 0**。

## 决定

1. **DefWindowProc：WM_QUERYENDSESSION 答 1，WM_ENDSESSION 答 0。** 照文档和上面的答案。
2. **结束会话这一串，在底座里做**（`Calls::end_session`）。它跑在一条自己的线程上：要等 Windows 的线程答，不能是它们中的一条；
   输入线程也接着送键盘、鼠标，因为程序可能弹一个「存不存」要用户点。
   - 有顶层窗口的线程，照它们最上面那个顶层窗口的 Z 序，一条一条问。
   - 问是线程队列里一件「系统给的事」（ADR 0273 的 `Event`，新加 `EndSession`）。线程下一次取消息时，在自己身上照 Z 序给它的顶层窗口
     发 WM_QUERYENDSESSION，看得见、看不见的都发。一个答 0 就不往下问。
   - 有一条线程不答应，后面的不问了。
   - 接着给问过的线程照同样的次序发 WM_ENDSESSION(结束不结束)，不答应的那个也发，等它们处理完。
   - 都答应了、只关这个程序（Cmd-Q、Dock）：照同样的次序发 WM_CLOSE，让程序自己退；30 秒还没退，底座结束进程，退出码 0。
     这和重启管理器强制关一个程序一样：用户按了 Cmd-Q 就是要它退。
   - 都答应了、注销、关机：不发 WM_CLOSE，底座马上结束进程，退出码 0。文档「WM_ENDSESSION」：程序处理完这条消息，会话随时可以结束。
3. **没响应的不等。** 文档「IsHungAppWindow」：不在等输入、5 秒没来取过消息的算没响应。
   - 从放事的那一刻算起：在 GetMessage 里等着的线程马上醒来答，不会被当成没响应。
   - 没响应的当它答应。这样程序卡住时，Cmd-Q 照样能退出。
   - 一直在取消息的（对话框在等用户点）一直等。这和 Windows 一样：程序有权说不。
   - 判定写在 `base_nt::session::Round` 里，有单元测试。线程最近一次取消息的时刻记在它的队列里（`Queue::looked`、`seen`）。
4. **Mac 那边：应用委托 `KeainieApplicationDelegate`。** 用公开的 `objc_allocateClassPair` 建，事件循环开始时设给 NSApp。
   - `applicationShouldTerminate:` 把要退出的事交给输入线程（`MacInput::Quit`）。
   - 为什么退出，照 Wine 的 Mac 驱动看的那个：当前 Apple 事件的 `kAEQuitReason`（`AERegistry.h`）。
     - 注销（'logo'、'rlgo'）→ ENDSESSION_LOGOFF；
     - 重启、关机 → 0；
     - 没有原因的（Cmd-Q、Dock 的「退出」）→ 只是关掉这个程序，ENDSESSION_CLOSEAPP，和重启管理器关一个程序时一样。
   - 只退出这个程序时答 NSTerminateCancel：AppKit 不自己退，底座问完程序、程序答应了自己结束进程。
   - 注销、重启、关机答 NSTerminateLater：Mac 在等回话。程序不答应就 `replyToApplicationShouldTerminate:NO`；答应了，进程结束就是回话。
5. **Cmd-Q 自己接。** 还没有菜单，`take_event` 看到只按着 Command 的 Q，就自己叫 `terminate:`，和 Dock 的「退出」走同一个委托。
   Command 的别的组合键照旧交给 AppKit。菜单要有给人看的字，等底座有了语言文件再加。
6. **Mac 输入题加两次 Cmd-Q。**
   - 程序第一次答 FALSE，收到 WM_ENDSESSION(FALSE)，接着跑。
   - 第二次答 TRUE，收到 WM_ENDSESSION(TRUE)、WM_CLOSE，交给 DefWindowProc 关掉，程序自己退，退出码 0。
   - 「程序不关、30 秒后底座结束它」那条路手动跑过一次（程序改成 WM_CLOSE 一律不关），每轮的题里不跑，免得多等 30 秒。
   - 脚本的 `key` 可以带修饰键位。
   - 关闭按钮那一步改成程序不关窗口（还是收到 SC_CLOSE、WM_CLOSE），窗口留着给 Cmd-Q。
   - `macinput.sh` 也比退出码。

## 后来：拒绝以后马上再按一次就强制（顾问的意见）

照上面做完，程序答 FALSE 以后 Cmd-Q 就什么也不发生了。有的游戏对 WM_QUERYENDSESSION 一律答 FALSE，用户只能去开「强制退出」。
Windows 关机时对应的是那屏「仍要关闭」。

- **只关这个程序的被拒绝以后 5 秒以内，再按 Cmd-Q 或者 Dock 的「退出」，就强制。**
- **强制的次序照重启管理器强制关的实测**（`EndSession/refuse_force`）：照样问，线程里一个窗口不答应也接着问下一个；不管答什么，
  都接着发 WM_ENDSESSION(TRUE)、WM_CLOSE；30 秒没退就结束进程，退出码 0。
  照样问，是给弹「存不存」的程序一个存的机会。
- 5 秒是我们定的，Windows 那屏没有对应的时间。注销、关机不算「再按一次」，不强制（Mac 自己会处理拦着注销的程序）。
- **没选弹 NSAlert**（顾问的另一个办法）：要给人看的字，底座还没有语言文件。
- 宿主测试加一步：刚拒绝过、p 还是不答应时强制，两扇窗口收到 WM_ENDSESSION(TRUE)、WM_CLOSE，都销毁了。
  Mac 输入题的程序改成一律答 FALSE：第二次 Cmd-Q 紧跟着按，被强制，收到 WM_ENDSESSION(TRUE)、WM_CLOSE，自己退，还是 53 / 53。

## 排除的

- **在委托里等程序答完再回 AppKit。** 委托在主线程上；程序可能要用户在它的窗口里点，主线程得接着取事件。
- **Cmd-Q 以后程序不关就一直等。** 和重启管理器不强制时一样，可是用户按了 Cmd-Q 程序还在，只能去活动监视器里强制退出；照强制时的 30 秒。
- **只退出这个程序时也答 NSTerminateLater。** 文档说这时 AppKit 在 NSModalPanelRunLoopMode 里转 run loop，等回话。我们的事件循环
  （ADR 0272）停在 `terminate:` 里头，键盘、鼠标送不到程序，程序弹的「存不存」点不了。注销、关机时 Mac 一定要回话，只能这样；
  平常的退出用不着。
- **加一个带「退出」的菜单。** 菜单项要有给人看的字，底座还没有语言文件；先只接快捷键。

## 结果

（整轮检查 r328 的数，填在提交说明里。）

## 没做的

- 菜单（等底座有语言文件）。
- 控制台程序收到的 CTRL_CLOSE_EVENT、CTRL_LOGOFF_EVENT（底座还没有控制台）。
- 别的线程发来的 SendMessage（结束会话的消息是线程自己发给自己的，用不着它）。
- 注销、关机时程序拖着不答的，Mac 那边自己会等一阵、再说这个程序拦着注销；底座在这期间照旧等程序（在取消息的不算没响应）。没有在真注销时试过。
