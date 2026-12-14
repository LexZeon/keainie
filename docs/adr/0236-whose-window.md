# ADR 0236：窗口是谁的（GetWindowThreadProcessId）

- 状态：已采用（底座轮，接 ADR 0233、ADR 0235）
- 日期：2026-12-14
- 靠的是：文档「GetWindowThreadProcessId」；真 Windows 2022、2025（这一轮问的，两版一样）：`Window/owner`、`Window/owner_after_destroy`；
  Wine 11.0（CrossOver 26.3.0 源码包，LGPL，只当对接线索）：`include/ntuser.h` 的 `NtUserCallHwndParam_GetWindowThread`
  （`NtUserCallHwndParam` 的子号，从 0 数是 17）和 `NtUserGetWindowThread`（参数是 `DWORD *process`）；
  DXMT v0.81（只当线索）：建交换链时先问窗口是哪个进程的，不是自己的就不建（日志「cross-process swapchain not supported yet」）。

## 背景

ADR 0235 以后，三角形题在底座上进了 main，DXMT 用 Metal 建好了设备，建交换链时停：`Triangle/device 80004005`。
DXMT 拿 GetWindowThreadProcessId 问窗口是哪个进程的；底座的 `NtUserCallHwndParam` 对没做的子号答 0、不写进程号，
DXMT 就当它是别的进程的窗口，不建。窗口题以前没有这一问。

## 决定

1. **窗口题先加两行，问真 Windows。** 建好窗口以后问一次：线程号是不是这条线程的、进程号是不是这个进程的、第二个参数给 NULL 时答的一样不一样
   （`Window/owner`）；销毁以后再问一次：答几、错误码、放进程号的那一格动没动（`Window/owner_after_destroy`，那一格事先放 0x5a5a5a5a）。
   真 Windows 两版一样：活着的窗口三样都对（`thread=1 process=1 without=1`）；销毁了的答 0、错误码 1400（ERROR_INVALID_WINDOW_HANDLE）、
   那一格不动（`0 error=1400 process=untouched`）。本机 Wine k7 一样。
2. **底座照答。** `NtUserCallHwndParam` 的 17 号：窗口表里有的答建窗口的线程号；第二个参数不是 0 就写进程号（4 字节）；
   窗口不在答 0、错误码 1400、什么也不写。底座的窗口表只有这个进程的窗口，进程号就是自己的（`base_nt::process::this_id`，ADR 0196）。
   写不进去也照样答线程号：文档没说这时要失败。

## 测试和数字

- 新测试 `windows.rs` 的 `a_window_knows_its_thread_and_process`：没接上时失败（答 `(0, 0x5a5a5a5a)`，要的是线程号和进程号），接上后过。
  这一轮先写测试、后写实现。
- 窗口题 205 / 234（以前 204 / 232，都算上 `END ok`）：`owner` 对了；`owner_after_destroy` 还不对，底座答 260、错误码 0，
  因为 DestroyWindow 还没做（销毁那一段底座一条消息都没发），窗口还在表里。做销毁那一轮它会跟着对。
- 底座测试 42 组两种架构都全过，clippy 两种架构都过；整卷 1619 / 1684、按调用 55 / 61 不变，以前对的没有变错；管道 50 / 50。
  改动只是多比一个子号，不在常走的路上。

## 三角形走到哪了

过了交换链的进程检查。DXMT 接着要从窗口拿 Mac 的视图（winemetal 的 `CreateMetalViewFromHWND`，unix 那一侧经 `dlsym` 找 `macdrv_functions`），
底座还没有真窗口，DXMT 打出「Failed to create metal view」后 abort（退出码 3）。路上还看到底座没做的几个调用：NtQueryDefaultLocale、
NtGetNextThread、NtDeleteValueKey、NtGdiOpenDCW、NtUserFindExistingCursorIcon、NtGdiCreateCompatibleDC、NtGdiDdDDIOpenAdapterFromLuid
（DXMT 说打不开 D3DKMT 适配器，不影响建设备）、NtSetInformationThread、NtWaitForAlertByThreadId、NtUserCallTwoParam、NtAlertThreadByThreadId。

## 后果

- 下一步是 ADR 0234 排好的：线程照 Wine 摆（AppKit 第一次要窗口时才起）→ 真 NSWindow 和 `macdrv_functions` → PeekMessage、销毁 → 三角形画出来。
- 别的进程的窗口：底座现在一个进程一张窗口表，问别的进程的窗口答「不在」。跨进程的窗口等有程序要的时候再做，先问真 Windows。
