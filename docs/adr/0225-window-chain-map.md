# ADR 0225：探路建窗口那一串

- 状态：已采用（探路轮，接 ADR 0222「决定」2）
- 日期：2026-12-14
- 靠的是：真 Windows 2022、2025 答的 `Window/screen_dc` 到 `Window/after_destroy`（`tools/nt-answers/window/`，两版只差 pump 里一个 0024）；
  文档「RegisterClassExW」「CreateWindowExW」「ReleaseDC」「GetDC」（失败答 0 / NULL）；底座上跑 window.exe 的终端输出；
  Codex T-254（GDI 对接表）；Wine 11.0（CrossOver 26.3.0 源码包）的 `dlls/ntdll/signal_x86_64.c`、`dlls/ntdll/unix/signal_x86_64.c`、
  `include/ntuser.h`、`include/ntgdi.h`（LGPL，只当对接线索）。

## 背景
ADR 0224 以后，底座上的 window.exe 不在 GetStockObject 崩了，往下跑到屏幕的 DC 和建窗口。按次序缺这些系统调用（`KEAINIE_BASE_VERBOSE=1`）：

| 步 | 缺的调用 | 程序在做什么 |
|---|---|---|
| 库存字体 | NtUserGetProcessDpiAwarenessContext | gdi32 的 GetStockObject 取字体前问进程的 DPI 感知（答法是 Wine 的 NTUSER_DPI_* 编码） |
| 屏幕的 DC | NtUserGetDC、NtGdiGetDCObject、NtUserReleaseDC、NtGdiOpenDCW | GetDC(NULL)、看它的画刷、还回去 |
| 注册类 | NtUserFindExistingCursorIcon、NtUserRegisterClassExWOW、NtUserGetClassInfoEx | LoadCursor、RegisterClassExW |
| 建窗口 | NtUserCreateWindowEx、NtUserCallHwndParam、NtUserGetThreadState、NtUserGetForegroundWindow、NtUserCallHwnd | CreateWindowExW、查大小、前台、焦点 |
| 显示、消息 | NtUserShowWindow、NtUserRedrawWindow、NtUserPeekMessage、NtUserTranslateMessage、NtUserMessageCall | ShowWindow、UpdateWindow、收消息 |

## 发现
1. **假成功**：没做的窗口调用答 C0000002（STATUS_NOT_IMPLEMENTED）。这些调用答的不是状态码：RegisterClassExW 拿它的低 16 位当类的原子（2），
   CreateWindowExW 拿它当窗口句柄。所以底座上 `Window/register 1`、`Window/created 1 error=0` 是碰巧对上的，接着拿假句柄去用，在 0x0 出错、
   Rosetta 报错退出（134）。窗口题对上 158 道里有这 2 道是假的，实际 156。`Window/screen_dc` 的 released 也是 C0000002 当成的数。
2. **窗口过程要「反过来调用程序」**：真 Windows 在 CreateWindowExW 里就给窗口过程送了 4 个消息（0024、0081、0083、0001，`Window/create`），
   ShowWindow 里 17 个（`Window/show`）。借来的 user32 里，这些是 win32u 的 unix 侧在系统调用当中回到程序里执行的（用户态回调）：
   在程序的栈上摆一块、跳到 ntdll 的 KiUserCallbackDispatcher，它按编号调 PEB 的 KernelCallbackTable 里 user32 放的函数，做完用 NtCallbackReturn
   带结果回到那个系统调用里。**底座现在没有这个**，窗口这一串都靠它。摆法是 Wine 的 ntdll 定的（参数地址在 +0x20、长度 +0x28、编号 +0x2c、
   回去的地址和栈从 +0x30 起、参数从 +0x58 起），算对接，进 `base_host::wine`、受版本核对管。
   底座进出 Windows 代码时换栈本来就能嵌套（`keainie_base_switch` 记下另一边的栈指针，嵌套着进出时往下接着用），回调就是在系统调用里
   再进一次 Windows 这一侧、从程序那时的栈下面接着用；NtCallbackReturn 要跳回发起回调的地方，中间几层丢掉（和线程结束时的
   `keainie_base_leave_thread` 一样），那几层里的「换回去」要手工补上。回调的时候不能拿着任何锁。
3. **DPI**：底座答的是 96 dpi，库存字体在第 32 + n 项是对的。T-254 指出不是 96 dpi 时 gdi32 改读第 41、53、54、55 项，底座没放；
   以后屏幕 DPI 跟着 Mac 变时要一起放。
4. **题的毛病**（T-254）：`stock_delete` 把 DeleteObject 和 GetLastError 写在同一个 printf 的参数里，err 读的不一定是删以后的；
   FillRect 答 1 不能说明真画了。下次问窗口题时分开写、加读像素的题。

## 决定（先后）
1. **定型轮 ③：没做的窗口调用答失败的值**。Wine 原型答 NTSTATUS 的那些（`include/ntuser.h`、`ntgdi.h` 里 56 个：NtGdiDdDDI* 和
   NtUserBuildHwndList 这类）照旧答 C0000002；其余答 0（公开文档里这些函数失败都答 0 / NULL / FALSE）。名单进 `base_host::wine`、受版本核对管；
   终端里照旧每种说一次名字。预计 window.exe 在 created 0 处正常退出、不再崩，窗口题去掉 2 道假的（158 → 156），整卷不变。
2. **用户态回调**：KiUserCallbackDispatcher 的摆法进对接表；底座加「在系统调用里回到程序执行、等 NtCallbackReturn 带结果回来」，
   先用单测跑一小段 Windows 代码验证（嵌套两层、回调里再发系统调用、回调里出异常）。NtUserGetProcessDpiAwarenessContext 顺手做。
3. **窗口类**：先问真 Windows（类的原子从几号起、重复注册答什么、GetClassInfoEx、UnregisterClass），再做 NtUserRegisterClassExWOW、
   NtUserGetClassInfoEx、光标（NtUserFindExistingCursorIcon）。
4. **看不见的窗口**：NtUserCreateWindowEx 照真 Windows 送那 4 个消息、算出 320×240 的窗口里 304×201 的客户区（边框、标题栏照系统指标），
   查大小、可见、前台、焦点；DestroyWindow 的消息。
5. **显示和消息**：ShowWindow 那 17 个消息、消息队列、PeekMessage、MessageCall。
6. 再往后是屏幕的 DC 和画（ADR 0222 的次序不变）；真的 Mac 窗口另写 ADR。回调那一步要是 3 次不通，先做屏幕的 DC（它不用回调），记进困难地图。

## 后果
- 这一轮没改底座代码，整卷 1614 / 1679 不变。

## 后来
- 2026-12-14 「决定」1 做了，见 [ADR 0226](0226-missing-window-calls-answer-failure.md)：没做的窗口调用答 0，window.exe 在注册类失败处正常退出，窗口题 158 → 156（去掉 2 道假的）。
- 2026-12-14 窗口类的题问过了（[ADR 0227](0227-window-classes-map.md)），窗口类排到用户态回调前面：类不用回调，答案在手上。
