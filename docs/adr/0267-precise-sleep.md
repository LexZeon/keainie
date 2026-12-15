# 0267 Sleep 用不合并的定时器：机器忙时也准，不多花 CPU

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0231](0231-shared-data-time.md)（共享数据页的时钟用的就是这种定时器）、[0181](0181-delay-execution.md)（NtDelayExecution 睡多久）、
  [0266](0266-stand-in-strings.md)（上一轮，整轮时小游戏 `sleep_1ms` 错过一次）

## 背景

游戏控帧常用 `timeBeginPeriod(1)` 加 `Sleep(1)`。ADR 0266 那一轮整轮检查时（整卷、窗口、小游戏、两种架构的测试一起跑），小游戏的
`sleep_1ms`（20 次 `Sleep(1)` 平均在 3 毫秒以内）错过一次，单独跑 5 遍都对。底座的 `NtDelayExecution` 用 `std::thread::sleep`，
也就是 `nanosleep`：macOS 会把它和别的定时器合并，空闲时每次也多睡半毫秒。

## 先量

经 Rosetta 跑的 x86_64 小程序，三种睡法各 400 次 1 毫秒，空闲、12 个核都占满（12 个 `yes`）各量，连这条线程用的 CPU 一起记：

| 睡法 | 空闲：平均 / 最慢 1% | 占满：平均 / 最慢 1% | 每次的 CPU |
|---|---|---|---|
| `nanosleep` | 1.47 / 1.61 毫秒 | 1.63～1.67 / 2.43～2.48 | 6～7 微秒 |
| kqueue 一次性定时器带 NOTE_CRITICAL | 1.03 / 1.19 | 1.13～1.22 / 1.80～2.07 | 7～8 微秒 |
| 再在等的那一下设 Mach 的 THREAD_TIME_CONSTRAINT_POLICY | 1.04 / 1.17 | 1.05～1.06 / 1.41～1.75 | 12～20 微秒 |

顾问提醒：不要自旋换准（占满时最伤，后台挂着也费电）；时间约束调度只在程序要过 1 毫秒精度时开，和真 Windows 一样——
没要的程序 `Sleep(1)` 本来就可能睡到 15.6 毫秒。

## 决定

1. `NtDelayExecution` 改用 `clock::sleep`：kqueue 的一次性定时器带 NOTE_CRITICAL（`man kqueue`：EVFILT_TIMER、NOTE_NSECONDS，
   NOTE_CRITICAL 不参与合并），和 ADR 0231 写共享数据页时钟的定时器一样。每条线程第一次睡时开一个 kqueue，线程结束时关；
   被信号打断就接着睡剩下的；开不了 kqueue 照旧 `thread::sleep`。不自旋，CPU 和以前一样。
2. 时间约束调度这一轮不开：借来的 kernel32 的 `timeBeginPeriod` 是个空壳（Wine 的 `dlls/kernel32/sync.c`，只看参数、答 0），
   不进 ntdll，底座看不到程序要没要 1 毫秒精度。等底座做 `NtSetTimerResolution`、`NtQueryTimerResolution`（先出题问真 Windows）
   以后，程序要了 1 毫秒的才在等的那一下开。
3. 睡多久照旧：底座照程序给的时间睡，不按 15.625 毫秒的格往上取。

## 结果

同一个 Windows 小程序（`timeBeginPeriod(1)` 以后 200 次 `Sleep(1)`，经运行时 ntdll 的启动流程跑），改前的底座用
`tools/base-round/keep-base.sh` 留一份：

| | 改前：平均 / 最慢 1% | 改后：平均 / 最慢 1% | 整个进程的 CPU |
|---|---|---|---|
| 空闲 | 1.46 / 1.54 毫秒 | 1.03 / 1.06 毫秒 | 0.16～0.18 秒，一样 |
| 12 个核占满（3 遍） | 1.57～1.62 / 2.16～2.29 | 1.10～1.11 / 1.67～1.90 | 0.16～0.17 秒，一样 |

空闲的第一遍改前改后都有几十到几百毫秒的长尾（同时出现，是机器上别的事），第二遍两边都干净，表里是第二遍。
先写的测试 `a_sleep_never_wakes_early`：0、0.1、1、5 毫秒各睡 5 次，不早醒、不睡过 1 秒。整卷、各记分牌见 STATUS.md 这一轮那一行。

## 还没做

- 等待（`NtWaitForSingleObject` 这些）带超时的那一下还是条件变量的超时，游戏也拿它控帧，下一步一样换。
- `NtSetTimerResolution`、`NtQueryTimerResolution`：先出题，再照程序要的精度决定开不开时间约束调度。

## 后来

- 2026-12-14：`sleep` 不再自己另开 kqueue，和等待共用这条线程的那一个（ADR 0268「后来」：文件描述符有上限，底座启动时也把软上限抬高了）。
