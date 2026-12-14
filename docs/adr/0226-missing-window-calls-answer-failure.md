# ADR 0226：还没做的窗口调用答失败的值

- 状态：已采用（定型轮，ADR 0225「决定」1）
- 日期：2026-12-14
- 靠的是：文档「RegisterClassExW」（失败答 0）、「CreateWindowExW」（失败答 NULL）、「GetDC」「ReleaseDC」（失败答 NULL / 0）、「ShowWindow」「PeekMessageW」
  这些对应的函数失败都是 0；Wine 11.0（CrossOver 26.3.0 源码包）的 `include/ntuser.h`、`include/ntgdi.h`（LGPL，只当对接线索：哪些原型答 NTSTATUS）。

## 背景
ADR 0225 探路时看到：底座没做的系统调用一律答 C0000002（STATUS_NOT_IMPLEMENTED）。ntdll 的调用答的是状态码，这样答没错；
窗口调用（win32u 的 NtUser*、NtGdi*）大多答的是原子、句柄、BOOL、个数，RegisterClassExW 把 C0000002 的低 16 位当成了类的原子，
CreateWindowExW 把它当成了窗口句柄，`Window/register`、`Window/created` 碰巧对上，接着拿假句柄去用，在 0x0 出错、Rosetta 报错退出。

## 决定
- 借来的 win32u.dll 核过（ADR 0218）时，**NtUser、NtGdi 开头、原型不答 NTSTATUS 的调用，还没做（整个调用或者其中一种用法）就答 0**，
  失败的值；终端里照旧每种说一次名字。
- 原型答 NTSTATUS 的 56 个（D3DKMT 那一组 NtGdiDdDDI*、NtUserBuildHwndList 这类列表、NtUserEnumDisplayDevices 等）照旧答 C0000002。
  名单 `STATUS_CALLS` 照 Wine 的头文件排好，放进 `base_host::wine` 的对接表、受版本核对管。
- 不归这里管的照旧：ntdll 的调用、win32u 里不是 NtUser、NtGdi 开头的（合成那一组，不知道答什么）、表里没有的编号、win32u.dll 没核过的时候。
- 已经做了的调用里没做的用法也一样：NtUserCallOneParam 认不得的子号、GDI 对象表还没放时的 GetSysColorBrush 都答 0。

## 后果
- 新测试 `tests/missing_window_calls.rs` 5 道（先编译不过），改了 `metrics.rs`、`gdi.rs` 里两处原来期望 C0000002 的（改代码前失败）；
  `wine.rs` 单测查名单排好、都是窗口调用。底座测试 36 组全过、clippy 过。
- 底座上跑 window.exe：不再崩，在注册类失败（register 0）、建窗口失败（created 0，error 1411 ERROR_CLASS_DOES_NOT_EXIST）处正常退出（退出码 0）。
  窗口题对上 158 → 156，少的就是那 2 道假的；以前对的没有一道变错，库存对象那些行不变。整卷 1614 / 1679 不变（ratchet 过），cmd 管道写文件 50 / 50。
- 记着：系统调用的处理现在答 32 位（`by_number` 答 u32，放进 eax、高 32 位是 0）。以后做答指针、64 位值的窗口调用（NtUserGetThreadState 这类）时要放宽到 64 位。
