# Windows 动画库 uianimation.dll

## 第二轮逐行对照

依据 [64 位答案](../../tools/nt-answers/uianim/windows-2025.tsv) 和
[32 位答案](../../tools/nt-answers/uianim/windows-2025-32.tsv)。下文行号从 1 起，空行也计。
前 2523 行两份相同。只把本地输出的 CRLF 换成 LF，用系统 `diff` 比，
匹配数取真机总行数减去以 `< ` 开头的行数。另查多出来的行，避免漏掉多发的事件。
第一卷最后只差计时器的帧数。所有手推帧和回调逐行一致。

| 依次叠加的补丁 | 64 位，满分 2536 | 32 位，满分 2532 |
|---|---:|---:|
| [0120 原样](../../base/wine-patches/0120-uianimation.patch) | 1597 | 1593 |
| [0121 查询、出参和重复排程](../../base/wine-patches/0121-uianimation-queries.patch) | 2108 | 2103 |
| [0122 整帧通知、暂停和恢复](../../base/wine-patches/0122-uianimation-events.patch) | 2293 | 2289 |
| [0123 舍入、限值、圈数和第二版查询](../../base/wine-patches/0123-uianimation-values.patch) | 2355 | 2351 |
| [0124 变量交接和优先级](../../base/wine-patches/0124-uianimation-handoff.patch) | 2396 | 2393 |
| [0125 加减速和抛物线](../../base/wine-patches/0125-uianimation-curves.patch) | 2526 | 2522 |
| [0126 自定义插值器](../../base/wine-patches/0126-uianimation-interpolator.patch) | 2535 | 2531 |
| [0127 第二版循环](../../base/wine-patches/0127-uianimation-repeat.patch) | 2535 | 2531 |
| [0128 合成动画](../../base/wine-patches/0128-uianimation-composition.patch) | 2535 | 2531 |
| [0129 连锁冲突、截止时间和回归题](../../base/wine-patches/0129-uianimation-chain.patch) | 2535 | 2531 |

### 第一卷能判定的规则

| 答案行 | 观察和处理 |
|---|---|
| 19、25、28～30、88～91、210～214、289 | 没在播放时 GetElapsedTime 报 802a0102。活动中查过渡时长报 802a0101，时长未定报 802a0006。失败时这些数值出参写 0。板状态事件中 GetStatus 报 802a0003 并写 0。按任务说明，GetElapsedTime 在事件中也作同样处理，第一卷回调里只查了状态，第二卷再核对。 |
| 25～37、55～62、212～218、262～267、272～279 | Schedule 成功为 0/3，重复为 0/2，不重复发通知。已排程就能查到当前板。首帧就结束走 1→5→6，普通播放仍有 1→3。先通知板更新、结束、就绪，再通知值、整数，最后管理器空闲。结束后变量事件的板为空。 |
| 90～108、154～167、465～468、499～502 | 常量和离散保持期不发更新。显式初值和原值不同，跨过起点后又回到原值时，板可以有更新而变量没有。相同的打印值也可能有值事件，按实际浮点值比较。 |
| 218、1503～1514、1523～1531 | 最近整数取 floor(x+0.5)，−1.5 得 −1。下界设到 4、上界仍为 3.5 可成功。保留未限幅的轨迹，先判低于下界，再判上界。前三次读 4，到 1.5 秒读 3.5。 |
| 1542～1548、1567～1576、1585、1596～1601、1642～1660 | 时间倒退报 802a0109，更新结果写 0。重复 Shutdown 成功。首段从 0.5 秒开始，0 秒仍是已排程。次数 2 含首次，2.5 秒折回，4.5 秒结束。无限循环在 1 秒 Conclude 后走到 2.5 秒。 |
| 1709～1715、1757～1762、1805～1819、1858～1863 | Finish(.5) 将剩余段压进半秒。播放中 Abandon 发 3→4→6。暂停仍刷新前值，恢复首帧只校准时钟。禁用动画后下次 Update 到终点。 |
| 1910～1916、1968～1982、2026～2040、2267～2285 | 优先级不足发 1→7→6，Schedule 为 0/1，旧板不变。允许裁剪时只交接冲突变量。排程后仍查到旧板，新板开始后由它写值。保留的另一变量或另一段可让旧板继续，照原时刻结束。 |
| 2085～2101、2149～2164、2210～2218、2270～2279 | 压缩或结束循环后同帧交接，先退旧板再进新板。共享变量只算到最后写入的板。结束循环后还要询问能否避免延迟。未开始的板被取消则走 1→2→6。两板同时变化时，先报告这帧结束的板，再报仍在播的板。 |
| 2332～2342、2365～2376 | 短段结束后仍查得到原板，询问 DELAY 后可立即接手。显式 Hold 则两次 FAILURE 被拒后排程失败。两种情况下再设最长延迟都报 802a0004。 |
| 2389～2401、2443～2458、2460～2467、2491～2499 | 三维变量整组通知，播放中估时为 0，结束后成功返回 −1。按欧氏距离除以速度，√152/2 打印为 6.16441。ScheduleTransition 的临时板释放后再查时长报 802a0106，输出 0。 |

### 过渡的判别点

记起终值为 x、y，起末速为 v、w，位移 Δ=y−x，时长 D，u=t/D。逐点比较原题打印的整行，
包括 12 位有效数字、前值、终值和舍入结果。每种位数各 16×18 点。

- 8～188 的瞬时、常量和离散保持原式，离散在 0.749 秒仍为 2，0.75 秒变 10。
  189～383 的线性取 x+Δu，按速度走取 D=|Δ|/speed。1461～1475 的线性时长 −1 允许创建；
  零速度、加减速比例和为 1.6、零周期仍报 80070057。第一卷没问 −1 后怎样排程。
- 384～575 的速度正弦取 x+v·sin(kt)/k，k=2π/周期。范围正弦用上下限的中点和半差，
  反正弦求过起点的相位，下降时换成 π 减该相位。673～765 的反转取 x+vt(1−u)，1 秒为 3.5。
- 576～669、1364～1457 的加减速两题只改初速。0.25 秒分别为 3.07129530059 和 2.4。
  设加减速比例为 a、b，V=vD，A=1−(a+b)/2。把归一化时间上速度图的面积设为 Δ，
  解 A·K²−Δ·K+a·V·(Δ−V/2)=0，取位移方向的外根。实际加、减速时间占比分别为
  a(K−V)/(K−aV) 和 bK/(K−aV)，峰速 K/D。三段分别按匀加速、匀速、匀减速积分。
  578、590、1366、1378 显示未给初始条件时未知，给齐后为 2。高速越界、缺单项输入待复测。
- 766～958、1179～1261 的三次取 x+Δu²(3−2u)+Du(1−u)[v(1−u)−wu]。
  平滑停止在 0<2Δ/v≤上限时用这个时长，否则用上限，末速为 0。初速 3 和 16 分别走 2 秒、1 秒。
- 959～1057、1262～1363 的抛物线前半段分别是 2+3t+t² 和 2+3t−2t²。设加速度大小为 g，
  第一段有符号加速度 G 的方向由 Δ−(v+w)|w−v|/(2g) 决定。交接速度 P 与 G 同号，
  P²=GΔ+(v²+w²)/2。经过 (P−v)/G 秒换成 −G，再走 (P−w)/G 秒。时长分别为
  2.24341649025 和 3.7707614934。初速很大、位移很小的另一支留给第二卷。
- 1060～1067、1077～1096、1147～1168 的自定义插值器在首次问时长时才问依赖。
  这题末速不依赖初值，先用零输入求末速，设初值后再求终值。排程复用结果；
  播放中只问位置，重排后跨过起点先取 0，发开始事件，再取 0.5。其他依赖组合尚未逐一实测。

### 计时器

64 位 2521～2534、32 位 2521～2530 都是排程后已启用，重复 Enable 返回 S_FALSE。
两次实测帧数不同，分别是 3 对和 1 对。两份都在泵消息 0.4 秒后读到 1，IsEnabled 和 Disable
都返回 S_FALSE。只靠这两份记录无法判定最后一次 PostUpdate 内是否已停，保留原来的时钟和空闲策略。
本地两边各 7 对，分别多出 8 行和 12 行回调，另有一行计数不同。单独核对交替顺序、次数配对和终值后，
只去掉 `!pre`、`!post` 和 `timer x=…`，其余 2529 行完全相同。

### 第二卷要问的事

[新题 uianim2.c](../../tools/nt-answers/uianim2.c) 只在本地跑过。下面两条由维护者出题时用，本轮没有推送。

```sh
tools/ask-windows/ask.sh tools/nt-answers/uianim2.c "-lole32 -luuid" "" "timer"
ASK_BITS=32 tools/ask-windows/ask.sh tools/nt-answers/uianim2.c "-lole32 -luuid" "" "timer"
```

- `play 0` 依据 [RepeatBetweenKeyframes](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationstoryboard2-repeatbetweenkeyframes)
  和 [OnLoopIterationChanged](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationloopiterationchangehandler2-onloopiterationchanged)。
  本地按每程折回，交替时反向，最后的分数停在相应位置。登记通知后参与估时。
  请核对 0.5、2、2.5、7 和无限次的终值、整圈落点、首圈编号、跳帧是否逐圈补报、Conclude 后的方向。
  分数或反向循环后又接新段时，段间衔接还没验证。
- `play 1…5` 和 `vector` 依据 [GetCurve](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationvariable2-getcurve)、
  [GetVectorCurve](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationvariable2-getvectorcurve)
  和 [IDCompositionAnimation](https://learn.microsoft.com/en-us/windows/win32/api/dcompanimation/nn-dcompanimation-idcompositionanimation)。
  用记录调用的对象收曲线。可写常量、跳变、直线、反转、三次、平滑停止和分段二次，普通整段循环可在起点写 AddRepeat。
  请核对 Reset、绝对时间、各段偏移和系数、End、维数错误，以及排程、Finish、Abandon 相对曲线通知的次序。
  正弦的频率和相位换算、贝塞尔、限幅、重叠、延后、交替和播放中的循环导出仍返回 E_NOTIMPL。
  新题速度正弦 1.25 秒的末位在本地两种位数不同，64 位报更新，32 位没报，留了 17 位输出。
- `chain 0…3` 依据 [Scheduling a Storyboard](https://learn.microsoft.com/en-us/windows/win32/uianimation/storyboard-construction)
  和第一卷 1910～1915、2085～2094。第三块板等第一个变量时撞上将来的第二块板，延后要回查，
  所有比较成功后才改旧板。请核对比较次序、拒绝后是否完全回退、压缩到 2.25 秒时当前板是谁、
  裁剪后又 Abandon 会不会恢复旧轨迹。还没做任意依赖链的传递压缩和撤销后全局重排。
- `limits 0…3` 问第一版回调内查时间、负时长的后续调用、过大初速、只设初值的时长和暂停期间没有 Update 的恢复。
  `timer` 分别跑线性和常量，在 Pre、Post 中读启用状态和值，问最后一次 Post 内是否停表、常量是否有 Post。

### 第二轮本地记录

2026-12-27，用 `target-cx/uia` 上轮的本地运行时副本、第一卷程序和注册资源。
设置 `KEAINIE_BASE_HEADLESS=1`，新建 `target-cx/uia/home2` 作 KEAINIE_HOME。
按上轮的 Wine 头、MinGW-w64、UCRT 和 `-O2 -Wall -Werror` 单编模块，
新增合成接口头从给定 Wine 的 dcompanimation.idl 用 widl 生成。没有整包构建、运行图形应用或连接合成设备。
原有 target-cx 已占 3.3 GB，新增的 home2 实测 190 MB。0120 未改。用副本反打 0120 后，
逐份 `git apply --check` 和 `patch -p1` 打到 0129，和编译目录逐文件相同。再倒序撤掉九份新增补丁，恢复到 0120。

每轮两边都另跑了随机题。最后一次本地核对和回归输出如下，第二卷的 refs 仅统计题里回调的引用。

```text
trees identical
0120 restored
x86_64 final2 2535 / 2536 2544 ['timer x=1 pre=7 post=7']
i686 final2 2531 / 2532 2544 ['timer x=1 pre=7 post=7']
x86_64 prefix=2523/2523 samples=288/288 stable=2529/2529 pre/post=7/7
17644:uianimation: 46 tests executed (0 marked as todo, 0 as flaky, 0 failures), 0 skipped.
seed=27182818 boards=4096 errors=0 retained=0 held=0
x86_64 probe cases=20 refs=0
i686 prefix=2523/2523 samples=288/288 stable=2529/2529 pre/post=7/7
17688:uianimation: 46 tests executed (0 marked as todo, 0 as flaky, 0 failures), 0 skipped.
seed=27182818 boards=4096 errors=0 retained=0 held=0
i686 probe cases=20 refs=0
```

新题本地线性的最后一次 Post 和结束后读数如下。常量两边各有 7 次 Pre，没发 Post。

```text
!post enabled=1 value=0/1
!done enabled=1 value=0/1
```

沙盒拒绝了调低优先级和跨进程放句柄，没有提权或另走其他途径。nice 仍启动了编译器，进程内测试正常结束。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

## 第一卷的题目和跑法

[题](../../tools/nt-answers/uianim.c) 用 MIT 许可，纯 C。只用公开 COM 接口，不建窗口、不画图。
在仓库根目录由维护者运行下面一条命令。它会把题推到临时出题分支，在 Windows Server 2025 上跑两趟。
这次没有执行它。

```sh
tools/ask-windows/ask.sh tools/nt-answers/uianim.c "-lole32 -luuid" "" "random"
```

第一趟逐行记 HRESULT 和输出值，第二趟只看随机题。要问 32 位，在命令前加 `ASK_BITS=32`。
本机的 MinGW-w64 已有两版接口的声明。题里的回调对象按公开接口顺序填方法表。
编译选项为 `gcc -O2 uianim.c -lole32 -luuid -o uianim.exe`。

- `curve 0…15` 每块板各用一个管理器。从 0 到 5 秒手推 18 次，包含离散跳变前一刻和正好跳变时。
  创建、设初值和初速、加段、排程、结束后都查时长。再次排程分别在活动中和结束后试。
  `curve 16…19` 问负时长、零速度、加减速比例之和超过 1、零周期。
- `case 0` 问正负舍入、上下界、标记不存在和重名、过渡复用。1、2 问错开半秒的关键帧、
  强制时长、重复和无限循环的 Conclude。3…6 问 Finish、Abandon、暂停恢复和禁用动画。
  7…13 问拒绝抢占、裁剪、延迟、压缩、结束循环、取消还没开始的板和争用保留变量。
  `hold 0/1` 只改变是否 Hold，观察短段先结束时另一块板能否接手。
- `t=-1` 表示只读、不调用 Update。斜线前面是十六进制 HRESULT，后面是输出值。
  99 和 −99 是调用前填的哨兵。感叹号开头的是回调，按发生顺序打印，板号 1、2 表示两块板，
  0 表示空，3 表示其他。每块板的状态回调里再查一次 GetStatus。
- `vector` 问第二版管理器、维数不符、三维线性过渡、整组值变更通知、下个事件估时和按速度走直线。
  `curve 12` 用第一版工厂接自定义插值器，位置取初值加时间的平方，同时打印依赖、初值、速度和终值调用。
- 只有 `timer` 用真实时钟。给管理器挂一个 0.12 秒的线性过渡，泵消息 0.4 秒。看终值、事件顺序和
  IsEnabled，帧数会随机器负载变，不能拿帧数作逐字比较。

## 按什么实现

[Storyboard Overview](https://learn.microsoft.com/en-us/windows/win32/uianimation/storyboard-construction)
说明了同一变量按加入顺序接段，不同变量可以同时走。关键帧只向前引用已经加入的段。
后一段提前开始就从交接点取位置和导数。短段结束后把变量让出来，HoldVariable 才保留到整块板结束。
[RepeatBetweenKeyframes](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationstoryboard-repeatbetweenkeyframes)
和 [Conclude](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationstoryboard-conclude)
区分有限和无限循环。更新时把时间折回那一圈，不按重复次数分配段。

[状态枚举](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/ne-uianimation-ui_animation_storyboard_status)
和 [Schedule](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationstoryboard-schedule)
规定常规查询只能看到 BUILDING、SCHEDULED、PLAYING、READY。结束、取消、截断和优先级不足通过回调报告，
回到 READY 才能再排。[Abandon](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationstoryboard-abandon)
在播放中会发截断和就绪事件（第一卷 1758～1761）。[HasPriority](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationprioritycomparison2-haspriority)
里 S_OK 让新板优先。先问完冲突再改排程。默认最长延迟取零，优先级只够避免失败时也要和避免延迟分开。

[Update](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationmanager-update)
推进时钟。手推模式不启线程。活动队列持有故事板，板持有变量和过渡，管理器查标记用弱引用。
[Shutdown](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationmanager-shutdown)
断开管理器、板和变量持有的外部接口。事件期间保活，拒绝嵌套编辑排程。

[计时器的更新顺序](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/nf-uianimation-iuianimationtimereventhandler-onpostupdate)
是先 PreUpdate，再 OnUpdate，变量变了才 PostUpdate。
[空闲策略](https://learn.microsoft.com/en-us/windows/win32/api/uianimation/ne-uianimation-ui_animation_idle_behavior)
选 DISABLE 时，忙起来启动，空闲时撤掉线程计时器。显式选 CONTINUE 仍可继续发事件。
用 QueryPerformanceCounter 取秒数，用 SetTimer 投递到创建线程，应用要派发消息。
查计时器表的锁在调用外部接口前放开。文档没有给出统一的毫秒常数，本版按当前显示模式的刷新率取整毫秒，
没有有效刷新率时按 60 Hz 请求，实际投递受系统计时器精度影响。没有测显示器垂直同步或 CPU 占用率。

## 第一轮本机记录（仅 0120）

2026-12-27，在工作目录给的 macOS 沙盒、`cx-things/rt` 本地底座 0.1.0 副本上跑。
没有采集机器型号、系统小版本或负载。设 `KEAINIE_BASE_HEADLESS=1`，`KEAINIE_HOME` 用新建的
`target-cx/uia/home`。没用显卡、声音、管理员权限或系统安装。
`git apply --check`、干净副本实际打补丁和反向试打均通过。
用 MinGW-w64 的 widl 从给定 Wine IDL 生成接口和注册资源，用对应位数的 GCC、Wine 头和 UCRT 编译，
`-O2 -Wall -Werror`，关闭 Wine 调试宏。只单编这个模块，没重建整套 Wine 或底座。
本地测试 DLL 导出 DllGetClassObject 和 DllCanUnloadNow，底座读取 WINE_REGISTRY 注册资源。
没有整包构建才带的注册、反注册入口和类型库。两个测试 DLL 都在忽略目录，不进仓库。

| 文件 | 字节 | SHA-256 |
|---|---:|---|
| `target-cx/uia/x86_64/uianimation.dll` | 246517 | `0af4a4017ffb89b2b5bed0342efffbe484e2d128bfa4dcfe6f7d8b8540ca38b6` |
| `target-cx/uia/i686/uianimation.dll` | 233259 | `21a4ecd87ba2bc9c8798052e9f978c3529d25bbdf9392d0469ce92f1d44b922d` |

原版两边开头都是下面两行，99 是原来填进去的值。

```text
call(b,GetStatus,&status) 80004001
initial=99
```

换成补丁版后，两边的 `delivery.log` 这次都是 2587 行，逐行相同。摘录如下。

```text
call(b,GetStatus,&status) 00000000
initial=0
!board1 1>3 query=0/3
!value 1/1 2>10
!integer 1/1 2>10
!updated 1
!board1 3>5 query=0/5
!board1 5>6 query=0/6
!manager 1>0
vector 4 0 4 -1 end=2 7 -6 next=0
speed before=6.16441
speed after=6.16441
timer x=1 pre=7 post=7
call(timer,IsEnabled) 00000001
```

固定种子 0x27182818，每块板 1 到 6 段，线性、三次、常量、离散、加减速混排，随机加循环、Finish 或 Abandon。
每次 Update 后检查有限且落在 [−5,5]，释放板和变量后看回调还有没有引用。另编计数版，
只统计本模块成功的 calloc 和非空 free，最后一次释放库后读数。两种位数都得到下面三行，
最后一行是常规题，前两行是随机题。这个计数不覆盖系统或 COM 内部的分配。

```text
seed=27182818 boards=4096 errors=0 retained=0 held=0
alloc=39532 free=39532 delta=0
alloc=305 free=305 delta=0
```

Wine 原测试 14 项，另加建板、释放调用方过渡引用、线性中点、结束和重排等回归检查。
按上面的本地候选公式独立核算每组 18 点，允许绝对误差 1e−9。实际输出如下。

```text
de60:uianimation: 26 tests executed (0 marked as todo, 0 as flaky, 0 failures), 0 skipped.
dec4:uianimation: 26 tests executed (0 marked as todo, 0 as flaky, 0 failures), 0 skipped.
x86_64 samples=288 hold=ok vector=ok timer=ok
i686 samples=288 hold=ok vector=ok timer=ok
```

沙盒拒绝了降低优先级和跨进程放句柄，没提权或重试这两项。nice 仍启动了编译器，
进程内 COM 测试正常退出。标准错误有如下两条。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```
