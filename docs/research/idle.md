# B172　没人要等时，谁还在叫醒底座

真 Windows 的 [SharedTime、TimerResolution](../../tools/nt-answers/windows/windows-2025.tsv) 要求共享时间页自己走，最粗一格 15.625 毫秒。Windows 代码可以直接读页，只有最后一个可能读页的线程也睡着，才可以停写。[ADR 0333](../adr/0333-wake-one.md) 的叫醒顺序和 [ADR 0336](../adr/0336-ending-threads.md) 的退出路径都要保住。这个克隆的 docs/research 下没有题里说的 wake 文件，另读了随题的 cx-things/wake-one-report.md。

## 10 秒里花了多少

从改前的 `bc80a308` 和这次改完的 release 各跑一遍，均配随题的同一份 x86_64 运行时。不开窗口、不播放，新的管理目录在工作树里。每格是 **用户加系统 CPU 毫秒 / 中断唤醒次数**。苹果公开的 `proc_pid_rusage` 另一个数 `ri_pkg_idle_wkups` 在所有有效样本里都为 **0**。两种计数不能相加。中断唤醒也不等于应用回调次数。0.000 只表示这段的读数差。

| 题 | 改前 | 改后 | 原生 Mac |
|---|---:|---:|---:|
| 空窗口 | 7.280 / 640 | 0.000 / 0 | 0.000 / 0 |
| 20 扇窗口 | 5.904 / 641 | 0.000 / 0 | 0.000 / 0 |
| 10 条线程各等事件 | 6.487 / 640 | 0.000 / 0 | 0.000 / 0 |
| MsgWait 10 ms | 34.530 / 1608 | 24.061 / 996 | 7.563 / 998 |
| MsgWait 1 s | 6.668 / 649 | 0.526 / 10 | 0.076 / 10 |
| Sleep(1) | 115.938 / 9545 | 73.771 / 10383 | 49.904 / 8913 |
| 申请 1 ms 后 Sleep(1) | 107.829 / 9529 | 89.063 / 10045 | 46.219 / 9795 |
| WM_TIMER 15 ms | 32.392 / 1304 | 17.757 / 663 | 4.156 / 663 |
| WM_TIMER 1 s | 7.309 / 649 | 0.449 / 10 | 0.097 / 10 |
| 父等子 | 14.211 / 1281 | 0.000 / 0 | 0.000 / 0 |
| 等 UDP 套接字 | 缺测 | 缺测 | 缺测 |
| 等管道 | 5.853 / 638 | 0.000 / 0 | 0.000 / 0 |
| 开流不提交样本 | 缺测 | 缺测 | 1.362 / 10 |
| 托盘 | 6.154 / 640 | 0.000 / 0 | 0.000 / 0 |
| 父子各睡 | 11.914 / 1280 | 0.000 / 0 | 0.000 / 0 |
| 10 个进程 | 44.724 / 6406 | 0.000 / 0 | 0.000 / 0 |
| 15 ms 定时器但只等键盘 | 9821.338 / 640 | 0.000 / 0 | 0.000 / 0 |
| 撤销剪贴板监听 | 6.816 / 680 | 0.054 / 1 | 0.000 / 0 |

原样摘两题，各按旧、新、原生的顺序。

```text
window 10.008 7.280 0 640 timers 0
window 10.010 0.000 0 0 timers 0
window 10.010 0.000 0 0 calls 1
filtered 10.010 9821.338 0 640 timers 0
filtered 10.002 0.000 0 0 timers 0
filtered 10.010 0.000 0 0 calls 1
```

最贵的是已经到点的 WM_TIMER。只等键盘时，程序取不到它，原先还一遍遍去等同一个已经过去的时刻。现在按消息范围、窗口或 QS 掩码选下一个时刻，留下这条消息给以后取。程序看过但没有取走的计时器不再冒充新消息，MWMO_INPUTAVAILABLE 仍看得到它。依据是微软 GetMessageW、MsgWaitForMultipleObjectsEx 和 ADR 0273。

空窗口的 64 次/秒来自共享页。线程睡下、醒来各只动一个「有几条在跑」的计数。时钟线程在自己的下一格看到没人在跑，才撤掉 kqueue 的周期事件、阻塞在原队列；第一个醒来的先补齐系统时间、中断时间、TickCount，再恢复周期事件。停钟是先说停了再看有没有人，醒来是先算上自己再看停没停，两边至少有一边看得见对方。头一版每次睡、每次醒都拿锁、拆装一遍定时器，两条线程来回传话时每一趟都要付，收的时候改掉了。时间页的两个写者串行，通知等者先放锁。没有改动登记等者、比代数、选择叫谁的次序。只在能判定安全的等待处算作不在跑，含退出时直接跳走的线程。绝对时刻、计时器和 APC 仍可能需要时钟发现校时。有程序还在直接读页就保留时钟。

另两处单独量过。

- 微软 RemoveClipboardFormatListener 和真机 Window/clip_viewer_chain、clip_owing。先登记、撤销两回，在无主人的空板上等。只停共享页以后仍是 `unlisten 10.006 0.800 0 41 timers 0`。没有主人、查看链和监听者才停查，再登记用 unpark，叫在 park 以前也留着。无界面用这次管理目录的专用板。
- 微软 Timeout Detection and Recovery。D3D12 看守只在队头已提交时计时。特意先交第二号，第一号还没交，2 秒里原样输出从 `前一号未提交，中断唤醒 63` 到 `前一号未提交，中断唤醒 1`。随后交第一号、完成第一号，第二号不完成，两版都按预期报 `第 2 个命令缓冲 0.2 秒没做完`。测的是 [watch.mm](../../tools/base-bench/idle/watch.mm) 的模拟提交，关闭了超时退出，没创建设备。

## 短等待和精度

微软 [timeBeginPeriod](https://learn.microsoft.com/en-us/windows/win32/api/timeapi/nf-timeapi-timebeginperiod) 要按参数配对，采用仍在申请的最小周期。[CreateWaitableTimerExW](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw) 专有高分辨率标志。[真机小游戏](../../tools/nt-answers/game/windows-2025.tsv) 在申请 1 毫秒以后答 `Game/sleep_1ms le3ms`。这些答案没有给出每个起始相位怎么舍入。

- 现成运行时的 timeBeginPeriod 是空壳（ADR 0269）。不能从没收到申请推出应用没申请。上表保留原精度，短 Sleep 的次数可随负载增加。不要把第二组数算进第一组。
- 只用了预留号中的 **0445**。补丁让 kernel32 记录各个较细周期的未配对次数，在最小值改变时向 NtSetTimerResolution 申请或撤销。这样程序说了要 1 毫秒，底座才知道，ADR 0269 的精确等待才开。
- 试过把默认精度下的短等待（1 毫秒到不足一格的 Sleep、MsgWait、WM_TIMER）对齐到下一格，能少醒一些，**没有收**：真 Windows 默认精度下确实会多等到下一格，可是没有软件靠它变慢才对，忘了申请精度的软件反而会从 1 毫秒变成 15 毫秒，省下的只是忙的时候的几次唤醒。下面探针里对齐的几行是那一版的。
- 新补丁对随题 Wine 源码做了 patch 试套，没下载、没重建整份 Wine。单独把补丁里的函数体编进两个 Windows 探针，配工作目录中单独带标记的运行时试验目录（其余文件用随题版本）。它只验证这条调用链，不能证明完整运行时的链接、转发、其他模块或 32 位路径。

[period.c](../../tools/base-bench/idle/period.c) 连续申请两次，撤一次，再撤一次。前四行是现成运行时（退出 1），后四行是单独链接补丁的探针（退出 0）。分辨率单位为 100 纳秒。

```text
before resolution=156250 sleep_ms=1.022
twice resolution=156250 sleep_ms=1.029
once resolution=156250 sleep_ms=1.032
after resolution=156250 sleep_ms=1.022
before resolution=156250 sleep_ms=15.616
twice resolution=10000 sleep_ms=1.024
once resolution=10000 sleep_ms=1.022
after resolution=156250 sleep_ms=15.596
```

单独链接补丁，另量 10 秒。依次是秒、CPU 毫秒、包空闲唤醒、中断唤醒和全程调用次数。

```text
sleep 10.006 9.851 0 640 calls 833
fine 10.002 65.685 0 10451 calls 12754
msg10 10.005 20.408 0 637 calls 829
timer15 10.005 19.363 0 635 timers 826
msg1000 10.000 0.404 0 10 calls 13
timer1000 10.004 0.542 0 10 timers 12
```

同一试验目录里运行 --ask，每项 40 次，单位毫秒。high1 为高分辨率可等待计时器。

```text
default sleep1 min=9.021 mean=15.460 max=15.773
default sleep10 min=14.312 mean=15.591 max=15.636
default sleep15 min=15.589 mean=15.624 max=15.654
default msg10 min=15.606 mean=15.625 max=15.643
default timer15 min=15.603 mean=16.015 max=23.686
default high1 min=1.018 mean=1.024 max=1.095
fine sleep1 min=1.015 mean=1.018 max=1.029
fine sleep10 min=10.019 mean=10.026 max=10.089
fine sleep15 min=15.021 mean=15.030 max=15.094
fine msg10 min=10.018 mean=10.029 max=10.067
fine timer15 min=15.025 mean=15.034 max=15.046
fine high1 min=1.013 mean=1.018 max=1.022
```

| 状态 | 底座做什么 | 仍要量什么 |
|---|---|---|
| 最小化 | 不按窗口状态强撤精度。能睡的线程照常交还读者资格 | 真软件是否还在发帧、Present、发 WM_TIMER，是否仍有可听声音 |
| 被完全盖住 | 同样保留申请。微软只说 Windows 11 对不可见、不可听的窗口进程不保证高精度 | 盖住、恢复和只盖一部分各量一次，区分前后台的消息率和音频周期 |
| 系统睡眠 | 仍用现有的相对 uptime、系统钟和电源通知。时钟线程运行时两钟偏移跳过 1 秒会通知重查，停写时醒来先补页 | 实机合盖再开，查绝对计时器、相对剩余时间、首帧和声音。这里没让机器睡眠 |

## 会定时醒的地方

按底座源码、自己写的 DLL 和补丁找，按触发条件合并相同的等待。下表省略 `base/crates/host/src/` 和 .rs，nt 指 `base/crates/nt/src/`。不含测试里的延迟、外部运行时未改的代码、驱动和系统内部调度。∞ 表示没有固定的超时上限，事件仍可提前叫醒。poll(0) 只当场探一次，缓存过期也要有人来问才查。

| 位置 | 多久 | 谁触发，为什么要醒 |
|---|---|---|
| clock 的 Ticker、start | 15.625 ms，能停时 ∞ | 共享页和校时，周期 EVFILT_TIMER。kqueue 失效时按绝对进度用标准库睡 |
| clock 的 Waiting、sleep | 截止时刻或 ∞，坏队列最多 1 ms 重查 | 有期限用一次性 NOTE_CRITICAL，无期限等地址或 EVFILT_USER。Sleep 短于 5 ms 时省去反复拆装共享钟 |
| nt/wait/sleep、wait、alert、idle、calls/keyed、keys、apc | wait_for_change 和 wait_for_change_on **没有统一上限**。传 None 一直等，其他等到传入的 Instant | 地址、代数、对象键和条件变量。WaitForInputIdle、按键、可警醒等待和队列等各自的条件，NtDelayExecution 的空指针用 100 年占位 |
| nt/timer、calls 的单/多对象、完成端口和延迟 | 请求的超时、最近的计时器或 APC，取最早 | 到期时推进周期。绝对等待保留校时重查，定时器没有各开一条轮询线程 |
| nt/queue、calls、calls/session | SetTimer 限 10…2147483647 ms，MsgWait 按参数；插入符默认 530 ms，悬停默认 400 ms | GetMessage、MsgWait、拖动等循环，只等能用的消息或仍要做的事。PeekMessage 本身不睡 |
| calls/send、drag、track、scroll/bar | 发送按参数，0 无限，失去响应 5 s。子菜单和滚动先 400 ms，菜单滚动再每 100 ms，滚动条连按每 62 ms | 等答复、开子菜单、拖动和按住滚动条期间，平时不跑 |
| cocoa、main_thread、calls/file_drop、cocoa/pasteboard | 平时等事件；同步服务 1 ms，拖放和兑现 2 ms 一看，分别最多 2 s、31 s | 等跨线程工作的同时还得接重入请求；主循环没有固定刷帧定时器 |
| calls/clipboard、cocoa/pasteboard | 有人盯时 poll 250 ms 或收到通知；变化时让 20 ms、500 ms 内复看。争用 1 ms，答复期限 3/5/30 s | Mac changeCount、跨进程清空和延迟提供。没人盯时现在停下 |
| cocoa/notifications.m、macfeel.m、changes.m | 气泡出现前 250 ms，出现后 2 s 最多再查 5 次，消失后 500 ms | 仅气泡回报；普通托盘图标、电源、屏幕、校时按通知 |
| proxy | 首次登记后每 1 s，键销毁退出，headless 不启 | 代理默认值改变要通知注册表。真实桌面仍有这项开销 |
| nt/pipe、pipes、pipes/end、pipes/sleep | 同步读写的 kevent ∞，失败 1 ms；收尾 poll 1 ms。WaitNamedPipe 默认 50 ms、分片 500 ms、退让 1…16 ms，退出宽限 500 ms | fd 就绪、撤销、等空实例或等另一进程交还；不把找实例的频率用在空管道读上 |
| engine、net、net/mac、net/leave | 没有期限时 kevent ∞，否则最近期限，每次上限 86400 s。连接重试近端 50 ms、其他 500 ms 默认 4 次；离开争锁 1 ms，poll 120 s | 套接字、异步管道、连接和关闭。就绪探测 poll(0)，keepalive 按套接字设置 |
| peer、child | 新连接失败 5 ms 再试，交接重试最多 50 ms。局部读写 100/200/500 ms，查询 2 s、交接 20 s。子进程报到 60 s | 接客本身阻塞，等子进程退出由系统通知。超时为防对方中途退出 |
| shared/named、shared/events、hive | 有共享互斥体时 100 ms，否则地址等待 ∞。系统地址等待不可用时退到最多 5 ms | 检查原主人是否死了，其他等共享代数或注册表日志变动。仍有互斥体就可能有这项开销 |
| shared、shared/turn、opens、ranges、hive | 争锁 20/50 µs 或 1 ms，蜂巢冲突 2 ms，使用判断 1.5 s | 抢共享表、打开记录、文件区间和注册表日志时退让 |
| files、files/moves、names、nt/file、watch/place | 50/100 µs、1 ms，个别重试预算 200/250 ms；普通 fd poll ∞ | 名字、改名、范围锁、目录记录冲突。目录信息 1 s 和 progman 的 100 ms 是按需缓存 |
| watch、watch/streams | FSEvents 按变化通知，有待清理记录才排 500 ms，交接 5 ms | 补齐移动和延迟的事件，移动 1 s，流首批 5 s、其余 30 s 的迟到判定 |
| nt/thread、suspend、threads、front | 等停下逐次加到 1 ms，最多 2 s；挂起 1 ms、最多 100 ms。线程联络 5/2 ms 限 2/5 s，前台 2 ms 限 500 ms | 停线程、接手、前台交接期间 |
| leaving、calls/finishing、calls、run、reboot/restart | 退出观察 5…250 ms，看守 50 ms，停住确认 50 µs；收尾 10/50/100 ms，会话宽限 30 s，重启另有 5 ms | 仅关程序、注销、重启、等保存或收尾时 |
| services、runtime_registry、shells | 服务就绪 2 ms 最多 60 s，独处再等 2 s；生成注册表 5 ms 最多 20 s，外壳锁 2 ms 最多 2 s | 初始化或确认最后一个客户端退出 |
| conpty、conpty/service、tty、window | 普通 poll ∞，关闭 10/50 ms，Esc 和 tty 等待 40 ms，有屏幕读者 500 ms。脏帧间隔 16 ms，通信期限 500 ms 或 3/5/6 s | 终端输入歧义、回送、画面和退出确认。不是每个 GUI 进程都有 |
| count、profile、calls/stage、lead、cocoa 脚本 | 1 s、1 ms、40 ms；脚本点击 30 ms、重试 5 ms、迟到提醒 3 s、指定等待 | 仅开计数、按函数采样（ADR 0299）或自动操作时。本次不在被量进程开采样 |
| d3d12/unix/gpu.mm、store.h | 已提交的队头按超时的 1/8 查，限 1…500 ms，默认 20 s 报挂再等 10 s；积存着色器默认 5 s 后写 | 看守已改为空队列阻塞。缓存有东西才排延迟写 |
| d3d12/pe 的 dxgi、d3d12、common | WaitForVBlank 睡到下一帧，刷新率未知取 60 Hz。待呈现等 100 ms 或 ∞；排空 Sleep(1) 最多 2000 次，初始化竞争 Sleep(0) | 应用等垂直同步、限领先帧、改交换链、等围栏；工作队列空时无限等 |
| dlls/httpapi.c、shell/powershell.c | 下一请求到期或 ∞；子进程 ∞ | HTTP 期限、通知和进程退出 |
| wine-patches 0120、0271、0295 | UIAnimation 约 1000/hz ms，DispatcherQueue 挂最早一个 SetTimer，合成动画 Sleep(16) | 程序要求动画、排了任务或合成时，按帧或任务触发 |
| wine-patches 0406、0407 | 流事件线程按 stream->period 校准，音频单元按设备缓冲回调；设备变动重试 50/150/500/1000 ms 后无限等 | 音频事件、混音与端点失效。只开流没有提交样本在本机未测成 |
| wine-patches 0080、0323、0413 | 关机间隔 50 ms，退出按参数或无限等，代理等待 10 ms 重试、5 s 期限 | 启动遇上正在关机、退出和代理请求时 |

## 怎么复量

[windows.c](../../tools/base-bench/idle/windows.c) 建 Windows 窗口但不显示到 Mac。[mac.c](../../tools/base-bench/idle/mac.c) 直接用 kqueue、管道、pthread、waitpid 和 AudioQueue。Mac 的窗口与托盘只放相应数量的事件源，10 条线程各等一根管道，声音队列打开不提交缓冲。它是相同等待方式的无界面对照，量不到 AppKit 窗口、合成器和菜单栏。父等子、父子各睡包括两个进程，十进程项把十份相加。

[measure.py](../../tools/base-bench/idle/measure.py) 用原生 Python 和仓库的 base-perf/rusage.py 读启动时记录的进程号。各自报 ready 后再留 0.5 秒，取两次差，中间睡 10 秒。CPU 用 mach_timebase_info 折成毫秒。输出依次是题名、实测秒数、CPU 毫秒、包空闲唤醒、中断唤醒。最后可选的 calls、timers 是整个约 13 秒程序的次数，不能拿它除以 10。试跑时刚初始化的辅助进程也报号、路径过长，另一次试跑程序路径已换，均弃掉，正式测量把初始化放在取样以外。回归题和部分编译、探针同期进行，调度有噪声，尤其不要拿短等待的单次差推算整机功耗。

在项目根目录执行。x86_64 的两个底座文件要放在一起，ntdll 指到同一份运行时。IDLE_CASES 为空格分隔的题名，不设跑全部。IDLE_CHECK=1 另查 filtered 的 100 毫秒 CPU 门槛和 unlisten 的 10 次唤醒门槛。没有就绪的题退出非零，细节留在每题的 err。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/i.XXXXXX")
export TMPDIR="$work" KEAINIE_HOME="$work/h" CLANG_MODULE_CACHE_PATH="$work/modules"
mkdir -p "$KEAINIE_HOME"
src=tools/base-bench/idle
target=x86_64-apple-darwin
(cd base && nice cargo build -j 4 --locked --release --target "$target" -p base-host)
base="$CARGO_TARGET_DIR/$target/release/keainie-base"
ntdll="$PWD/cx-things/rt/lib/wine/x86_64-windows/ntdll.dll"
nice x86_64-w64-mingw32-gcc -O2 "$src/windows.c" -o "$work/w.exe" -lwinmm -lws2_32 -lshell32 -luser32
nice x86_64-w64-mingw32-gcc -O2 "$src/period.c" -o "$work/period.exe" -lwinmm -luser32
nice clang -O2 "$src/mac.c" -o "$work/mac" -framework AudioToolbox
python3 -I "$src/measure.py" "$KEAINIE_HOME" "$work/mac"
python3 -I "$src/measure.py" "$KEAINIE_HOME" "$base" --ntdll-start "$ntdll" "$work/w.exe"
(cd base && nice cargo test -j 4 --locked --target "$target" -p base-host --test windows -- idle_window --nocapture)
```

GPU 模拟题在根目录单独编，沿用上面的 work 和 src。

```sh
nice clang++ -std=c++17 -arch x86_64 -O1 -Wall -Wextra -Werror -fobjc-arc \
  -fno-c++-static-destructors -mmacosx-version-min=15.0 '-DKEAINIE_TRANSLATOR="idle"' \
  -o "$work/watch" "$src/watch.mm" base/d3d12/dxil/dxil.cpp -framework Metal -framework QuartzCore -framework Foundation
"$work/watch"
```

## 看守和回归

[scripts/check-base.sh](../../scripts/check-base.sh) 在有 x86_64 目标时跑 cargo test --all --locked --target x86_64-apple-darwin，已包含 [windows.rs 的 idle_window](../../base/crates/host/tests/windows.rs)。单起一个测试进程建空窗口，GetMessage 等 5 秒的 WM_TIMER，唤醒两项各不超过 20，核对消息、经过时间和直接读共享页的进度。外层 20 秒无回应也失败。外层守候不算进子进程。

```text
空窗口 5.004396375s，共享页走了 5016 毫秒，空闲唤醒 0，中断唤醒 322
assertion failed: idle <= 20 && interrupts <= 20
空窗口 5.004794292s，共享页走了 5015 毫秒，空闲唤醒 0，中断唤醒 1
test idle_window ... ok
```

另测 `idle_filtered_timer` 的窗口、范围、掩码和已看消息，先写测试时缺少 due_for_message。精度题先报 `left: 15.625ms`、`right: 500µs`，现已通过。最终跑过 base-nt 的队列、等待、定时器、精度共 67 个测试，base-host 时钟和剪贴板 14 个、事件等 10 个集成测试文件共 51 个，另有上面的窗口看守。两种架构的相关库 Clippy、x86_64 的 windows 测试 Clippy、底座 fmt、build-wine.sh 的 bash -n 和 ShellCheck 通过。未跑完整 check-base.sh 和 check.sh，前者还查工作目录外的运行时。

五组 x86_64 题分别在改前和最终版各连跑 8 遍。按 [small.txt](../../tools/nt-answers/small.txt) 编译和取门槛，按 small.sh 的逐行交集计数。80 次退出码都为 0，没有等到外层 35 秒截止。匹配数每一遍都相同。

| 题 | 改前每遍 | 改后每遍 | 门槛 | 新旧标准输出 |
|---|---:|---:|---:|---|
| two/order | 40 | 40 | 42 | 逐字相同 |
| chromium/xmsg | 9 | 9 | 114 | 逐字相同 |
| stopping | 33 | 33 | 33 | 仅 3 行 info_ 统计变化 |
| wakeone | 22 | 22 | 22 | 逐字相同 |
| killed | 35 | 35 | 36 | 逐字相同 |

只有 stopping 和 wakeone 达标。order 的三行差别在跨进程改窗口层次和位置；xmsg 的扫消息大量答 e=1400，stderr 另有未实现的跨进程参数搬运提示；killed 少了 Killed/exit_process 的 others=stopped。沙盒下这三组两版相同，不能据此判定在正常权限下没有漏叫。

另开 IDLE_CHECK 的原样输出如下。

```text
old=1
filtered 10.001 9694.360 0 640 timers 0
filtered 只等键盘时仍在空转
unlisten 10.004 5.651 0 681 timers 0
unlisten 取消监听后仍在轮询
latest=0
filtered 10.005 0.000 0 0 timers 0
unlisten 10.005 0.256 0 1 timers 0
```

沙盒和缺测保留原文。nice 已加，系统没有允许调整优先级，编译命令本身跑完。没有提权。套接字停在本机回环绑定；Windows 声音流在打开时就失败，不能用原生队列的数顶替。

```text
nice: setpriority: Operation not permitted
zsh:23: nice(5) failed: operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
bind 10013
bind: Operation not permitted
waveOutOpen 2
```

## 给真机的题

1. 真 Windows 上运行 [period.c](../../tools/base-bench/idle/period.c) 编出的 period.exe 和 period.exe --ask。先记系统版本、当前分辨率和别的程序是否正在申请精度，再比较两种状态的最小、平均、最大间隔。Sleep(1/10/15)、MsgWait(10)、WM_TIMER(15) 落在格子中间时，能否提前到这一格，还是等到下一格？重复申请、交错 1 和 5 毫秒、直接 NtSet 后再撤回各怎样？高分辨率计时器单独核对。
2. 在外面用带 0445 的完整运行时量真软件，特别是 32 位、音频事件线程、等垂直同步、改交换链和长时间开的共享互斥体。分前台静止、最小化、完全遮挡、唤醒后四组，记每个进程和总和，分开无声流和持续提交零样本。补跑 socket、audio 和受限的三组跨进程题。
3. 同样的主菜单若仍接近一个核，再另跑 ADR 0299 按函数记账，分开消息筛选、程序主动查询、帧提交和后台任务。不要把采样线程本身的 1 毫秒间隔混进空闲测量。这里没有启动真软件，不能据此推算它省了几个核。
