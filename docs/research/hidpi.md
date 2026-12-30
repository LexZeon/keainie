# 底座在高清屏上画多大

微软文档「High DPI Desktop Application Development on Windows」「DPI virtualization」把程序看到的坐标和实际像素分开。
[以前的测量](dpi.md)里，同一个 400×300 点的客户区，感知 DPI 的程序要画 800×600，不感知的只画 400×300。
从 7ab72a42 起，有窗口时默认按屏幕倍数画，不用再设 `KEAINIE_BASE_SCALE=auto`。
指定 `1`、`2` 才会强制所有屏同倍数。无窗口测试默认一倍。跨屏的办法和检查见⑨。
窗口表里的整窗和客户区都从主屏左上角算，单位看这扇窗口。

## 边界

| 进出哪里 | 哪一边用什么单位 | 在哪里换 |
|---|---|---|
| 主屏、工作区、虚拟桌面 | CoreGraphics 给点，程序看自己的坐标 | display 的 screen、monitors，缓存留点，查询时换。显示模式另列，EnumDisplaySettingsW 文档规定用物理像素 |
| 进程、线程、窗口 | 主屏决定系统 DPI，没声明的看到 96，窗口记创建时的上下文 | user32 从清单、三种声明入口交到 NtUserSetProcessDpiAwarenessContext。窗口过程的参数块带上下文 |
| 系统指标和字 | 普通调用看当前 DPI，ForDpi 用参数 | metrics、params、window 的边框计算。程序给的像素和字号不再乘一次 |
| 窗口表、客户区和消息 | 每扇窗口的布局、命中、失效区和 WM_SIZE 都用它自己的像素 | 到 NSWindow 和客户区 NSView 才除倍数，保留半点 |
| 输入 | AppKit 给点，鼠标消息和光标位置用 Windows 坐标 | cocoa 的 windows_point 和 global_point 互逆。先去副屏偏移再乘，反向先除再加。原始设备计数不乘 |
| GDI、分层窗口、拖动和截图 | Surface、CGImage、屏幕读回和台子 BMP 都按窗口像素 | 同倍数不重采样，CALayer 的大小用点，contentsScale 指每点几个像素。自画光标的图和热点一起换 |
| DirectX、OpenGL、Vulkan | 视图边界用点，渲染目标用像素 | Metal 层、子视图、离屏目标和交换链。游戏指定的缓冲大小原样保留 |
| 进程间 | 共享窗口的整窗和客户区矩形来自创建者，读取者可能用另一种比例 | desk 的 Card 和 window 的查询、命中、父子关系，消息只对含坐标的字段换算 |
| 屏幕间 | 系统感知保持启动时的 DPI，每显示器感知看交集最大的屏 | 窗口过界或显示配置变了就重算。换算屏幕坐标时先减掉本屏原点，见 [ADR 0339](../adr/0339-per-monitor-dpi.md) |

## 试做的范围

见 [ADR 0331](../adr/0331-base-hidpi.md)。强制两倍时，感知 DPI 的台子窗口从 180×90 到 360×180，
逐点对过格子和小字。不感知的窗口保持 180×90。真屏观感、GPU 呈现和帧率没测。
①到⑤是第一轮记录。真 Windows 2025 的一倍答案、同进程不同感知的画面和复测见⑥以后。
跨进程父子窗口还没做完。

## ① 声明和坐标

借来的 user32 用 NtUserGetSystemDpiForProcess 取得主屏 DPI，自己读清单、决定 GetDpiForSystem
是否回退到 96。窗口过程的参数块以前总填不感知。用同一份 hidpi.c 加参数 3，强制两倍，台子没开，
无显示器时底座回退到 1024×768 点。改前、改后各一行。

```
HiDpi/3_view0	ctx=4 win=1 proc=1 sys=96 dpi=96 mon=96,96 screen=1024,1024 mode=1024,96 caps=96,96,1024,1024 rect=100,120,500,420 client=400,300 pt=103,125 map=103,125
HiDpi/3_view0	ctx=4 win=4 proc=4 sys=192 dpi=192 mon=192,192 screen=2048,2048 mode=2048,192 caps=192,192,2048,2048 rect=100,120,500,420 client=400,300 pt=103,125 map=103,125
```

给真 Windows 的题在 tools/nt-answers/hidpi.c。分别编不带清单、只写旧项、同时写两项的版本。
每次不带参数跑，七个进程各问一种次序。ctx、win 和 proc 的 1～5 依次是不感知、系统、
每显示器、每显示器第二版和不感知加 GDI 缩放，0 表示没认出。请保留调用返回值和错误码，
尤其是窗口已经建过再声明、清单和函数不一致、切线程后问另一个上下文的窗口这几组。
以下列出 mingw-w64 的资源和链接规则。本次放在工作目录的 Makefile 里，以 `nice make -j 4` 编。

```sh
x86_64-w64-mingw32-gcc hidpi.c -o plain.exe -luser32 -lgdi32 -lshcore
x86_64-w64-mingw32-windres hidpi.manifest.rc -O coff -o both.o
x86_64-w64-mingw32-gcc hidpi.c both.o -o both.exe -luser32 -lgdi32 -lshcore
x86_64-w64-mingw32-windres -DOLD_ONLY hidpi.manifest.rc -O coff -o old.o
x86_64-w64-mingw32-gcc hidpi.c old.o -o old.exe -luser32 -lgdi32 -lshcore
```

## ② 台子逐点核对

文档「CreateFontW」的 9 磅字用 LOGPIXELSY 算。tools/dpi-probe/grid.c 画 65×31 的黑白棋盘和小字，
工具 grid.py 从台子 BMP 逐点对棋盘，再把文字区域的每个 BGR 三字节与程序 GetPixel 读回的 COLORREF 比，
包括抗锯齿的灰色。台子送 (171,159)，检查 WM_MOUSEMOVE、GetCursorPos、WindowFromPoint。
先把 grid.c 链上 user32、gdi32、imm32。在独用的 KEAINIE_HOME 下跑
`python3 -I tools/dpi-probe/grid.py <底座> <ntdll.dll> <grid.exe>`，另给 KEAINIE_BASE_RT。
与窗口题共用同一个家时有一次 hit=0，另一扇窗口也可能盖在测试点上。隔开后结果如下，依次是一倍感知、两倍不感知、两倍感知。

```
caption=22 menu=19 font=-12
paint dpi=96 size=180x90 font=-12
move screen=171,159 client=71,39 hit=1
1920x1080 格子 2015/2015，字迹 333 像素
caption=22 menu=19 font=-12
paint dpi=96 size=180x90 font=-12
move screen=171,159 client=71,39 hit=1
1920x1080 格子 2015/2015，字迹 333 像素
caption=44 menu=38 font=-24
paint dpi=192 size=360x180 font=-24
move screen=171,159 client=71,39 hit=1
3840x2160 格子 2015/2015，字迹 982 像素
```

台子读的是底座合成的画面，没经过 AppKit。CALayer 的点数、光标热点、菜单和子窗口系统按钮，
以及快速拖动时屏幕上是否有一帧变糊，都还要看真窗口。

## ③ 交换链、子窗口和遮罩

苹果「CAMetalLayer.drawableSize」用像素，「CALayer.contentsScale」把点换成像素。
DXMT 创建层时按客户区给初值，后面由程序指定的纹理大小照旧。Vulkan 在建交换链时用请求的尺寸。
苹果 OpenGL 和 Mesa 原来都从客户区取得像素数，交帧时照画面大小设目标，这里只换视图和遮罩的点数。
检查半点边界和一倍的原值，运行 base-host 的 cocoa:: 单测，摘录如下。

```
test cocoa::panel::tests::clipping_keeps_odd_edges ... ok
test cocoa::tests::metal_drawables_use_window_pixels ... ok
test cocoa::offscreen::tests::a_layer_without_a_window_is_drawn_and_read_back ... ok
test result: FAILED. 14 passed; 2 failed; 0 ignored; 0 measured; 641 filtered out; finished in 0.16s
```

失败的两项是 cocoa::pasteboard 的 other_programs_hear_what_is_said（notifyd 一直在）和
what_is_written_is_read_back（AppKit 装得上），没动这两处。离屏测试可以在没有设备时跳过，
以上不能说明 GPU 真的呈现过。还要在真窗口看 DXMT 小分辨率拉伸、两条 OpenGL、Vulkan 重建、
子视图遮挡和全屏帧率，特别是一倍画面的程序有没有多画。

## ④ 两个进程互看

「GetWindowRect」「WindowFromPoint」「ClientToScreen」「MapWindowPoints」用调用者的单位。
共享表一格的低半记上下文，高半记窗口表倍数。读取副本才换算，命中也用这份。
「MulDiv」的取整用在有负坐标的边上。屏幕读回先取整块源像素，只在两个程序倍数不同时，
按桌面原点对齐取样。这是底座的合成办法，缩小时的滤镜没和真 Windows 比过。

```
test window::tests::foreign_rect_and_hit_use_the_readers_scale ... ok
test result: ok. 966 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.15s
test calls::paint::layered::tests::mixed_scale_capture_uses_screen_origin ... ok
```

这是两张窗口表共用一块内存的测试和截取半个点的测试。跨进程 MoveWindow、SetWindowPos、
鼠标、WM_MOVE、WM_SIZE、WM_NCHITTEST 和 WM_CONTEXTMENU 的坐标在交给接收方前换算。
还没有拿两个真进程逐项核对，其余带指针的消息结构也没逐项换。
SetParent 能把调用交给子窗口所属的进程，在那里换到本进程的父窗口或桌面。
父子分属两个进程时，窗口表还要求父窗口本地可查，画面也没法嵌过去。
微软「SetParent」另有跨感知时重置进程感知的规定，未做。

## ⑤ 切线程

文档「SetThreadDpiAwarenessContext」规定进窗口过程时换成窗口创建时的感知，出来恢复。
对接 Wine 的 ntuser_thread_info.dpi_context，跟 default_imc 一样在 TEB 里。
一倍查坐标时不必读 TEB。两倍才看调用线程的覆盖，没设时用进程的。
「GetDpiForWindow」和「LogicalToPhysicalPointForPerMonitorDPI」看目标窗口。
「EnumDisplaySettingsW」的分辨率始终是物理像素。单单切线程不改变已有窗口的有效 DPI。
本节的记录在固定主屏模型下取得。不同倍数之间的移动和建议矩形见⑨。

hidpi.c 的 view0 是建完窗口，view1～5 是切换后看原窗口，view6～10 是切换后另开一扇再切回去看。
底座强制两倍，以下是旧清单、两项都有的清单、不带清单先调第三种入口、以及普通进程的点换算和显式 DPI。
ctx、win、proc 分别是调用线程、目标窗口、进窗口过程时所见的上下文。
screen 依次是系统指标、显示器右边界，caps 依次是 LOGPIXELSX、LOGPIXELSY、HORZRES、DESKTOPHORZRES。

```
HiDpi/0_start	ctx=2
HiDpi/0_start	ctx=4
HiDpi/3_view0	ctx=4 win=4 proc=4 sys=192 dpi=192 mon=192,192 screen=2048,2048 mode=2048,192 caps=192,192,2048,2048 rect=100,120,500,420 client=400,300 pt=103,125 map=103,125
HiDpi/3_view1	ctx=1 win=4 proc=4 sys=96 dpi=192 mon=96,96 screen=1024,1024 mode=2048,96 caps=96,96,1024,2048 rect=50,60,250,210 client=200,150 pt=53,65 map=53,65
HiDpi/3_view6	ctx=4 win=1 proc=1 sys=192 dpi=96 mon=192,192 screen=2048,2048 mode=2048,192 caps=192,192,2048,2048 rect=200,240,1000,840 client=800,600 pt=203,245 map=203,245
HiDpi/3_changes	0
HiDpi/0_ctx1	old=1 aware=0 dpi=96 toPhysical=1,220,260 toLogical=1,110,130
HiDpi/0_view2	ctx=2 win=1 proc=1 sys=192 dpi=96 mon=192,192 screen=2048,2048 mode=2048,192 caps=192,192,2048,2048 rect=200,240,1000,840 client=800,600 pt=203,245 map=203,245
HiDpi/0_view7	ctx=1 win=2 proc=2 sys=96 dpi=192 mon=96,96 screen=1024,1024 mode=2048,96 caps=96,96,1024,2048 rect=50,60,250,210 client=200,150 pt=53,65 map=53,65
HiDpi/0_set3	api=3 ret=00000001 error=57005 ctx=4
HiDpi/6_set0	api=3 ret=00000001 error=57005 ctx=4
HiDpi/for96	frame=4 cap=23 menu=20 rect=1,-8,-51,408,308 spi=1,22,19,-12
HiDpi/for120	frame=4 cap=29 menu=25 rect=1,-9,-63,409,309 spi=1,28,24,-15
HiDpi/for144	frame=5 cap=34 menu=30 rect=1,-11,-75,411,311 spi=1,33,29,-18
HiDpi/for168	frame=5 cap=40 menu=34 rect=1,-12,-86,412,312 spi=1,39,33,-21
HiDpi/for192	frame=5 cap=45 menu=39 rect=1,-13,-97,413,313 spi=1,44,38,-24
21 组入口，18 组 × 11 次核对，另 3 组晚声明只记录，WM_DPICHANGED 共 0 次
32 位和 64 位次序 3 全部相同
```

这是对底座预期的自检。64 位三份各跑 0～6，32 位单跑不带清单的 3。
不带清单的 4～6 在窗口还在时声明，底座目前也接受，旧窗口记的上下文没变，但窗口表的单位变了，
已有窗口会有位置、画面不对的风险。请用真 Windows 的 set0 和 set3 对比。
另外请核对 120、168 的取整，三个入口重复声明后的返回值和错误码，切线程后
GetDpiForMonitor、GetDeviceCaps 哪些跟着变，以及无效窗口、界外点的换算规则。
96 DPI 单屏没法区分两倍屏的取整或测跨屏 DPI 变化。

第一轮同一进程里切感知再建窗，传给程序的创建结构保留原单位，窗口表用进程单位。
同进程多种感知混用，画面、输入队列、部分非客户区消息和嵌套子控件还没做到各窗口独立，
一倍进程里的两倍窗口会丢半点。不能据此判断混合模式程序的每个控件都清楚。

## 一倍回归

改前保留同一克隆编的 release 程序和旁边的库。改后跑相同的题和环境，底座无窗口、
一台显示器、en-US，强制一倍。整卷分别用 compare.awk 计分，diff.py 跟两份真机答案比。
先贴 64 位，再贴 32 位，下面的分数改前改后相同。

```
题	3905 / 3948
分数	148 / 164
新对 0 道，新错 0 道
题	2496 / 2542
分数	79 / 96
新对 0 道，新错 0 道
```

从 small.txt 挑出窗口、菜单、滚动、分层、位图、字体和重画相关的 28 份，逐个编译运行，按原表数相同行。
改前改后逐份对分数，diff 没有输出。共 3233 行，低于原表的只有 32 位 ansilayer，改前也少一行。
这些题共用一份预热目录，各自有独立工作目录。未跑含联网等项目的全部小题。
整卷、分段窗口题用的是补标题栏命中和跨进程 WM_SIZE 之前的版本，补完又跑了窗口集成测试和台子。小题在这期间跑完，最后两次改查矩形的读法后没有重新跑三份大卷或小题。

```
ansilayer-i686 288 289 0
28 3233
```

窗口题整份跑的改前版本停在超时处。为多看到后半段，改前改后都另用 first、rest、last 三段并行，
各用各的家。first、last 都退出 0，rest 都在 watch_rename_over_open 之后等到题目自己的 240 秒上限。
以下依次是改前、改后和逐题比较。

```
rest 没跑完（退出码 238），停在 Window/watchdog
3556 / 5025（没答 1052 道）
rest 没跑完（退出码 238），停在 Window/watchdog
3555 / 5025（没答 1052 道）
新对 0 道，新错 1 道
  新错 Window/ba_hold_away
    真的 00a1(7) 0112(f087) v1:0 v1:0 0215 v8:0 pos=30,30
    以前 00a1(7) 0112(f087) v1:0 v1:0 0215 v8:0 pos=30,30
    现在 00a1(7) 0112(f087) v1:0 0215 v8:0 pos=30,30
```

w_bars.h 这一题按住滚动条下箭头，离开 700 毫秒，回来 40 毫秒后松手。
保留原题建窗和这五个动作，单独在同一窗口连做六遍。改前和改后各自 sort、uniq -c 的结果一样。
两版都能复现这次少掉的一条消息，还不能说整份没有退步。

```
   1 Window/ba_hold_away	00a1(7) 0112(f087) v1:0 0215 v8:0 pos=30,30
   5 Window/ba_hold_away	00a1(7) 0112(f087) v1:0 v1:0 0215 v8:0 pos=30,30
```

## 耗时

同一台机器，x86_64 release，无窗口一倍。小程序不带参数直接退出。
带参数开一扇隐藏的 STATIC 弹窗，用 QueryPerformanceCounter 分别计 20 万次
GetWindowRect、GetSystemMetrics(0)、SendMessageW(WM_NULL)，取每次纳秒数。
旧版、新版轮换先后。第一批 10 对，前 4 对另用空的 KEAINIE_HOME 量首次初始化。
第二批 16 对只量已有环境。启动从宿主起进程量到退出，含 Rosetta，不清系统缓存。
下面每行是中位数，依次为新家毫秒（第二批 0 表示没测）、已有家毫秒、三个调用的纳秒。

第一次做完线程换算，第二批查矩形从 158.655 到 166.47。随后把窗口表的两个矩形直接交给查询方，
同进程不用拼整张牌或进入可写路径，跨进程仍从原牌换一次。先贴这次调整以前的两批。

```
median old 2332.311 216.783 156.15 54.12 529.34
median new 2378.413 142.871 165.27 54.575 525.75
median old 0.0 175.788 158.655 54.035 501.895
median new 0.0 192.226 166.47 54.98 517.485
```

只改窗口表读法，再测还有差距，第二批查矩形每次仍多 8.49 纳秒。

```
median old 1882.926 131.607 149.2 50.68 477.135
median new 1768.181 127.362 159.915 48.275 481.87
median old 0.0 131.695 150.565 50.71 477.905
median new 0.0 130.992 159.055 48.14 483.21
```

最后把两种查矩形的调用放到 NtUserCallHwndParam 入口，直接读 Wine 的 get_window_rects_params
里 user32 用当前线程上下文填的 DPI。给 96 按一倍，给每显示器感知的 0 则按物理桌面查。
这样省去再读一次线程信息，ClientToScreen 和 MapWindowPoints 没带这个参数，仍要看线程。

最后两批的中位数及首次初始化的四对原始记录如下。

```
median old 1760.333 127.495 150.555 50.815 468.845
median new 1888.206 128.202 153.89 50.105 479.55
median old 0.0 135.512 150.735 50.21 473.84
median new 0.0 132.576 154.745 51.465 485.18
old 6306.488 137.918 149.57 50.15 471.29
new 3347.719 123.76 153.58 49.19 476.11
new 1692.146 122.372 156.22 52.74 485.55
old 1721.002 122.612 151.34 49.95 467.95
old 1726.832 125.997 149.2 50.87 480.53
new 1942.206 148.569 154.63 49.16 480.44
new 1834.206 122.674 150.56 50.37 470.22
old 1793.834 122.839 150.63 52.21 464.46
```

第二批已有环境启动 135.512 → 132.576 毫秒。查矩形 150.735 → 154.745 纳秒，
系统指标 50.21 → 51.465 纳秒，空消息 473.84 → 485.18 纳秒。
查矩形的差距缩到 4.01 纳秒，仍未达到耗时不增加。首次初始化中位数 1760.333 → 1888.206 毫秒，
四次里两版各有一次超过 3 秒，前后几批方向也不一致，不能断言冷启动不受影响。
真窗口首次查询还可能提前加载 AppKit，这个开销无窗口测不出来。
计时用的 cost.c、bench.py 和 warm.py 留在本地 target-cx/hidpi，未把编译产物加入源码。

## 检查范围和受限的地方

本机 ARM 和 x86_64 的 clippy --all-targets -- -D warnings 都通过。
第一次 ARM 检查发现 Vulkan 用到的 swap_size 只在 x86_64 编，去掉了这条限制。
格式检查和 git diff --check 通过。下面按 base-nt、base-pe、x86_64 宿主选测、
window_calls、windows 的顺序贴结果。宿主选测含显示器、窗口牌跨进程调用的分派、画图、
面板、图层、离屏帧和 Wine 参数。第③步另跑的剪贴板两项失败见上文。

```
test result: ok. 966 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.71s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 39 passed; 0 failed; 0 ignored; 0 measured; 619 filtered out; finished in 0.25s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.06s
test result: ok. 47 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 27.50s
```

限于本目录、无窗口、无声、不能联网，没有运行会查外部运行时、桌面服务等的整套
scripts/check.sh、check-base.sh 和全部宿主测试。命令用 nice，构建限 4 个任务，
关增量、dev/test 调试信息，目标目录 target-cx。沙盒报了以下错误。

```
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
fatal: Unable to create '.git/index.lock': Operation not permitted
```

nice 自己继续执行了编译器，不能保证降了优先级。跨进程句柄转交没有验证。
第一步暂存就被拦下，没有提交、提权或改动远端。五步在工作树中，
本地 target-cx/hidpi/01.patch 到 05.patch 为各步的增量，按顺序审阅。
这个目录也有实测输出，台子 BMP 在 `grid-home/grid-*/grid.bmp`，未把二进制放进源码。

## 还要看真窗口

- 在两倍主屏上去掉 `KEAINIE_BASE_SCALE`，从底座开原来报告模糊的程序，比较文字、菜单和图标。
  同时看一个没声明感知的程序，确认视觉大小没变。观察主屏倍数取得的时机和第一次打开的耗时。
- 在窗口四角点选，检查光标热点、标题栏按钮和子菜单的命中，拖动边框，看分层窗口和子窗口有没有错位、遮罩露边。
  移到一倍副屏，系统感知的仍按原倍数画，每显示器感知的应改用 96 DPI，拖回后恢复 192。
- 实机看 DXMT、两种 OpenGL 和 Vulkan 的分辨率切换、拖动和全屏，分别量感知和不感知程序的帧率。
  记录游戏请求的缓冲大小和 drawableSize，尤其要确认一倍游戏没有四倍的像素开销。
- 两个独立进程互查矩形、坐标、命中、截图和鼠标消息。跨进程嵌入与混合线程画面的缺口见上面两节。

## ⑥ 混合感知，改前清点

微软「Mixed-Mode DPI Scaling and DPI-aware APIs」「SetThreadDpiAwarenessContext」规定进窗口过程切到窗口的感知，返回再恢复。
下表是动手前逐处查的 `process_scale()`，行号按改前。屏幕上跨窗口共用的点要能无损地交给两倍窗口，
所以先用后备像素记，交给线程或窗口时才换。没有窗口的进程默认值不能随切线程改写。

| 文件和行 | 该用谁的 |
|---|---|
| host/display.rs 33、66 | 无窗口默认用进程。问显示器用调用线程，布置窗口用目标窗口 |
| nt/menubar.rs 20、23、26、75 | 菜单栏行高、两侧、图标和间隔都用窗口 |
| nt/menulook.rs 55、56，nt/menu.rs 203 | 菜单字、格子和弹出布局用菜单窗口 |
| nt/window.rs 1002、1060、1107、1179 | 共享牌写窗口原值，读矩形用调用线程，命中把点和候选窗口放在同一单位 |
| host/calls/menu.rs 659 | 菜单命中用窗口 |
| host/cocoa.rs 287 | 窗框、视图、遮罩、图层和热点用窗口。全局指针在屏幕点与后备像素之间换 |
| host/calls.rs 3719 | 无窗口默认用进程，有窗口的工作区用窗口 |
| host/calls.rs 4578、6288 | 创建、移动从调用线程到目标窗口，父子关系确定后再算 |
| host/calls.rs 6295、6301 | 写入由调用线程到全局指针，读回给调用线程 |
| host/calls.rs 7997 | WM_MOVE、WM_SIZE 直接用窗口 |
| host/calls/paint/layered.rs 343 | 画面源用窗口，屏幕读回用目标 DC |
| host/calls/track.rs 1117、1237 | 弹出菜单窗口 |
| host/calls/paint/frame.rs 84、153，nt/window/edges.rs 50、86 | 画边框、图标和命中都用窗口 |
| host/calls/monitor.rs 140，nt/metrics.rs 35 | 设置进程默认值、取进程默认 DPI，保留进程 |
| host/progman.rs 51 | 桌面没有应用窗口，保留进程默认 |

## ⑦ 同一进程里每扇窗口各有一幅画面

「High DPI Desktop Application Development on Windows」「Mixed-Mode DPI Scaling and DPI-aware APIs」
把两种单位分开。窗口过程收到的 WINDOWPOS、NCCALCSIZE 和画面都跟这扇窗口，跨感知查询才按调用线程换。
旧程序不声明，创建窗口的线程切到每显示器第二版，照来题 th.c 在两倍下移动同一扇窗口。
下面每组三行依次是 WM_WINDOWPOSCHANGED、同一时刻查询的结果和 BeginPaint。第一组是改前，第二组是改后。

```text
  in 047	thread=2 dpi=192 win=300,200,1100,700 pos=150,100,400,250
moved	thread=2 win=300,200,1100,700 client=800,500 pt=310,210 place=150,100,550,350 wdpi=192 sys=192 screen=2048,1536 mode=2048,1536 caps=192,2048,2048 clip=400,250
  paint	rc=0,0,400,250
  in 047	thread=2 dpi=192 win=300,200,1100,700 pos=300,200,800,500
moved	thread=2 win=300,200,1100,700 client=800,500 pt=310,210 place=300,200,1100,700 wdpi=192 sys=192 screen=2048,1536 mode=2048,1536 caps=192,2048,2048 clip=800,500
  paint	rc=0,0,800,500
```

表里保留窗口的像素，801×501 的末行末列可以单独写。移动、还原、滚动、更新和形状先从调用者换到窗口。
进入窗口过程、重画和裁剪不再经过进程默认值。退回不感知线程后，同一个 800×500 窗口看起来应是 400×250。
输入队列保留后备像素，鼠标消息的 lParam 给目标窗口，MSG.pt 和 GetCursorPos 给取消息的线程。
菜单和窗口边框布局在本线程临时指定窗口单位，退出时恢复。图层取窗口的倍数，交换链主动给出的像素数原样保留。

「DPI_HOSTING_BEHAVIOR」「SetParent」规定了父窗口能不能托管另一种感知。建窗默认跟父窗口，
选择 MIXED 的父窗口允许不同感知。不同倍数的子窗口用自己的画面，画完把可见的脏区合到父画面。
「SetThreadDpiAwarenessContext」只改变之后的建窗和查询。没有显式覆盖的窗口还要认进程第一次成功的声明。
先在表里统一改上下文、矩形、形状和更新区，退出锁才重建画面、通知重画。

### 96 DPI 真 Windows 的答案

来题中 `api=1` 是 SetProcessDPIAware，`api=2` 是 SetProcessDpiAwareness，`api=3` 是 SetProcessDpiAwarenessContext。
差异中 4 次成功后留下 5 的是第一个入口。它和显式设为系统感知共用底层调用，
所以只在 user32 的旧入口保存、恢复错误码。失败的显式声明仍给 5。
`base/wine-patches/0300-user32-dpi-hosting.patch` 也把三个托管入口从占位实现接到底座。
本次用来题提供的 LGPL 构建树另编两种位数的 user32.dll、imm32.dll，放进工作目录的运行时副本。
只换 Rust 宿主、继续用原版 user32.dll，托管和旧入口错误码不会生效。

`tools/nt-answers/hidpi/windows-2025.tsv` 是来题真机输出去掉屏幕宽、显示器右边界、显示模式宽和两种设备宽。
保留 DPI、坐标、上下文、返回值和错误码。登记到 small.txt 后用不带清单的 hidpi.exe 不带参数跑七个子进程。
去掉行尾 CR，逐字比较，包括字段顺序。摘录如下。

```text
HiDpi/2_set0	api=2 ret=00000000 error=57005 ctx=3
HiDpi/2_set2	api=1 ret=00000001 error=57005 ctx=3
HiDpi/4_view0	ctx=2 win=2 proc=2 sys=96 dpi=96 mon=96,96 mode=96 caps=96,96 rect=100,120,500,420 client=400,300 pt=103,125 map=103,125
HiDpi/5_view0	ctx=3 win=3 proc=3 sys=96 dpi=96 mon=96,96 mode=96 caps=96,96 rect=100,120,500,420 client=400,300 pt=103,125 map=103,125
HiDpi/6_view0	ctx=4 win=4 proc=4 sys=96 dpi=96 mon=96,96 mode=96 caps=96,96 rect=100,120,500,420 client=400,300 pt=103,125 map=103,125
```

```text
hidpi=0
150 hi-all.txt
diff=0
```

### 新题和台子

「GetDpiForWindow」「SetThreadDpiAwarenessContext」「DPI_HOSTING_BEHAVIOR」是两倍自检的依据。
`tools/nt-answers/th.c` 不带清单，三条线程分别切不感知、系统感知、每显示器第二版。
它们共用光标，轮流做，以免互相抢捕获。主线程一直保留早开的窗口。每扇窗口都在自己的感知和另一种感知下读。
还问 WM_SIZING 实际拖动后的矩形、菜单命中、插入符、提示和输入法。提示窗口外框与跟踪点的距离没有文档数字，
所以打印原始位置，只断言跟踪点移动 53、29 时窗口也移动这么多。
混合父子一边写颜色，另一边从放大后最后一个像素读回。最后才声明进程感知，查整扇窗口是否需要重画，
另留一扇明确切到不感知时建的窗口作对照。两倍 64 位原输出如下。

```text
Mixed/1_pos	dpi=96 pos=100,80,800,500 size=800,500 paint=800,500
Mixed/1_print	ok=1
Mixed/1_ime	composition=1,71,33 candidate=1,71,49
Mixed/1_tip	point=172,116 at=171,115 delta=53,29
Mixed/2_pos	dpi=192 pos=100,80,800,500 size=800,500 paint=800,500
Mixed/2_print	ok=1
Mixed/2_ime	composition=1,71,33 candidate=1,71,49
Mixed/2_tip	point=172,116 at=171,115 delta=53,29
Mixed/4_pos	dpi=192 pos=100,80,800,500 size=800,500 paint=800,500
Mixed/4_print	ok=1
Mixed/4_ime	composition=1,71,33 candidate=1,71,49
Mixed/4_tip	point=172,116 at=171,115 delta=53,29
Mixed/host0	dpi=192 client=320,240
Mixed/host1	dpi=96 client=320,240
Mixed/pixel	child=d54d0b parent=d54d0b pos=50,74
Mixed/end	checks=317 failed=0
```

按 64 位一倍、32 位一倍、64 位两倍、32 位两倍的次序，退出码均为 0。

```text
Mixed/end	checks=313 failed=0
Mixed/end	checks=313 failed=0
Mixed/end	checks=317 failed=0
Mixed/end	checks=317 failed=0
```

「Input Context」「ImmGetContext」「COMPOSITIONFORM」规定焦点窗口关联输入上下文，位置是客户区坐标。
第一次测试时 ImmGetCompositionWindow 读到 71、33，但台子问窗口却没有位置。
底座自己发 WM_IME_SETCONTEXT，借来的 imm32 可能还没把窗口记在默认输入上下文里。
0301 补丁核对焦点窗口用的是同一个输入上下文后才把它交给底座。
窗口存相对位置，台子 `ime` 加上当时的客户区原点，所以能单独查到 100+71、120+33。
台子以可见顶层窗口中最细的单位报告位置、接收鼠标和截图。四组都核对了输入法矩形，末行摘自混合组台子的 out。

```text
1 aware
caption=22 menu=19 font=-12
paint dpi=96 size=180x90 font=-12
move screen=171,159 client=71,39 hit=1
1920x1080 格子 2015/2015，字迹 333 像素
2 unaware
caption=22 menu=19 font=-12
paint dpi=96 size=180x90 font=-12
move screen=171,159 client=71,39 hit=1
1920x1080 格子 2015/2015，字迹 333 像素
2 aware
caption=44 menu=38 font=-24
paint dpi=192 size=360x180 font=-24
move screen=171,159 client=71,39 hit=1
3840x2160 格子 2015/2015，字迹 982 像素
2 mixed
caption=44 menu=38 font=-24
paint dpi=192 size=360x180 font=-24
move screen=171,159 client=71,39 hit=1
3840x2160 格子 2015/2015，字迹 982 像素
ime 171 153 172 154
```

「WM_PAINT」「GetUpdateRect」是重画题的依据。`tools/dpi-probe/pl.c` 每种状态各跑满一秒，超过九次就失败。
无参数、aware、mixed 分别是不声明、系统感知、只切建窗线程。显式加 gpu 才装载 D3D11。
两倍三组均为每秒 0 或 1 次，空重画 0。下面是 mixed 输出。

```text
dpi	192 screen=2048,1536
overlapped	paint=1 empty=0 msgs=1 win=100,100,700,500 client=574,329
popup-odd	paint=1 empty=0 msgs=1 win=611,321,1312,762 client=701,441
region	paint=0 empty=0 msgs=0 win=611,321,1312,762 client=701,441
moved	paint=0 empty=0 msgs=0 win=50,51,383,273 client=333,222
invalid	paint=1 empty=0 msgs=1 win=50,51,383,273 client=333,222
layered	paint=1 empty=0 msgs=1 win=611,321,1311,761 client=700,440
```

x86_64-apple-darwin 上跑了 base-nt 的库测试和 base-host 的 gdi、window_calls、windows，按顺序摘录。
base 工作区 fmt 检查、这两个包所有目标的 Clippy（-D warnings）通过。
本轮没有跑会涉及外部依赖或桌面的整套 scripts/check.sh，也没跑整份 small.txt。

```text
test result: ok. 968 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.23s
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.07s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.06s
test result: ok. 48 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 27.94s
```

## ⑧ 同一台机器的耗时

按 ADR 0205，用 `tools/base-bench/compare.py` 让改前和改后的 x86_64 release 交替跑同一份 bench.exe，
两边用相同的运行时副本，输出各有自己的家。用 `KEAINIE_BENCH_DPI=1` 选三个调用，
第二组另设 `KEAINIE_BENCH_MIXED=1` 只切建窗线程。窗口是隐藏的 STATIC，启动计时不建窗。
默认基准仍跑原来的整套。每个调用的数是纳秒，中位数后面是最小和最大。

一倍时不用读 TEB，查询矩形只读输出地址，查表只取指定的那个矩形。
发消息时一次查表拿到窗口过程、所属线程和感知，少进一回锁。
只改地址读取时第一批一倍中位数是 GetWindowRect 157 → 157，空消息 507 → 493。
只取所问的矩形后是 157 → 148、508 → 487。加上输入法位置后再跑七轮，最终一倍输出如下。

```text
调用	改以前（纳秒）	改以后（纳秒）	以后 ÷ 以前
GetWindowRect	167（158～189）	151（148～158）	0.90
GetSystemMetrics	58（56～112）	53（53～61）	0.92
SendMessageW_null	506（499～536）	486（467～592）	0.96
冷启动到退出（毫秒）	98（86～144）	97（84～149）	0.98
整套跑的次数	失败 0 / 共 7	失败 0 / 共 7	-
冷启动的次数	失败 0 / 共 7	失败 0 / 共 7	-
```

这批一倍比本轮改前分别少 16、5、20 纳秒。上回第一批高清支持之前的数字是 150.735、50.21、473.84，
计时程序和批次不同，不能说三个绝对值都已回到当时。尤其空消息仍高于当时的中位数。

两倍混合模式。加输入法位置前的七轮为 115 → 110、81 → 74、445 → 435。
最终版本第一批七轮的空消息从 446 到 1440 纳秒都有，另跑十一轮复核。保留第一批结果。

```text
调用	改以前（纳秒）	改以后（纳秒）	以后 ÷ 以前
GetWindowRect	155（122～254）	114（112～230）	0.73
GetSystemMetrics	89（83～244）	83（79～222）	0.93
SendMessageW_null	504（446～1440）	532（426～1394）	1.06
冷启动到退出（毫秒）	104（90～128）	116（91～143）	1.11
整套跑的次数	失败 0 / 共 7	失败 0 / 共 7	-
冷启动的次数	失败 0 / 共 7	失败 0 / 共 7	-
```

同一份最终构建，复测十一轮。

```text
调用	改以前（纳秒）	改以后（纳秒）	以后 ÷ 以前
GetWindowRect	123（116～147）	116（112～138）	0.94
GetSystemMetrics	86（83～127）	82（79～112）	0.95
SendMessageW_null	474（456～997）	463（422～762）	0.98
冷启动到退出（毫秒）	104（88～113）	106（90～124）	1.02
整套跑的次数	失败 0 / 共 11	失败 0 / 共 11	-
冷启动的次数	失败 0 / 共 11	失败 0 / 共 11	-
```

两倍复测的查矩形、系统指标、空消息分别少 7、4、11 纳秒。空消息两批方向不一致，不能断言加速。
冷启动也有波动。这些是窗口调用耗时，不能代替图形帧率或原程序的空闲 CPU。

### 复跑

以下在仓库根目录执行。运行时目录要有带 0300 的 user32 和带 0301 的 imm32，两者都要 32 位和 64 位，复用本次构建时是 `target-cx/mixed/rt`。
`tools/dpi-probe/Makefile` 只编探针。所有测试用临时家，别与桌面程序共用。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx"
nice cargo build --manifest-path base/Cargo.toml -j 4 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base --release
nice make -j 4 -f tools/dpi-probe/Makefile all gpu
B="$CARGO_TARGET_DIR/x86_64-apple-darwin/release/keainie-base"
P="$CARGO_TARGET_DIR/dpi-probe"
export KEAINIE_BASE_RT="$CARGO_TARGET_DIR/mixed/rt"
NT="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/mixed-check.XXXXXX")"
export KEAINIE_BASE_HEADLESS=1
KEAINIE_BASE_SCALE=1 "$B" --ntdll-start "$NT" "$P/hi.exe" > "$KEAINIE_HOME/hi.txt"
tr -d '\r' < "$KEAINIE_HOME/hi.txt" | diff -u tools/nt-answers/hidpi/windows-2025.tsv -
for s in 1 2
do
    KEAINIE_BASE_SCALE=$s "$B" --ntdll-start "$NT" "$P/th.exe" "$s"
    KEAINIE_BASE_SCALE=$s "$B" --ntdll-start "$NT" "$P/th32.exe" "$s"
done
KEAINIE_BASE_SCALE=2 "$B" --ntdll-start "$NT" "$P/pl.exe" mixed
python3 -I -B tools/dpi-probe/grid.py "$B" "$NT" "$P/grid.exe"
```

### 还要问真机的

- 96 DPI 的 Windows 上在独立桌面跑 `th.exe 1`、`th32.exe 1`，会挪光标，最后恢复。
  请带回完整输出，特别是默认托管时子窗口的感知、跨感知 SetParent、显式不感知的旧窗口和进程晚声明。
  当前的真机答案只有 hidpi.c。没有把两倍自检或新题的底座输出当 Windows 答案。
- 换主屏、改分辨率、拔屏已接入。实机拖动和跨缝的细节还要看⑨的双屏题。
  单屏切线程没有送这组消息，不能据此推断跨屏行为。
- 拖动和鼠标命中用后备像素。按分工未改 file_drop.rs、cocoa/paste.rs、mac_input/command.rs。
  文件拖放还需要在接收方选定以后把 Files.at 换到接收窗口的单位，再和 client 比较并填写 DROPFILES。
  两倍屏拖到不感知窗口时这段仍可能偏移。跨进程嵌入和真机跨进程句柄转交也没有验证。
- 「ImmSetCompositionWindow」「ImmSetCandidateWindow」可以核对应用给的客户区位置。
  普通窗口还没接入 Mac 原生输入法，候选框实际落点要随那一项验。光标热点、菜单和提示也要真屏看。
- 同一窗口自己的 DC、BitBlt、PrintWindow、分层窗口都在题里。还需要两倍真机问跨感知拿 DC 后
  对每个图元的虚拟化、窗口坐标为奇数时负边界的取整，以及进程晚声明时已有交换链如何换缓冲。
  这一轮只测了窗口画面，没有让已创建的 GPU 缓冲经历晚声明。

下面是给真显卡的命令，沿用上面的 B、NT、P 和临时家。只供用户在有桌面的 Mac 上运行，本次没有开窗口。
DXGI 看建链和 ResizeBuffers 后 `back` 和 `client` 是否同为 700×440、640×400，另看每段一秒的重画数。
OpenGL 看四角、帧数和最小化后的还原。Vulkan 比较 surface 和 client，并读回三角形。需要对应驱动和组件。

```sh
(
    unset KEAINIE_BASE_HEADLESS
    export KEAINIE_BASE_SCALE=2
    "$B" --ntdll-start "$NT" "$P/pl.exe" mixed gpu
    KEAINIE_BASE_GL=apple "$B" --ntdll-start "$NT" "$P/gl.exe" 3 mixed
    KEAINIE_BASE_GL=mesa "$B" --ntdll-start "$NT" "$P/gl.exe" 3 mixed
    "$B" --ntdll-start "$NT" "$P/vk.exe" hold mixed
)
```

原程序另用自己的合法安装和测试环境，分别强制一倍、两倍，记录首次出界面的时间、空闲 CPU 和文字清晰度。
这里没跑原程序。来题的小窗口在改前也只重画过一次，不能凭这个判断原程序空转已经消失。

### 本轮沙盒记录

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

nice 仍然启动了命令，不能确认已降低优先级。没有尝试打开跨进程句柄转交权限。
本轮开始和复测后 target-cx 的 du -sk 从 4344684 到 5651488，增加约 1.25 GiB。这是当时的测量，默认开关以后来提交的 7ab72a42 为准。

本轮暂存时沙盒拒绝创建索引锁。按约定停在这一步，未提权、未提交。修改和新增文件都在工作树内。

```text
fatal: Unable to create '.git/index.lock': Operation not permitted
```

## ⑨ 一倍和两倍屏之间拖动

[ADR 0339](../adr/0339-per-monitor-dpi.md) 列了微软和苹果的公开依据。主屏 1000×800 点，右屏 800×600 点。
程序按每屏像素看，右屏占 x 从 1000 到 2599。用 `KEAINIE_BASE_TEST_DISPLAYS=1,2` 只在无窗口模式代替 CoreGraphics。
改前同一题只列出一台，第一次检查第二台就失败。后来把测试点移到右屏远端，窗口 DC 枚举失败，修正原点后交集覆盖整个客户区。

在⑧的环境下接着跑。新题不用感知清单，题自己设置进程和线程的感知。台子的画点题只由脚本带参数运行。

```sh
nice make -j 4 -f tools/dpi-probe/Makefile screens
python3 -I -B tools/dpi-probe/screens.py "$B" "$NT" "$P/screens.exe" "$P/pixels.exe"
python3 -I -B tools/dpi-probe/screens.py "$B" "$NT" "$P/screens32.exe"
```

[双屏题](../../tools/nt-answers/dpiscreens.c) 用隐藏窗口，32 位和 64 位的 60 行相同。
不感知和系统感知的线程所建窗口没有跨屏 DPI 消息。V1 只给顶层，V2 还问大小，子窗口、孙窗口各收两次通知。
下面是底座的 V2 输出，P、C、G 依次是父、子、孙。隐藏窗口没有可见裁剪区。第二趟让程序指定 222×144。

```text
view=4 monitor=0 dpi=96,96 rect=0,0,1000,800 info=1
view=4 monitor=1 dpi=192,192 rect=1000,0,2600,1200 info=1
dest=0 match=1 dpi=96 rect=100,100 size=120,80 clip=0,0 pt=107,109 popup=107,109,96
  P 2e4 wp=c0 dpi=96,96,96 pending=120,80
  G 2e2 wp=0 dpi=96,96,96 lp=0
  C 2e2 wp=0 dpi=96,96,96 lp=0
  P 2e0 wp=c000c0 dpi=192,192,192 offer=1100,100,1340,260
  C 2e3 wp=0 dpi=192,192,192 lp=0
  G 2e3 wp=0 dpi=192,192,192 lp=0
dest=1 match=1 dpi=192 rect=1100,100 size=240,160 clip=0,0 pt=1107,109 popup=1107,109,192
  P 2e0 wp=c000c0 dpi=192,192,192 offer=1100,100,1322,244
  C 2e3 wp=0 dpi=192,192,192 lp=0
  G 2e3 wp=0 dpi=192,192,192 lp=0
dest=1 match=1 dpi=192 rect=1100,100 size=222,144 clip=0,0 pt=1107,109 popup=1107,109,192
```

[画点题](../../tools/dpi-probe/screens.c) 在台子里开可见窗口，Mac 上没有窗口。
客户区和桌面 DC 读同一个点，再让台子按下、拖过接缝、松开、拖回来。系统感知的窗口在两倍屏上仍报 96，一点占四个像素。
边界题分别在宽 120 和 240 的窗口过半前后取样。最后依次交换倍数、加宽主屏、拔掉窗口所在的副屏、恢复原布局。

```text
clip=120,80 matches=1
dpi=96 pt=117,119 mouse=117,119 hit=1 local=21160b screen=21160b
clip=240,160 matches=1
dpi=192 pt=1117,119 mouse=1117,119 hit=1 local=21160b screen=21160b
clip=240,160 matches=1
dpi=192 pt=2317,119 mouse=2317,119 hit=1 local=21160b screen=21160b
clip=120,80 matches=1
dpi=96 pt=117,119 mouse=117,119 hit=1 local=21160b screen=21160b
left down 117 119
move 1134 238
left up 1134 238
drag dpi=192 x=1100 client=34,38
left down 1134 238
move 117 119
left up 117 119
drag dpi=96 x=100 client=17,19
system dpi=96 pixels=4
edge x=939 dpi=96
edge x=942 dpi=192
edge x=882 dpi=192
edge x=879 dpi=96
screens 2,1
change=1 width=2000 dpi=192 x=200
screens wide
change=2 width=2400 dpi=96 x=2800
screens 2
change=3 width=2400 dpi=192 x=0
screens 1,2
change=4 width=1000 dpi=96 x=0
```

一倍回归用 `cx-things/rt` 时，四行旧入口错误码都是 5，格子题在 `ime` 处收到「不认识」。
换成⑧注明的 `target-cx/mixed/rt` 后，hidpi.c 和 Windows 2025 的答案无差异。格子题四组都通过，摘录如下。

```text
1920x1080 格子 2015/2015，字迹 333 像素
1920x1080 格子 2015/2015，字迹 333 像素
3840x2160 格子 2015/2015，字迹 982 像素
3840x2160 格子 2015/2015，字迹 982 像素
```

### 等答案和真机检查

- 在一台 Windows 机器上接两块缩放率不同的屏，选扩展桌面，运行 dpiscreens.c，最好主屏在左，分别编 32 和 64 位。
  链接 `-luser32 -lshcore -lgdi32`。无参数，不显示窗口，不动鼠标。带回两屏的排列、缩放率和完整输出。
  要比对的是刚好平分时的归属、建议位置和取整、询问大小的时机、各层回调当场读到的 DPI、进程和线程声明不同时的显示器视图。
- Mac 接一倍和两倍屏，扩展桌面，取消强制倍数、单屏、指定副屏和台子设置。用有窗口的底座跑会采纳建议矩形的每屏感知程序。
  慢慢拖到大半越界再拖回，查看字体、菜单、客户区四角和光标落点。对照系统感知程序，观察大小是否保持。
  再切主屏、换分辨率、拔掉外屏，查看窗口能否找回。这里没开真窗口，没测 GPU 呈现或帧率。

### 普通桌面的开销

从本轮开始时的 2e6e6767 和改后的源码分别构建 x86_64 release，两个底座各用自己的家，同用 `cx-things/rt`。
用同一份 [base-bench](../../tools/base-bench/bench.c) 的 `mixed`，切到每显示器 V2 线程，在固定倍数桌面查隐藏窗口、主屏宽度和发空消息。
每种倍数先各热一次，随后两版交替换顺序。初版 11 轮一倍查屏宽从 52.4 到 56.0 纳秒，两倍从 76.6 到 82.0。
把配置是否变化和输入单位合在一次读取里，固定桌面复用屏幕缓存。第二批查矩形还多 2～3 纳秒。
最后把不同倍数的矩形读取分开，窗口表直接命中时只查一次格子，段不连续时再找。下面是最终对照。
每行依次为倍数、调用、版本、轮数、中位数、最小和最大，单位为每次调用的纳秒。

```text
1 GetWindowRect old 13 102.9 101.8 104.8
1 GetSystemMetrics old 13 51.6 50.9 55.7
1 SendMessageW_null old 13 432.8 426.2 453.0
1 GetWindowRect new 13 100.9 100.3 110.1
1 GetSystemMetrics new 13 49.6 49.1 55.1
1 SendMessageW_null new 13 417.5 410.3 449.7
2 GetWindowRect old 13 113.5 109.8 123.8
2 GetSystemMetrics old 13 78.6 76.4 81.5
2 SendMessageW_null old 13 440.0 428.3 552.9
2 GetWindowRect new 13 111.6 109.0 119.9
2 GetSystemMetrics new 13 76.1 73.7 128.6
2 SendMessageW_null new 13 425.6 411.9 441.8
```

六组中位数都没有增加。两倍查屏宽的最大值有一次到 128.6 纳秒。这些数字不包含切屏、拖动和 GPU 的开销。

### 检查和限制

`cargo fmt --all --check` 在 base 工作区通过。base-host 测 display 和混合读回，base-nt 跳过读系统字体和调用外部图像工具的两组。
没有跑会读目录外文件、另起构建和检查运行时的完整 scripts/check.sh。以下是本轮原始输出摘录。

```text
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 601 filtered out; finished in 0.00s
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 595 filtered out; finished in 0.00s
test result: ok. 960 passed; 0 failed; 0 ignored; 0 measured; 26 filtered out; finished in 5.18s
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

每次构建都带 nice，沙盒不允许调优先级，命令本身仍继续执行。进程间放句柄也受限，没验证跨进程嵌入。未提权。
base-host、base-nt 的 `clippy --lib --tests -- -D warnings` 在本机和 x86_64-apple-darwin 目标都通过。
`du -sk target-cx` 从 7803276 到 8495096，增加约 676 MiB。没有改 Wine 源码，0355～0359 未占用。

本地 git add 退出 128，停在暂存这一步，没有提交。下行略去工作目录前缀。

```text
fatal: Unable to create '.git/index.lock': Operation not permitted
```

## ⑩ 只载入 user32 不查显示器

微软「GetDpiForSystem」「Setting the default DPI awareness for a process」和 [ADR 0331](../adr/0331-base-hidpi.md)。
未声明和明确声明不感知的调用方都看 96。以前 user32 的 SYSPARAMS_Init 在读清单以前就取系统 DPI，
连只用字符串函数的进程也会一路走到 CoreGraphics。补丁 0425 先读清单，构造系统感知上下文、
校验线程上下文、查矩形或回答感知线程的系统 DPI 时再取。系统感知、每屏感知的清单仍在声明时取倍数。
未声明的进程若在首次用屏幕之前换过屏，以第一次用到的主屏为准。只换宿主、没换 user32.dll 仍会早问。

GDI 表按借来的 gdi32 的 GetStockObject 约定，预放两倍字体，普通对象从第 24 格起。
第 9 格留给放大过的 OEM_FIXED_FONT。直接问第 9 号仍在 gdi32 入口答空（真 Windows 的 Window/stock_9）。

### 谁知道换了屏

[ADR 0339](../adr/0339-per-monitor-dpi.md) 规定开过窗口的进程保留系统 DPI，布局可更新。
各自的 AppKit 监听 NSApplicationDidChangeScreenParametersNotification，MacInput::Displays 让底座
重读布局、通知窗口。只剩命令行程序时没有可靠的监听者，不能拿共享表里的旧布局答新进程。
所以不共享这两项。新进程第一次需要时自己读，进程内用 OnceLock 发布完整桌面。
两个进程同时问各读各的，读到一半退出不会留下任何供别的进程读的字段。代价是每个进程第一次问屏宽仍要装库。

### 看守和实测

scripts/check-base.sh 的 cargo test 会跑两道题。startup_without_a_display_query 用无窗口台子代替显示器，
检查放 GDI 表、声明不感知后桌面仍未初始化。成对启动独立进程，模拟换主屏、改分辨率和拔屏，
再向各自的桌面发布新布局，核对系统 DPI 没变。没有共享发布者，不需要杀进程。
给 KEAINIE_BASE_RT 或 KEAINIE_BASE_PATCHED_NTDLL 时，loading_user32_keeps_the_empty_process_small
还会跑真正的 LoadLibraryW、GetDpiForSystem 和 GetSystemMetrics。静态测试宿主比拆开的少一份库。
旧运行时和带补丁的运行时各跑一次，摘录如下。

```text
  left: (663, true)
 right: (47, false)
test loading_user32_keeps_the_empty_process_small ... FAILED
test loading_user32_keeps_the_empty_process_small ... ok
test calls::monitor::tests::startup_without_a_display_query ... ok
```

本机 x86_64 release，两边都带 gdi2，使用同一个宿主和同一份运行时副本，换入同源编的两版 user32。
始终 KEAINIE_BASE_HEADLESS=1，另给 KEAINIE_BASE_TEST_DISPLAYS=auto 走自动倍数，未指定 KEAINIE_BASE_SCALE。
按 DYLD_PRINT_LIBRARIES=1 数标准错误中 dyld[ 开头的行。计时关掉打印，每次换 DLL 先跑一遍空程序，
不计重建注册表的时间。新旧轮换先后，取 11 对中位数。前五列是 w.c 的 0、h、w、u、m，从起进程到退出。
末列是另一个静态导入 user32 的小程序，从宿主起进程到收到 main 首句 WriteFile 写出的一个字节，含管道开销。单位毫秒。

```text
old dyld 48 48 48 664 664 664
new dyld 48 48 48 48 664 48
old median 125.483 126.857 134.702 149.012 155.278 142.829
new median 121.479 124.833 127.002 131.301 141.773 122.203
```

st.c 用自己的计数器量到子进程退出，每行两列是 `st 64 1`、`st 64 16` 的毫秒数，已经除以 64。
每批预热后各取 5 对，另用 `st 2 1` 数父子进程的库。机器忙，期间另有编译。两批耗时变化的方向相反，
合并 10 对的中位数是 145.50 → 143.65 和 41.45 → 43.25。并行这组没有测到稳定的提速。

```text
old median 144.3 39.7
new median 146.1 46.6
old st-dyld [664, 664, 664]
new st-dyld [48, 48, 48]
old median 146.7 45.4
new median 137.0 41.4
```

两种位数的 user32 都重新编过。hidpi.c 一倍 150 行与 Windows 2025 逐字相同，双屏题 32、64 位
60 行相同。台子换主屏、改分辨率、拔副屏、恢复的原输出如下。th.c 两种位数在一倍各 313 项、
两倍各 317 项，failed 都是 0。格子题用来题的旧 imm32 时在 ime 处收到「不认识」，和⑨一样。
换入从来题 wine/imm32 源码编的 64 位库再跑，四组全过。

```text
change=1 width=2000 dpi=192 x=200
change=2 width=2400 dpi=96 x=2800
change=3 width=2400 dpi=192 x=0
change=4 width=1000 dpi=96 x=0
1920x1080 格子 2015/2015，字迹 333 像素
1920x1080 格子 2015/2015，字迹 333 像素
3840x2160 格子 2015/2015，字迹 982 像素
3840x2160 格子 2015/2015，字迹 982 像素
```

另用无清单、旧清单、两项都有的清单各起四个进程，问声明前后的系统 DPI、屏宽、屏数和 9 号库存对象。
两倍主屏时分别摘一行。

```text
start=96 ok=1 sys=192 w=2000 count=2 stock9=0
start=192 ok=1 sys=192 w=2000 count=2 stock9=0
start=192 ok=1 sys=192 w=2000 count=2 stock9=0
```

没有开真窗口或改显示器设置，没验证真机热插拔。整套 check.sh 和 check-base.sh 会访问目录外的运行时等，
这里只单跑相关检查。沙盒不许调优先级，nice 仍启动了编译器。跨进程句柄转交没测。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

ARM 和 x86_64 的启动看守通过。x86_64 的显示器、GDI、窗口调用、窗口测试以及 base-host 的
Clippy、底座格式检查通过。下面是 windows 的结果。暂存时沙盒拒绝写索引，未提交，路径略去工作目录前缀。

```text
test result: ok. 50 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 44.14s
fatal: Unable to create '.git/index.lock': Operation not permitted
```
