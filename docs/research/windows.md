# 建、显示和关窗口（B138）

依据是文档 CreateWindowExW、DestroyWindow、ShowWindow、SetWindowPos、SetThreadDpiAwarenessContext，
还有 [movepaint.c](../../tools/nt-answers/movepaint.c) 的 MoveCut、[stopping.c](../../tools/nt-answers/stopping.c)
和 [hidpi.c](../../tools/nt-answers/hidpi.c)。消息还照原来的次序送，回调里可以再建、再关窗口。
2026-12-27，在这个工作目录从 `3978f643` 接着做。只量了不开 Mac 窗口的底座，没查机器型号。

## 一扇要多久

[windows.c](../../tools/base-bench/windows.c) 用 QueryPerformanceCounter 量。等编译和其他测试都结束，先各预热一遍，
每种位数用同一个程序，旧、新交替各跑五遍，每遍另开一个进程。下表是每遍平均数的中位，单位纳秒。没有开计数。
这里 32 位小窗口一建一关旧版约 60 微秒，64 位约 10 微秒，没复现先前的 84 微秒。只拿这次同场的两份比。
没有拿 v5-99 重跑。

| 做一次 | 64 位旧 | 64 位新 | 32 位旧 | 32 位新 |
|---|---:|---:|---:|---:|
| GetWindowRect | 149.3 | 96.8 | 285.2 | 172.4 |
| GetAsyncKeyState | 53.5 | 46.8 | 113.7 | 109.6 |
| 建小窗口 | 7190.6 | 6079.1 | 38471.4 | 15686.7 |
| 关小窗口 | 3120.1 | 2875.2 | 21572.0 | 8351.6 |
| 一建一关 | 10327.0 | 8954.2 | 60043.4 | 24057.2 |
| 建子窗口 | 7213.2 | 5995.8 | 38344.3 | 15648.0 |
| 关子窗口 | 3136.9 | 2831.8 | 21507.7 | 8331.7 |
| 子窗口一建一关 | 10342.5 | 8827.6 | 59851.8 | 24001.0 |
| 连建 300 个控件，平均一个 | 7162.5 | 5903.6 | 38131.2 | 15405.6 |
| 逐个关这 300 个，平均一个 | 3109.4 | 2810.7 | 21280.4 | 8064.8 |
| 显示再藏 | 8929.0 | 8210.3 | 57067.4 | 20978.0 |
| 挪 1800 × 900 的子窗口 | 723395.0 | 451920.2 | 736812.4 | 475049.2 |

小窗口是 32 × 32 的隐藏 STATIC，分别用 WS_POPUP 和 WS_CHILD，一建一关 4000 次，中间也读一次钟。
各列单独取中位。另做 12 轮连建 300 个再逐个关，光建这 300 个，64 位从 2.15 到 1.77 毫秒，
32 位从 11.44 到 4.62 毫秒。没算对话框排版、设字、画控件。
显示用自己的 DefWindowProcW 顶层窗口，SW_SHOWNOACTIVATE、SW_HIDE 一万对。
挪之前画黑、每次清掉欠画的区域，再在 (0,0) 和 (10,10) 间来回 500 次，最后读右下角核对。
遮挡、欠画、搬重叠部分另用 movepaint 查。一次原图是 6,480,000 字节。

第一次只改窗口，64 位 GetAsyncKeyState 对照从 49.9 到 50.7 纳秒。编译 windows.c 加
`-DKEY_SAMPLES=10000000`，仍按五遍交替取中位，64 位从 50.6 到 51.3，32 位从 110.7 到 111.2。
ADR 0272 的拖放会临时盖住修饰键。加一个计数，没人这样做时省掉查线程局部变量，键值仍然只看自己的线程。
加完计数以后，再用一千万次查，64 位从 50.9 到 45.9 纳秒，32 位从 115.9 到 103.1 纳秒。
只量了普通查询，没量拖着文件时的查询。

接着查 32 位 GetWindowRect。加 0380 以前两组中位是 277.7 到 280.7 和 275.8 到 273.8 纳秒。
用 `-DRECT_SAMPLES=3000000` 把这项拉长十倍，从 271.6 到 278.2 纳秒。
加 0380 以后再按同样的三百万次、交替各五遍量，从 283.0 到 171.0 纳秒。
上表是三个补丁和底座改动一起重新量的，矩形查询三十万次，按键五十万次。

## 分开算

以下分段用的是加 0380 和改修饰键以前的窗口版本，五段里不含 GetAsyncKeyState。先在旧版加 `window-count` 找大头，再做改动。沿用 ADR 0297 的计数，每一层扣掉它里面的调用。
`window/callback` 是进 Windows 代码直到回来，扣掉它又问底座的时间，含进出桥和窗口过程。
`window/mac` 是顶层窗口落下以后交给 `mac_placed` 的部分。隐藏着建、关都不进这一段。
开了 HEADLESS，显示时也只量到准备工作，没量 AppKit 建窗、实际合成和上屏。
计数表列的是这段期间底座收到的调用，含 Wine 的 WoW64 和窗口过程自己发的，不能一概算作 user32 直接发的。
每段 300 次，取段前后累计表的差，剔除两次读钟和一次睡眠。计数本身也花时间，外层 user32 自己的代码没在表里，
不能拿第一张表减这里的数。平常编译不带这个功能。

每一遍，建都回调 5 次，关 3 次，显示再藏 8 次。32 位最贵的是回调往返，
建的时候从每次 6179.5 纳秒降到 1902.0 纳秒，少了 5 次 NtContinue。
64 位建的时候，NtUserCreateWindowEx 自己和五次回调原来各占约 3.5 微秒。
现在前者约 2.6 微秒，后者约 3.0 微秒，少了 5 次问进程 DPI。

每次操作的系统调用次数、底座各调用自己耗时的合计、回调往返合计和 Mac 准备合计。每遍先加再取五遍中位，纳秒，旧 → 新。连建和逐个关按每个控件算。

| 位数 | 动作 | 调用次数 | 底座 | 回调 | Mac 准备 |
|---|---|---:|---:|---:|---:|
| 64 | 建 | 34 → 29 | 6096 → 4907 | 3529 → 3031 | 0 → 0 |
| 64 | 关 | 19 → 16 | 2606 → 2491 | 1959 → 1619 | 0 → 0 |
| 64 | 连建 | 34 → 29 | 5863 → 4977 | 3478 → 3027 | 0 → 0 |
| 64 | 逐个关 | 19 → 16 | 2392 → 2398 | 1953 → 1614 | 0 → 0 |
| 64 | 显示再藏 | 34 → 26 | 7768 → 7219 | 3626 → 3113 | 270 → 268 |
| 32 | 建 | 54 → 49 | 11083 → 9436 | 30897 → 9510 | 0 → 0 |
| 32 | 关 | 31 → 28 | 5714 → 5077 | 18303 → 5445 | 0 → 0 |
| 32 | 连建 | 54 → 49 | 11422 → 9509 | 31091 → 9654 | 0 → 0 |
| 32 | 逐个关 | 31 → 28 | 5635 → 4868 | 18402 → 5321 | 0 → 0 |
| 32 | 显示再藏 | 66 → 58 | 16869 → 14308 | 46350 → 11767 | 319 → 288 |

建一扇小窗口的逐项输出如下。每行的时间是这一项每次的纳秒数。window/callback 单列，不算进调用次数。

64 位

```text
项目	调用或分段	旧次数	旧每次	新次数	新每次
popups.create	NtCallbackReturn	5	83.9	5	79.2
popups.create	NtUserCallHwnd	9	48.8	9	53.0
popups.create	NtUserCallHwndParam	5	56.4	5	57.4
popups.create	NtUserCallOneParam	3	33.3	3	33.0
popups.create	NtUserCreateWindowEx	1	3558.5	1	2601.3
popups.create	NtUserGetClassInfoEx	1	465.4	1	436.2
popups.create	NtUserGetProcessDpiAwarenessContext	5	29.9	0	0.0
popups.create	NtUserMessageCall	4	143.7	4	140.1
popups.create	NtUserSetWindowFNID	1	87.4	1	114.4
popups.create	window/callback	5	705.8	5	606.2
```

32 位

```text
项目	调用或分段	旧次数	旧每次	新次数	新每次
popups.create	NtCallbackReturn	5	100.1	5	95.1
popups.create	NtSetInformationThread	10	224.3	10	222.7
popups.create	NtQueryInformationThread	5	274.8	5	270.2
popups.create	NtContinue	5	141.6	0	0.0
popups.create	NtUserCallHwnd	9	49.9	9	54.1
popups.create	NtUserCallHwndParam	5	61.1	5	61.2
popups.create	NtUserCallOneParam	3	33.9	3	34.2
popups.create	NtUserCreateWindowEx	1	4104.8	1	3087.8
popups.create	NtUserGetClassInfoEx	1	539.8	1	496.2
popups.create	NtUserGetProcessDpiAwarenessContext	5	30.4	5	30.0
popups.create	NtUserMessageCall	4	145.3	4	144.5
popups.create	NtUserSetWindowFNID	1	96.7	1	121.4
popups.create	window/callback	5	6179.5	5	1902.0
```

## 改了哪里

* 32 位原来每次窗口过程正常返回都要走一遍 Wine 的异常展开。[0378](../../base/wine-patches/0378-wow64-window-callback-return.patch)
  在 x86_64 上给这一种回调的 _setjmpex 传空帧，走 Wine 自己的 longjmp_regs。仍保存和恢复 32 位现场、异常链、
  临时分配和上层回调。没动异常分派、别的回调或应用的窗口过程。
* Wine 的 set_thread_dpi_awareness_context 用 0 表示跟进程走。[0379](../../base/wine-patches/0379-user32-window-dpi.patch)
  在 64 位进窗口过程前记住这一点，出来恢复 0，省掉为构造返回值去问进程。显式设置和不合规的值仍交给原函数。
  两种位数一起改时，32 位 procways 有 339 行不同，例如 `Edit/A_InfoW_AA` 从 `xxx!xnx` 变成 `xxn!xnx`。
  保持新底座和新 wow64，只换回 32 位 user32，差异清零。原因没查清，最终补丁在 32 位保留原路。
* ADR 0331 和底座的 system_dpi_for_process、query_rect_at 给出了范围。
  [0380](../../base/wine-patches/0380-user32-rect-dpi.patch) 用 SYSPARAMS_Init 读到的主屏 DPI。
  它是 96 时，底座只看矩形输出地址，GetWindowRect、GetClientRect 都省掉问线程 DPI。
  两倍屏和还没初始化的照旧，不拿虚拟化过的 GetDpiForSystem 作判断。
* 底座按 CREATESTRUCTW 和两串字的大小一次留好地方，回信复用发信的缓冲。少查几次窗口表，
  parts 和 need_size 不在 Slot::card 里，改这两个值不用重写共享的窗口信息。没把锁带进窗口过程。
* 真 Windows 的 MoveCut 要留下能搬的画面。整批窗口落下以前仍取快照，落下时按快照行距直接复制裁好的块，
  省掉原先逐块另拼紧凑图的一遍。没有让程序重画来代替搬像素。

## 逐字比

同一份 exe 对两份底座和各自的 Wine 跑，直接 cmp 标准输出，没排序，没去掉字段。下面是位数、题名、行数和结果。hidpi2 是设 KEAINIE_BASE_SCALE=2 再跑 hidpi，不带清单。
`stopping-inside` 和 `stopping-returning` 是原题分别带 inside 和 returning 参数。

```text
64 winproc 42 ok
64 procways 7787 ok
64 movepaint 580 ok
64 stopping-inside 2 ok
64 stopping-returning 3 ok
64 wparams 319 ok
64 nesting 20 ok
64 nestend 11 ok
64 again 51 ok
64 hidpi 150 ok
64 hidpi2 150 ok
32 winproc 42 ok
32 procways 7787 ok
32 movepaint 580 ok
32 stopping-inside 2 ok
32 stopping-returning 3 ok
32 wparams 352 ok
32 nesting 20 ok
32 nestend 11 ok
32 again 51 ok
32 hidpi 150 ok
32 hidpi2 150 ok
```

stopping 整卷各 36 行，**没有逐字相同**。差在刚启动的线程取现场时碰到 ERROR_GEN_FAILURE 的次数
（info_gone）和计时。下面是两份 diff 的全部差异，先 64 位再 32 位。

```text
4c4
< Stopping/newborn_suspended	info_gone=2 other=0 last=0 slowest=16
---
> Stopping/newborn_suspended	info_gone=1 other=0 last=0 slowest=0
35c35
< Stopping/asleep_soon	info_median=30 most=198
---
> Stopping/asleep_soon	info_median=14 most=340
2c2
< Stopping/newborn	info_gone=1 other=0 last=0 slowest=0
---
> Stopping/newborn	info_gone=0 other=0 last=0 slowest=0
4c4
< Stopping/newborn_suspended	info_gone=2 other=0 last=0 slowest=16
---
> Stopping/newborn_suspended	info_gone=1 other=0 last=0 slowest=0
35c35
< Stopping/asleep_soon	info_median=17 most=201
---
> Stopping/asleep_soon	info_median=24 most=1356
```

这次 nice 没能调低优先级，命令本身继续跑完。底座的跨进程句柄传递也受限。实际输出有这些行。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座：别的进程往这个进程放不了句柄：path must be shorter than SUN_LEN
底座还没做 NtUserMessageCall 的 32 位程序发的这种消息带的结构还不会换（子号 777）
Wparams/info_process_fffffff0_sent	0
Wparams/info_process_12345678_sent	0
Wparams/info_process_room	0 0
```

因此 wparams 虽然逐字相同，仍没验证成功传到另一个进程的情形。
[chromium/xthread.c](../../tools/nt-answers/chromium/xthread.c) 专门问跨进程句柄，只编了两种位数，没继续跑。
没有提权，也没改沙盒设置。

## 怎么复跑

从仓库根目录，用新的空目录做 KEAINIE_HOME。所有编译沿用下面的环境，用 nice 和四个作业。
旧版是 `3978f643` 加到 0350 为止的 Wine 补丁，新版再加 0378、0379、0380 和本次 Rust 改动。
本次从目录里的 Wine 和已有补丁树接着编，只编了题用到的库，没有验证完整发行包。
加 0380 时重建过 Wine 的编译目录。跨目录比较时 32 位 procways 出现差异，拿**两份没有补丁改动的旧版**
互比也有 836 行不同。因此最后的逐字比较和第一张表用了同一编译目录下分别重编的两份 user32，
两边都用 `i386_CFLAGS="-O1 -g0" x86_64_CFLAGS="-O1 -g0"`。32 位两份都保留原来的窗口过程 DPI 路径。
早先定位开销的分段表和中间试验用的都是第一批构建，只比较各自那一轮的前后。
两版的 keainie-base 和旁边的 libbase_host.dylib 分开留。先各编一次普通版。
分段时给旧版也加上本次的计数部分（Cargo.toml、count.rs、thread.rs 和 mac_placed 的计时），
两边都加 `--features window-count` 重新编，另放一份。两个 ntdll 都指各自的 x86_64-windows/ntdll.dll。

```sh
export KEAINIE_HOME="$PWD/target-cx/window-home" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export MACOSX_DEPLOYMENT_TARGET=15.0 CARGO_NET_OFFLINE=true
mkdir -p "$KEAINIE_HOME"
nice cargo build --manifest-path base/Cargo.toml --locked -j 4 --release --target x86_64-apple-darwin -p base-host --lib --bin keainie-base
```

[windows.py](../../tools/base-bench/windows.py) 的最后一个参数给还不存在的目录，保留每遍原输出、错误和计数表。
分别把两个普通版、两个计数版的程序路径和两个 DLL 路径填给下面的变量，先跑一种位数再跑另一种。
`headless` 和 `split` 只给不开窗口的底座。手动比六道题时也设上面的环境，用
`"$old" --ntdll-start "$dll0" "$exe"` 和 `"$new" --ntdll-start "$dll1" "$exe"`，标准输出分开写文件后 cmp。
在允许进程间传句柄的测试机上补跑 xthread（链接 -lntdll），再查 wparams（-luser32）的两行 sent 是否大于零。

```sh
python3 -I tools/base-bench/windows.py headless "$old" "$dll0" "$new" "$dll1" "$exe" "$out"
python3 -I tools/base-bench/windows.py split "$count0" "$dll0" "$count1" "$dll1" "$exe" "$detail"
```

### 真 Windows 待答

[winproc.c](../../tools/nt-answers/winproc.c) 的两份[答案和复测](window-font-print.md)已齐，补上子窗口创建通知后各 44 行同序。
父窗口在 WM_CREATE 里建子窗口，子窗口改线程 DPI 再问父窗口。先显式设置线程 DPI，再恢复原值各问一次。
看两层消息的实参、答数、回来时的 DPI 和最后谁先销毁。底座两种位数现在都打印了下面几行，
没有据此规定真 Windows 应当怎样答。

```text
WinProc/back	39 dpi=2
WinProc/restored	99 dpi=1
WinProc/end	child=0 dpi=1
```

另请用 windows.c 的无参数模式量真 Windows 的建、关时间。MinGW 的两个目标分别是
`i686-w64-mingw32-gcc` 和 `x86_64-w64-mingw32-gcc`。编 winproc.c 加 `-O1 -luser32`，
编 windows.c 加 `-O2 -luser32 -lgdi32`。在支持每显示器 DPI v2 的 Windows 上，两种位数各自无参数运行，
留标准输出和退出码。两份都只建隐藏窗口。计时先预热一次，静时各五遍取中位。

### 本地检查

底座 fmt、带 window-count 的 base-host 库 clippy（-D warnings）通过。
依次是 base-nt 的 paint、base-host 的 count、wine、carry、拖放修饰键 和 windows 集成测试中建窗、显隐、挪动、销毁等选中的用例。
没有跑整个 scripts/check.sh，完整构建和全套测试不在这次的磁盘及无窗口、无声测试范围内。

```text
test result: ok. 20 passed; 0 failed; 0 ignored; 0 measured; 968 filtered out; finished in 0.00s
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 699 filtered out; finished in 0.03s
test result: ok. 15 passed; 0 failed; 0 ignored; 0 measured; 35 filtered out; finished in 1.26s
```
