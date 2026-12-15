# 0292 可等待计时器：建、设、取消、查，等的线程到点自己醒

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0179](0179-wait-for-single-object.md)（等一个东西触发）、[0194](0194-second-thread.md)（真的会等）、
  [0268](0268-precise-timed-waits.md)（每条线程一个 kqueue 等）、[0269](0269-timer-resolution.md)（时钟精度）、
  [0288](0288-named-objects-across-processes.md)（有名字的对象跨进程）、[0291](0291-first-real-game-displays-and-masked-dibs.md)（上一轮，真游戏甲）

## 背景

这一组第二轮：让甲（SDL3 的小游戏合集）的窗口模式动起来。带 `--features trace` 编的底座不开窗口跑 `-ns -g SURVIVOR` 30 秒：
游戏照常出帧（1762 次 `BitBlt`，约每秒 60 帧），但**每一帧都先 `NtCreateTimer`、失败（C0000002，底座没做）**，再拿超时去等。
这是 SDL3 的精确等待：`CreateWaitableTimerExW` 带 `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`，设好到点时间就等它；建不了就退回普通的睡。
很多游戏、引擎控帧率靠这个（每帧剩下的时间等一个计时器），底座以前完全没有计时器对象。这一轮做一整块：可等待计时器。

## 先出题

`tools/nt-answers/q_timer.h`（整卷，前缀 `NtCreateTimer/`、`NtSetTimer/`、`NtCancelTimer/`、`NtQueryTimer/`、`NtOpenTimer/`；
`probe.exe only Timer` 单问）推了两版：第一版 61 道，第二版把「剩下的时间」细分（第一版只分得出零、10 秒以内的正负、别的，
没在走的计时器全落在「别的」里），再加 5 道（到点过了的、到点过了再取消的、自动的被拿走以后的、周期的正在跑的、绝对时间在过去的），一共 66 道。
两版各跑两次，Server 2022、2025 和 64 位、32 位四份一字不差。和时间有关的只打关系和宽的范围（等了多久在不在 10～1500 毫秒里、
300 毫秒里周期的触发了 6～20 次、剩下的时间落在哪一类），不打具体的毫秒数。

看出来的规矩：

1. `NtCreateTimer` 的类型只认 0（手动）、1（自动），别的（2、-1）答 C00000F2（第 4 个参数不对），句柄不动；放句柄的地方是空的 C0000005；
   不要权限也建得成（等它答失败，没有 SYNCHRONIZE）。新建的没触发。
2. `NtSetTimer`：到点时间的指针是空的 C0000005；周期是负数 C00000F4（第 6 个参数不对），Win32 的 `SetWaitableTimer` 答 87；
   句柄不对 C0000008、是事件 C0000024、只有 SYNCHRONIZE C0000022。负数从现在起，正数是 1601 年起的时刻，0 和过去的马上触发。
   **设会复原**：以前触发着的，设完不触发，以前的状态答 1。
3. 手动的到点以后一直触发着；自动的等到一次就复原，一次性的不再到点。周期的每到一次能等到一次，取消以后不再到点。
4. `NtCancelTimer`：答现在的状态，不改它（到点过的取消了照样触发着）；放状态的地方可以是空的；权限、类型的错和 `NtSetTimer` 一样。
5. `NtQueryTimer`：只有第 0 类，别的 C0000003；长度不是正好 16 是 C0000004（15、32 都不行），这时实际多大不写；要 TIMER_QUERY_STATE。
   **只写 9 个字节**：剩下的时间（8）、状态（1），后面 7 个填充的字节不动。**剩下的时间**：在走的是到点还有多久（正数）；
   没在走的（没设、取消了、到点过了、自动的被拿走以后、绝对时间在过去的）是 0 减现在的中断时间，就是负的开机时长。
6. 同时等事件和计时器，计时器先到点答 1；全都要的等不到超时。
7. 有名字的：和事件同一个名字空间，重名 C0000035、给 OBJ_OPENIF 答 40000000 打开原来的；名字是事件的 C0000024；开没有的 C0000034；
   打开的和原来的是同一个（设了一边，另一边等得到）。Win32 的建两次答 183，最后一个句柄关了名字就没了（开答 2）。
8. 完成例程：给了例程、线程可提醒地等（`SleepEx(…, TRUE)`）答 192（WAIT_IO_COMPLETION），例程调一次、参数照给的；
   不可提醒地等计时器照样等到、例程不调，之后可提醒地等 0 时才调；到点以后取消，还没送的例程不送。
9. `CreateWaitableTimerExW` 的标志只认 1（手动）、2（高精度），别的答 87。

## 底座

- `base_nt::timer`（纯算法）：`Timer` 记着触发没有、下一次到点（Mac 的 `Instant`）、周期。**状态用到时才算**（`catch_up`）：
  没有一条线程专门数时间，谁来看（等、查、设、取消）谁就先把到点了的算成触发；有周期的错过几次只算一次，下一次推到现在以后。
  `gate` 和事件一样，单个拿、同时全都要的一起拿（`take_together` 加了 `Taken::Timer`）、设，都锁它。
- 等：`base_nt::wait` 的 `due`（等的是还没触发的计时器时，它下一次到点）、`Many::due`（几个里最早的）、`earlier`。
  宿主的 `NtWaitForSingleObject`、`NtWaitForMultipleObjects`、`NtUserMsgWaitForMultipleObjectsEx` 睡的时候把醒来的时刻
  取成「超时」和「最早到点」里早的那个：**到点时等的线程自己醒**，一次唤醒，不经别的线程转手。睡还是 ADR 0268 的每线程 kqueue
  （一次性定时器带 `NOTE_CRITICAL`），程序要了 1 毫秒精度时照 ADR 0269 开时间约束调度。设的时候 `wait::changed()` 叫醒等着的重新算。
  只剩一条线程、一直等一个设好了的计时器，不再当成「没有谁能触发」。
- 宿主新文件 `calls/timer.rs`：`NtCreateTimer`、`NtOpenTimer`、`NtSetTimer`、`NtCancelTimer`、`NtQueryTimer`，照上面的规矩；
  剩下的时间的「中断时间」就是 `NtQueryPerformanceCounter` 和共享页用的那个钟（`calls::counter`）。有名字的和事件在同一个名字空间
  （`Kind::Timer`），只在这个进程里（共用表还没有计时器这一种）。

## 量

和上一轮的底座成对比（`pair.py`），另编一份排布对照（上一轮的代码只在名字表里多塞一项空名字）一起量：

| 版本 | 等已触发的事件 | 触发事件 | 编号不存在 |
|---|---|---|---|
| 排布对照（24 轮） | 0.997 | 0.964 | 0.993（16 轮） |
| 第一版（16、24 轮） | 1.033、1.022，新的快 1/16、3/24 | 0.984、0.947 | 1.005 |
| 计时器分支挪出 `ready`（16 轮） | 1.011 | 0.934 | 1.000 |
| 再把 `wait::due` 标不内联（24 轮） | **1.002**，新的快 11/24 | 1.017 | — |

第一版等已触发的事件稳定慢 1.5 纳秒（2～3%），超出排布对照。两处：`ready` 里计时器分支读钟、加锁的代码内联进来；
宿主的等待在睡以前问 `wait::due`（泛型，带查句柄表），内联两处把那个函数撑大。两处都改成不内联的小函数（只在要睡、等计时器时调），
回到噪声里。第一版另量了读性能计数器 0.987、1080p 的 `BitBlt` 0.996。

## 结果

- 计时器这一组 66 道底座对 63 道（剩规矩 8 的 2 道、规矩 9 的 1 道）。整卷 2078 / 2137 → 2141 / 2203（新对 63 道，没有新错），
  按调用 63 / 73 → 66 / 78（`NtOpenTimer`、`NtCancelTimer`、`NtQueryTimer` 全对；`NtCreateTimer`、`NtSetTimer` 各差上面那几道）。
  窗口 753 / 874、三角形 12 / 12、小游戏 47 / 47、Mac 输入 81 / 81、管道 20 / 20、真程序 46 / 47、经运行时 ntdll 的测试 7 / 7 不变，棘轮过。
- 甲 `-ns -g SURVIVOR` 不开窗口 20 秒：`NtCreateTimer` 一次（以前每帧一次、每次失败），`NtSetTimer` 1165 次，`NtWaitForSingleObject`
  等计时器都答 0；1165 帧，每秒 58 帧，和以前退回带超时的等时一样：帧率没变，变的是走的路和真 Windows 上一样了（每帧精确等一个计时器）。
- 先写测试：`base_nt::timer` 5 个（手动的一直触发着、自动的拿一次复原、取消不改状态、周期的错过几次只算一次、通用权限），
  宿主 `tests/timers.rs` 6 个（类型、到点自己醒、取消、参数、查的 9 个字节和负的开机时长、周期和同时等几个）。
  故意让「一直等设好了的计时器」不按到点醒，`waits_wake_when_due` 抓到了。

## 没做的

- **完成例程（APC）**：规矩 8。底座还没有用户 APC，`NtSetTimer` 照样设、不调例程（`KEAINIE_BASE_VERBOSE` 时说一句）。
  题里 2 道（`NtSetTimer/apc_alertable`、`/apc_not_alertable`）没对。用户 APC 是单独一块（`NtQueueApcThread`、可提醒的等待、`NtTestAlert`），
  等真程序用到再做。
- 规矩 9 在 Wine 的 kernelbase 里（它不查标志），不在底座：1 道（`NtCreateTimer/win32_bad_flags`）没对，下次编运行时在 `base/wine-patches` 加一个。
- 有名字的计时器跨进程（ADR 0288 的共用表加一种）。
- 甲这一轮还看到的：`NtWaitForAlertByThreadId`、`NtAlertThreadByThreadId`（Wine 的 ntdll 在锁争用时用，20 秒里 3 次，没做时它会空转）、
  `NtUserGetKeyboardLayout`、`NtUserMapVirtualKeyEx`（每帧问）、`NtUserEnumDisplayDevices`、`NtUserGetDisplayConfigBufferSizes`、
  `NtUserQueryDisplayConfig`、`NtGdiCreatePatternBrushInternal`、`NtSetDefaultLocale`、`NtQueryDefaultLocale`、`NtGetNextThread`、
  `NtSetInformationThread` 的一种、`NtUserGetRawInputDeviceInfo`、`NtSetThreadExecutionState`、`NtUserGetClipboardSequenceNumber`。
