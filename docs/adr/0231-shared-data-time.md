# ADR 0231：共享数据页里的时间走起来

- 状态：已采用（底座轮，接 ADR 0230）
- 日期：2026-12-14
- 靠的是：文档「GetTickCount」（开机以来的毫秒数，精度受系统时钟限制，一般 10～16 毫秒）、「GetTickCount64」「QueryInterruptTime」
  「QueryUnbiasedInterruptTime」「Timers, Timer Resolution, and Development of Efficient Code」（默认 15.625 毫秒，`base_nt::info::TICK` 已经用它）；
  真 Windows 2022、2025（运行 49272134334、两版一样，64 位、32 位都一样）：GetTickCount 会走，最小一步在 10～16 毫秒，GetTickCount64 的低 32 位就是 GetTickCount，
  它和中断时间的毫秒数差不过两格，不算睡眠的中断时间不比算睡眠的大；
  Wine 11.0（CrossOver 26.3.0 源码包，LGPL，只当对接线索）：`dlls/kernelbase/sync.c` 185–219 行、`dlls/ntdll/time.c` 405、475–478 行（怎么读）、
  `include/ddk/wdm.h` 1247–1321 行（在哪几格）、`server/fd.c` 380–415 行（怎么写、写的次序）、`dlls/ntdll/unix/virtual.c` 4455 行（乘数）、
  `dlls/kernel32/sync.c` 798–847 行（timeGetTime 读 QueryPerformanceCounter，timeBeginPeriod 什么也不做）。顾问 2026-12-14 的两条提醒。

## 背景
定型轮 ⑥ 建出窗口以后，window.exe 卡在消息循环：程序转 200 毫秒看 GetTickCount，借来的 kernelbase 读共享数据页（0x7ffe0000）里的 TickCount，
底座只放了系统调用那一格，别处都是 0，时间不走，20 秒后程序自己的看门狗结束进程。

## 决定
1. **哪几格**（进 `wine.rs` 的对接表）：TickCountLowDeprecated 0x000、乘数 0x004、中断时间 0x008、系统时间 0x014、TickCount 0x320。
   借来的 kernelbase 不管乘数、把 TickCount 当毫秒数；乘数填 1 << 24（和 Wine 一样），照旧的算法乘了再右移 24 位也是毫秒。
   中断时间就是 NtQueryPerformanceCounter 用的那个 Mac 的钟（`CLOCK_MONOTONIC_RAW`，100 纳秒为单位），TickCount 是它的毫秒数，系统时间是 1601 年起的 100 纳秒数。
   时区偏差（TimeZoneBias）先不写：借来的 DLL 查时区走系统调用。
2. **怎么写才不撕开**：64 位的时间是 Low、High1、High2 三格。读的一方（借来的 kernelbase、ntdll，也有程序直接读）先读 High1、再读 Low、最后读 High2，
   两个 High 不一样就重读；所以写的一方反过来：先 High2、再 Low、最后 High1，每一格都是 Release（`clock::store`）。
   测试里一条线程反复写跨过低 32 位回绕的值、另一条照 kernelbase 的读法读：次序对时一个撕开的也读不到；临时改成先写 High1，3 次都读到撕开的
   （比如 0x8_ffff_ffff，一下子差 40 多亿格，就是游戏里的一帧卡死或瞬移）。
3. **同一块内存放两处**：0x7ffe0000 那处只读，程序看（Windows 上程序也不能改这一页）；另一处只有底座知道，写时间的线程往那里写（`mach_vm_remap`，不抄，公开接口）。
   程序看得见这一页以前先写好第一次。
4. **多久写一次**：默认 15.625 毫秒（系统时钟的一格），和真 Windows 的最小一步对得上。用 kqueue 的周期定时器（EVFILT_TIMER、NOTE_NSECONDS），
   带 NOTE_CRITICAL 让 macOS 不拿它和别的定时器合并。实测（量的是 Mac 上醒的间隔）：

   | 怎么等 | 空闲时每一步 | 12 个核都占满时 |
   |---|---|---|
   | `thread::sleep(15.625 毫秒)` | 平均 21.5 毫秒（15.96～23.52） | 平均 22.05 |
   | 同上，线程服务质量调到最高 | 平均 20.78 毫秒 | 平均 21.93 |
   | 按时刻表睡 | 平均 15.76，每步 8.8～22.8 | 平均 15.75 |
   | kqueue 周期定时器 | 15.57（11.2～17.4） | 15.54 |
   | kqueue 周期定时器 + NOTE_CRITICAL | **15.63（15.36～15.91）** | **15.62（14.36～16.55）** |

   kqueue 用不了时退回按时刻表睡：每一步不准，平均快慢还是对的。
5. **花多少**：闲着的 3 秒里整个进程花 6.4 毫秒 CPU（约一个核的 0.21%）；不开这条线程的对照是 0.07 毫秒。测试（`tests/clock_cost.rs`）要求不到 1%。

## 结果
- 新测试：`tests/shared_time.rs` 3 道（照 kernelbase 的读法从旁边读：TickCount 一格一格地走、最小一步 10～17 毫秒；三个钟对得上、和 Mac 的钟差不过 50 毫秒、乘数；
  系统调用那一格还在），先失败（「一秒内 TickCount 走了」），做完全过，12 个核都占满时连跑 5 次全过；`clock` 单测 2 道（不撕开、一次写全）；`tests/clock_cost.rs` 1 道。
- 整卷加 5 道（`SharedTime/`，经 GetTickCount、GetTickCount64、QueryInterruptTime、QueryUnbiasedInterruptTime 问，在 probe.c 里、只有整卷有），
  和 GlobalAtom 一样单算一项。底座改之前 TickCount 不走（`tick_moves 0`）；改之后 5 道全对。整卷 1614 / 1679 → 1619 / 1684，按调用 54 / 60 → 55 / 61，以前对的没有变错。
  第一次问真 Windows 时最后一道写错了（参数的求值次序 C 不管，先读了变量才调函数），改成先调完再打，又问了一次。
- window.exe 跑过消息循环，0.33 秒答完全卷（以前 20 秒后被程序自己的看门狗结束）；窗口题 197 / 217 → 198 / 225，以前对的没有变错。
  新对的 `after_destroy` 是碰巧：IsWindow 还没做、一律答 0。往下是显示、消息、画、销毁窗口（NtUserShowWindow、NtUserPeekMessage、NtUserBeginPaint、NtUserDestroyWindow……）。

## 没做的
- **NtSetTimerResolution、NtQueryTimerResolution**：程序要了 1 毫秒才改成 1 毫秒一次、没人要了退回去（顾问提醒，不要一直 1 毫秒空转）。
  查到借来的 kernel32 的 timeBeginPeriod 什么也不做、不会调到底座，只有直接调 NtSetTimerResolution 的程序才用得上；
  timeGetTime 读 QueryPerformanceCounter，本来就是毫秒级。要先问真 Windows：要了 1 毫秒以后 GetTickCount 的一步、中断时间的一步各变不变。`PERIOD` 已经留好。
- 闲着时停下：程序所有线程都在等时没人读这一页，可以不写，回到程序时补一次。要在每次系统调用进出都数一下，先量这样多花多少再定。
- 时区偏差、处理器特性、版本号这些不变的格子（Wine 启动时填的那些）：用到时照真 Windows 的答案补。

## 后来

- 2026-12-14（ADR 0235 那次提交里）：`a_reader_never_sees_half_a_time` 在 check.sh 里失败过一次，读到 0x8_ffff_fff0。毛病在题，不在读法：
  题里写到 0x8_0000_002f 又写回 0x7_ffff_fff0，读的一方在两次读 High 之间停得久，会读到 High1 = 8、写回去那次的 Low、再往后又写到 8 的 High2，
  两个 High 一样就当真了。两个 High 夹着 Low 的读法只在时间不往回走时可靠，真的时间只往上走。题改成每次加 0x0800_0001（低 32 位大约每 32 次回绕一次），
  查读到的都在写过的值上、不往回走；临时把读法改成不比 High2，题马上失败（读到 0xef70001ddf0）。
- 2026-12-14（ADR 0266 那一轮）：整卷检查时 `SharedTime/tick_step` 答错一次（最小的一步不在 10～16 毫秒），单独跑 5 遍都对。
  TickCount 以前是写的线程醒来那一刻的中断时间的毫秒数：机器忙时线程醒晚了，这一步多走，kqueue 的定时器下一下照原来的时刻表来，
  下一步就只走几毫秒。真 Windows 的 TickCount 只在时钟中断时走、一步一格（15 或 16 毫秒），文档「GetTickCount」说精度受系统时钟限制。
  现在 TickCount 按格取整（`clock::tick_count`：中断时间除以 15.625 毫秒取整再乘回去），醒晚了这一步多走一格、下一步还是一格；
  中断时间照旧是醒来那一刻的。消息里的时间也用同一个函数，和 GetTickCount 对得上。先写的测试改前失败：醒晚 10 毫秒的前后两步以前是 26 和 5，
  现在是 16 和 15。
