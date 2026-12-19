# 真游戏一帧花在哪（第一次量，ADR 0297）

第一性 3：每一层都要用测量说明凭什么不能少，把闲着的性能留出来、放出来。这一页是记分牌「性能」一栏的量法和第一次量到的数。
数字、量法、没成的路都公开；原始的 trace 太大不进仓库，量法写清楚，谁都能在自己的 Mac 上重来。

## 机器和负载

- Apple M2 Max（8 个性能核、4 个能效核），macOS 27.2.1，Xcode 27.3 的 `xctrace`。
- 底座：`keainie-base`（x86_64，Rosetta 2 跑），运行时 `rt-0013`，DXMT k3（ADR 0295）。
- 真游戏乙：DOOM Retro 加 Freedoom 第二部（都是开源的，ADR 0294），走 D3D11 经 DXMT 到 Metal。
- 固定负载：`-warp 1 -nomonsters -skill 1` 进第一关，开局站着不动，每帧画面一样。配置是一份 `perf.cfg`：窗口模式 854×480、
  显示帧率、**跟显示器同步（`vid_vsync on`）、不另外限帧（`vid_capfps off`）**。窗口在副屏（ASUS PA279，60 Hz）上。
  ADR 0301 起窗口是 800×450。帧率有时 60、有时 120，原因还没查清（窗口整个在 60 Hz 的副屏上也会 120，ADR 0303）；
  限帧不行（开着垂直同步时不起作用，关了垂直同步游戏自己空转，每帧指令翻倍）。整轮检查两轮帧率不一样就不比（ADR 0300）。

## 量法

`tools/base-perf/frame-cost.sh`：由 `xctrace record --template 'Metal System Trace' --launch` 启动程序、录 16 秒，导出四张表
（`ca-client-present-request` 出帧、`ProcessCPUUsage`、`metal-gpu-intervals`、`time-profile`），`frame-cost.py` 只看出帧最多的进程、
只算第 8～15 秒（跳过启动和进关卡）：

- 出帧次数、帧/秒、帧间隔中位和 p99；
- 进程 CPU（100% 是一个核）和**每帧 CPU 毫秒** = CPU × 秒数 ÷ 帧数；
- 每帧 GPU 毫秒（这个进程的命令缓冲区在 GPU 上的时间，按顶点、片元、计算通道分）；
- 在跑的采样（约 1 毫秒一个）按线程分、落在能效核上的占多少。

`tools/base-perf/game-cost.sh` 量三遍取中位数（每遍前把 `*.keep` 还原），整轮检查给了 `KEAINIE_BASE_PERF` 就在最后量
（别的都跑完了，不互相挤），记分牌加「性能」一行，和上一轮比。

底座自己这一层用编译开关 `count` 记账（`cargo build --features count`，平常编的底座一条指令都不多）：设了
`KEAINIE_BASE_COUNT=<文件>`，每种系统调用记次数和在底座里的时间（扣掉嵌套在里面的调用），每秒追加一块；`tools/base-perf/base-share.py`
取一段相减。等着的调用（`NtWaitFor*`、`NtUserMsgWaitForMultipleObjectsEx`、睡）记的是墙上时间，不是 CPU。

## 为什么是「跟显示器同步」

试过的三种（都在底座上，各三遍）：

| 配置 | 帧/秒 | 每帧 CPU（ms） | 为什么不用 / 用 |
|---|---|---|---|
| 不同步、不限帧 | 120、220、234 | 2.25、1.91、2.10 | 出帧快慢跟着系统排程跳，第一遍还成对出帧（间隔中位 0.53 ms），帧率当不了分数 |
| 不同步、游戏自己限 60 帧 | 59.3、60、60 | 4.36、3.96、4.02 | 游戏的限帧循环每秒问 30 万次时间、3.5 万次 `Sleep(0)`（记账看到的），每帧 CPU 里一大半是空转 |
| **跟显示器同步、不限帧** | 60、60、60 | 3.71、3.89、2.81 | 在交帧时等，不空转，每帧 26 次系统调用；用这个 |

游戏的限帧传的几乎全是 `Sleep(0)`（偶尔一次 14 毫秒）。真 Windows 上没有别的线程要跑时 `Sleep(0)` 立刻回来，等于空转一个核；
底座让给 Mac（`yield_now`），反而省。这不是底座答错，只是这种限帧量不出真正的活。

## 第一次量到的（2026-12-18）

单独量三遍的中位数：**每帧 CPU 约 3.5 ms，每帧 GPU 0.063 ms，60 帧/秒，帧间隔 p99 约 19 ms**。
接进整轮检查以后在最后量的三遍是 4.69、4.31、4.73 ms，落在能效核上的采样 75%、78%、68%（单独量时 30% 上下）：同一份底座，差别跟着能效核走。

- **GPU 几乎闲着**（每帧 0.06 ms），这个负载卡在 CPU 那边。
- **底座的系统调用这一层只占每帧 CPU 的 2～3%**：跟显示器同步时每帧 26 次系统调用，扣掉阻塞等待，底座里每秒干活约 4.6 ms，
  折合每帧约 0.08 ms。最贵的是 `NtReleaseSemaphore`（每次 18 微秒，叫醒别的线程）。
- 在跑的采样按线程：Windows 主线程约 55%，Mac 主线程约 20%，DXMT 的渲染线程（`windows-11c`）约 17%。
  - Mac 主线程约三成采样在提交 Metal 命令缓冲区（Metal 自己排到主队列上的）。
  - Windows 主线程每帧都在新建 Metal 缓冲区（`newBufferWithLength`，DXMT 的做法），约占它的 2.5%。
  - 能认出名字的帧只有 2～7%：其余是 Rosetta 翻译过的代码，采样里是翻译以后的地址，对不回原来的 Windows 模块。
- **同一份底座三遍每帧 CPU 差 ±16%，跟着落在能效核上的多少走**：38% → 3.59 ms，27% → 3.11 ms，15% → 2.81 ms。
  底座的 Windows 线程现在是默认的服务质量，macOS 会把它们放到能效核上。

按线程看落在能效核上的（`frame-cost.py` 的最后一行，三遍）：Windows 主线程 21%～34%（它已经照 Mac 主线程给了 USER_INTERACTIVE，
ADR 0237 那一组），Mac 主线程 34%～43%，DXMT 的渲染线程 36%～44%。**服务质量已经是最高的线程照样有三成在能效核上**：
60 帧这种轻负载，macOS 本来就把它们放到能效核上省电。所以「每帧 CPU 毫秒」掺进了核的类型，不全是干了多少活；
「提服务质量上性能核」这条路也不一定有用（还没试）。

## 主分数换成每帧指令（ADR 0298）

`proc_pid_rusage`（公开的 `<libproc.h>`，结构 `rusage_info_v6`）给进程累计的指令数、周期数、能量。`tools/base-perf/rusage.py` 取两次相减，
`frame-cost.sh` 录 trace 的同时数同一段。乙三遍每帧 18.29、18.30、18.35 百万条指令（差 0.3%；不录 trace 时约 17.15，录制本身多 6.6%），
每帧能量 2.4～2.7 毫焦。CPU Counters 模板默认没有指令数，不用。
故意让 `NtUserPeekMessage` 每次空转 100 万圈：每帧指令 +51%、能量 +53%，每帧 CPU 只 +8%（落在它自己的抖动里）。

## 按模块分账（ADR 0299）

带 `count` 的底座设了 `KEAINIE_BASE_PROFILE=<文件>`，每毫秒用公开的 `thread_get_state` 取正在跑的线程的指令地址（Rosetta 下是 x86 的 rip，
先用小程序验过：1000 次全对），Windows 的映像按底座映射的视图对，别的用 `dladdr`；`tools/base-perf/module-share.py` 取一段相减。
乙三遍：游戏本身 34～37%、`sdl2.dll` 14～15%、在内核调用里 12～16%、`IOKit` 6～8%、`libobjc` 4～6%、Metal 的显卡驱动 4～6%、
DXMT 的 `d3d11.dll` 3%、底座 1.5%；Windows 的映像一共 52～54%。故意让 `NtUserPeekMessage` 空转，底座那一栏涨到 43%。
取样本身让整个进程的指令多 20%，量分数时不开。

## 按线程、按函数分（ADR 0300）

`module-share.py --by=thread|symbol|thread-module`。乙三遍：游戏的主线程 56～58%（游戏本身 37%、`sdl2.dll` 13%），DXMT 交帧、
提交 Metal 的线程 17～19%（Metal 驱动、`objc_msgSend`），没名字的线程（系统线程池、Metal 自己的）18～20%，其中
`iokit_user_client_trap` 7%：进内核找驱动办事，每帧约 0.3 毫秒，谁派的还不知道。Windows 那一半是游戏自己的活，
Keainie 能动的是 Mac 这一半、DXMT 和底座。

## 谁派的 IOKit（ADR 0301）

顺着帧指针往上看，那 3～8% 的 `iokit_user_client_trap` 都经由 `IOGPU < Metal < libdispatch`：Metal 自己在派发队列里把命令缓冲区
交给显卡驱动。`frame-cost.py` 现在也数每帧几个命令缓冲区、几个编码器、几次交给显卡：乙每帧 1、4（1 个拷贝、3 个渲染通道）、7。
取样都走 `game-cost.sh`，帧率和分账出自同一遍。

## 3 个渲染通道（ADR 0303，没成）

游戏自己 2 个（`nearest_linear`：最近邻放大到中间纹理，再线性缩放），DXMT 交帧 1 个。改成 `nearest` 少一个渲染通道、两次交给显卡，
每帧 IOKit 只少几十微秒、在抖动里，总 CPU 看不出差别：IOKit 那块不跟着交给显卡的次数走。不改 DXMT 的交帧。

## 下一步

1. 120 帧是谁定的：DXMT 读程序当前文件夹里的 `dxmt.conf`（底座不继承 Mac 的环境变量，`DXMT_` 到不了它），用它开日志、限帧，
   看 DXMT 拿到的刷新率和 `SyncInterval`。
2. 服务质量：DXMT 的渲染线程现在是默认的，改了以后看每帧指令（该不变）和能量、帧间隔 p99（可能变）。
3. 同一个负载在 Keainie 的 Wine（k7）上也量一份当参照。
