# 控制台窗口第二轮（B153）

依据 [conwin 的真机原卷](../../tools/nt-answers/conwin/windows-2025.tsv)、[window 的系统尺寸](../../tools/nt-answers/window/windows-2025.tsv) 和 [0330](../adr/0330-console-window.md)。原卷两种位数相同，桌面 1024×768。以下分开记录原卷、本机单元测试和还得在沙盒外核对的部分。

## 归属和关闭

原卷的「归属」是新建控制台的主线程查询自己。连接记下分配线程和这条连接实际取回的 HWND。GetWindowThreadProcessId 先查窗口仍在，再答客户身份。窗口表、NtUserQueryWindow 和消息投递继续认真正创建窗口的线程，不能在客户线程上直接调用外进程的窗口过程。继承、离开再接和第一个程序先退时仍走原来的窗口表，等下面的题回答后再改。副线程看到谁也要复核。

原卷第 46 至 48 行是主程序收到 2，四到七秒后以 c000013a 退出，同伴才记录 2。主程序刚离开再接，服务按接入的逆序逐个通知，期间照常处理请求。微软《HandlerRoutine》给每个程序五秒。窗口端轮询连接断开，六秒兜底。只有这个两人次序有原卷，不能推广为已经验证过任意人数的排序，也不能保证观察退出的第三个进程总是先抢到写文件的机会。

窗口的默认处理和超时用 STATUS_CONTROL_C_EXIT。借来的默认处理在关闭线程上退出时给 0，当前把这条线程的 0 换成 c000013a，保留别的线程、非零码和伪控制台原来的路径。显式 ExitProcess(0) 也会落到这一分支，返回 TRUE 的行为也要问。原题现在等同伴写完再收卷，避免漏掉最后一行。

## 窗口和屏幕

- 真机「初始」「颜色表」「字体」给窗口 120×30，缓冲区 120×9001，Consolas 8×16，字体族 0x36，弹出属性 f5。画面和查询共用原卷的 16 个 COLORREF。伪控制台保留原表。
- 微软《GetSystemMetrics》《CONSOLE_SCREEN_BUFFER_INFO》及 window 的 metric_16、17、02 给最大化客户区 1024×697、竖条 17。最大化时边框在工作区外，不再扣一遍。按整格算，列为 min(缓冲区宽, (SM_CXFULLSCREEN − SM_CXVSCROLL) div 8)，行为 min(缓冲区高, SM_CYFULLSCREEN div 16)。这里算出 125×43，受 120 列限制答 120×43。原卷没有直接测到未截断的 125，另加大缓冲区题确认。底座沿用现有主屏工作区和 96 DPI 尺寸。
- 原卷「移动后」和微软《AdjustWindowRectExForDpi》给普通窗口另一种算法。650×420 外框，两边各 8，标题 23，竖条 17。客户区 617×381，容纳 77×23。WM_SIZE 已扣滚动条。拖动重排软折行，保留硬换行、属性和宽字，历史保留 9001 行。按微软《Windows Console settings》的 Wrap text output on resize 处理，原题只查尺寸，正文接合由单元测试查。
- 移动后收一条 77×9001。SetConsoleWindowInfo 只改可见矩形，再改缓冲区时依次读到 77×9001、90×50。没有把两条合成一条。窗口历史上限 4194304 格，可见画面和伪控制台上限 262144 格，这些是底座的资源限制。
- [换算卷](../../tools/nt-answers/conwin/windows-2025-relative.tsv) 只把六处符合以上公式的最大值改写成「最大符合1」。题中不符时打印实答和应答。原卷未动。small.txt 新增 64 和 32 位各 **49 行**（含 END），旧题的底没有改。small.sh 按行计数，另用 conwin-check.py 逐行对顺序，连同六份旧题共十四份。

## 空屏和滚屏

x86_64 调试构建，同一台机器，每格 16 字节。改前只把测试允许的格数放宽到能装 120×9001，另测原来 80×300。两边都用 window_cost，写一万遍「abcdefgh你好0123456789」加回车换行，再写一万遍，每 64 行清一次输出。各跑五轮，时间各列取中位数。字节数只数行队列和格子容量，不含栈、分配器开销、窗口或图面。

| 实现 | 初始 B | 建屏 ms | 头一万行 ms | 满后再一万行 ms | 最后 B |
| --- | ---: | ---: | ---: | ---: | ---: |
| 原 80×300 | 384000 | 0.191 | 107.136 | 109.716 | 384000 |
| 新 80×300 | 0 | 0.0085 | 21.069 | 20.805 | 174080 |
| 原布局扩大到 120×9001 | 17281920 | 4.065 | 462.496 | 4491.660 | 17281920 |
| 新 120×9001 | 0 | 0.0086 | 25.160 | 20.908 | 5263872 |

空白格共用一份，写到一行的哪一列才分配到那里。整屏上滚转动行队列，复用空出来的行。最后一列的内存与本题短行有关，写满每一列会更多。下列是改前和改后各一次的实录，完整五轮在本克隆 target-cx/cw2 的 before.log 和 verify.log。

```text
120x9001 建屏 4.031792ms 初始 17281920 B 一万行 457.292375ms 满屏再一万行 4.491660375s 最后 17281920 B
120x9001 建屏 8.625µs 初始 0 B 一万行 24.669875ms 满屏再一万行 20.907625ms 最后 5263872 B
```

窗口接走画面后服务释放发送副本。旧空屏格子加一帧是 384000 + 24040 B。新空屏格子初始为 0 B，传送时一帧 43240 B，均不计标题。窗口端仍要留画面，120×30 的绘图表面还比以前大。仅凭这些数解释不了整进程 18 MB，也不能断定驻留量已经下降。

## 从启动到看见窗口

第一轮台子每回造新 C 盘。给的运行时没有 share/keainie/registry.seed。按 run_in_ntdll、seed_known 和 registered_for_real 的顺序，客户要查指纹、摆盘和组件清单、取登记项种子。需要建种子时还有静态脚本、32 和 64 位各一次登记。接着映射 ntdll 和主程序、进装载器、启动窗口进程。窗口进程也要装载，服务到首帧的计时只包住最后一段。台子发 windows 后等 150 毫秒，没看到再等 80 毫秒。那 40 毫秒不能直接从 2.4 到 6.8 秒里扣出建盘时间。

台子的 --timing 用同一个新 C 盘跑两遍，分别列出客户和窗口的累计时间、本段时间和驻留量。起点在启动 nice 之前。ShowWindow 后交回窗口号时记「窗口已显示」，另列台子看到窗口的时间。两次登记包含等子进程，不能再加一次子进程耗时。进程间按系统时间对齐，台子另用单调时钟量总时长。不开台子时不读钟和驻留量。没有在这里量到跨进程的启动时间、冷启动前后差或新窗口的驻留量。

单进程的 conwin_setup 用给的运行时、临时文件夹和空的用户登记项，重复三次查指纹、摆组件清单、从脚本造种子。后两次能复用清单，特意每回重建种子，不代表正常第二次开门。没有执行 DllRegisterServer，也没有启动 Windows 程序。

发布构建第一次三段合计约 880 毫秒。复用组件清单时这一项从 425 毫秒降到 0.15 毫秒以内。还要登记两批各 28 个 DLL，耗时未知。发布构建 120×9001 满后再一万行的五轮中位数为 4.957 毫秒。首帧的管道题只到读完为止。

```text
test conpty::service::window::tests::frame_cost ... 首帧中位数 直接 16.125µs 管道 273.875µs
test runtime_registry::tests::conwin_setup ... 指纹 4.057625ms 组件清单 425.050375ms 注册脚本 450.579042ms 种子 2435842 B
指纹 1.970709ms 组件清单 144.542µs 注册脚本 422.435583ms 种子 2435842 B
指纹 1.514917ms 组件清单 124.916µs 注册脚本 417.296916ms 种子 2435842 B
待登记 32 位 28 个，64 位 28 个
```

## 验证和复测

本克隆根目录的 `bash target-cx/cw2/verify.sh` 跑 base 的格式检查、base-host 的 x86_64 全目标 Clippy、两组定向测试、发布构建和三个发布计时测试。nice 请求调优先级被拒，命令自行继续，未提权。原输出节选如下。

```text
nice: setpriority: Operation not permitted
test result: ok. 36 passed; 0 failed; 0 ignored; 0 measured; 610 filtered out; finished in 3.09s
test result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 947 filtered out; finished in 0.00s
    Finished `release` profile [optimized] target(s) in 1m 59s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 643 filtered out; finished in 1.86s
```

窗口程序、两种位数的追加题和 conwin-check.py --compile-only 的十四个程序编过。沙盒不能跨进程放句柄，未在这里跑台子、整套小题、前后冷启动和仓库全套检查。没有测有窗口的 AppKit 路径。

在允许交句柄的 Mac 上，从本克隆根目录逐条运行。脚本和产物都留在本地 target-cx/cw2。rt 是 cx-things/rt 的 APFS 副本，只换了 bin 下的 keainie-base、libbase_host.dylib 和 x86_64-windows 下的 keainie-console.exe。脚本开无头模式，每轮新建 KEAINIE_HOME，另在本目录建短名临时目录以免套接字路径超过 103 字节。两处路径都打印出来。

```sh
bash target-cx/cw2/outside.sh
bash target-cx/cw2/outside.sh small
```

第一条跑 conwin-stage.py --timing、新窗口的选字和滚动台子、conwin-check.py 的逐行对照、base-bench/compare.py 的 21 轮交替比较。第二条单跑 small.sh。第一条中途遇错会停，另可用 `bash target-cx/cw2/outside.sh bench` 单跑冷启动。要看比较的有效次数和 summary.tsv，不能只看脚本退出码。

## 请真 Windows 追加回答

从 target-cx/cw2 取两份 conwin 程序，放进真 Windows 可写目录，在 cmd 里依次运行。沿用[第一轮的委派保存与还原](conwin.md)，暂改当前用户控制台委派，期间不要并行跑、改设置或强退。请保留每份到 END 的完整输出。

```bat
conwin-x86_64.exe --owner > owner64.txt
conwin-i686.exe --owner > owner32.txt
conwin-x86_64.exe --details > details64.txt
conwin-i686.exe --details > details32.txt
```

第一组分别问首进程副线程、继承者、共用时首进程、离开后问旧窗口、再接、首进程退出后。第二组问 GetLargestConsoleWindowSize 和大缓冲区的上限，以及默认关闭、处理函数返回 TRUE 和主动 ExitProcess(0) 的退出码。新题不并入旧卷。还可不带参数各跑一遍，复核六处「最大符合1」和原来的关闭顺序。
