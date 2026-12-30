# 窗口、字体、输入法和打印的第二轮真机答案

2026-12-27。依据是 [tools/nt-answers](../../tools/nt-answers/) 下五题各自的 Windows 2025 两种位数答卷。
每个参数分开存，保留动态值，只转 LF、去掉分隔行。下表是原样相同的行数，分母取真机。
重复行按出现次数配对。窗口两题还用 cmp 验次序，输入法额外验焦点、代码页和窗口关系。

|题|64 位，前 → 后 / 总行|32 位，前 → 后 / 总行|
|---|---:|---:|
|winproc|42 → 44 / 44|42 → 44 / 44|
|captionmore，100%|4 → 15 / 15|4 → 15 / 15|
|fontedge|46 → 55 / 63|46 → 55 / 63|
|ime tsf|3 → 3 / 4|3 → 3 / 4|
|ime edit|3 → 3 / 4|3 → 3 / 4|
|print --reuse|207 → 508 / 515|205 → 506 / 517|
|print --fresh|257 → 453 / 461|255 → 451 / 463|

连同每份原件里的两个 `==` 分隔行，ime 两种位数都是 8 → 8 / 10，print 分别为 466 → 963 / 978、462 → 959 / 982。
[small.txt](../../tools/nt-answers/small.txt) 只登记程序实际答的行。无参数的 ime 仍为 15、15，print 的底从 203、201 提到 268、266。

## 逐类看差异

- winproc 少了建子窗口时 WM_PARENTNOTIFY 的进、出。现在报完大小和位置，放下窗口表的锁再通知父窗口。线程 DPI 恢复和父子销毁的先后原来就对。
- captionmore 改了隐藏窗口的按钮矩形、第 0 格、关闭菜单项灰掉或删除后的双击、隐藏标题栏右键和等松开时的消息分派。没有真机 200% 的结论。
- fontedge 依据长名和同前缀家族的答案改了旧接口长度检查（0394）、私有字体同分时的次序、字符集别名和完整名。模拟粗斜和点阵取字体面的结果在已有 DirectWrite 补丁下相同。
  还差 3 行点阵枚举。Helv、MS Sans Serif、Courier 真机分别列 12、12、6 项，底座各列 3 项。原题没问各档字高和宽度，不能把 13、16、20 三档重复凑数。
  另 5 行是字体库差异。两种语言都一次接住 3 个字符，真机用 Nirmala UI，本机用 Noto Sans Devanagari。覆盖分别为 89/89 和 369/369，均无缺失。本机比真机多出 6 行。
- ime 两个参数各差 ready 的窗口号。真机和底座都是 1252、有焦点，tsf 目标为本窗口，edit 目标为另一窗口。只验了标记，没测实际输入和候选窗。
- print 按 EnumFormsW 和 DeviceCapabilities 分别提供 118 张系统表单加 56 张扩展表单、84 张支持的纸（0395）。原题没收表单名，已知的沿用纸名，其他用尺寸加编号。只在虚拟 PDF 上处理这份答卷的失败状态（0396）。另修 SetPixelV、PolyTextOut、白纸填色。
  复用 DC 时，取消作业再在空闲时开页失败，接着 ResetDC 失败，后面 62 次 StartDoc 都失败。换 DC 后 setRLE4 在 EndPage 失败，随后 8 次 StartDoc 失败。两种位数的错误码也对上了。现有卷只能确定这两段调用序列，单个操作是否足以触发还要分开问。
- 打印每卷各差 7 行驱动信息。真机版本字段为 1539 和 20481，私有区 5208 字节，底座自有驱动版本 1、私有区 0。32 位每卷另差 4 行，真机 EndDoc 后立刻读两份文件会报 2 或 32，底座同步写完。稍后读两边都是一页和两页。
  另有一处行为差异待查。--fresh 的 AbortProc 实测真机 64 位 41 次、32 位 1 次，底座每次有效启动前调一次，共 54 次。只有总数，无法推断调用时点。

## 底座实际输出节选

用工作目录已有的源码、构建产物和 DLL 拼出测试运行时，补齐已有的打印、DirectWrite、imm32 补丁，msctf 用普通文件供注册。
没有重建整套 Wine。基线和复测都用无窗口模式、英文、单屏、虚拟打印。以下依次是 64 位窗口、输入法、打印及 32 位换 DC 后第一次失败。

```text
WinProc/in	parent 2 0210 dpi=2
WinProc/out	parent 2 0210 dpi=2 result=0
WinProc/restored	99 dpi=1
WinProc/end	child=0 dpi=1
CM/child_9 size:0 down:9 released ret=0
tsf=00000000 sink=1
ready=480020 acp=1252 focus=1 target=480020
ready=490020 acp=1252 focus=1 target=340022
Print/portrait_error	00000006
Print/start_error_0	-1 00000000
Print/abort_calls	0
Print/portrait_error	0000007a
Print/sample_setRLE4	8 deadbeef page=-1 end=0
Print/start_error_54	-1 00000000
Print/abort_calls	54
Print/start_error_54	-1 00000bbb
```

四批 small.sh，另跑了 base-host 的 9 项相关单测和带 AddressSanitizer 的 print-emf。0394～0396 在已有补丁后以 patch -F 0 复应用，三份源码与本机编译用的逐字相同。底座 fmt、base-host 库 clippy、small.sh 的 bash -n 和 shellcheck 通过。没跑全库 scripts/check.sh。

```text
小题 4 份，一样 118 行，没有退步
小题 2 份，一样 110 行，没有退步
小题 6 份，一样 42 行，没有退步
小题 6 份，一样 2452 行，没有退步
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 752 filtered out; finished in 0.31s
ExtFloodFill blank 250,220 rgb=255,0,0 ok
ExtFloodFill nonblank bytes=0
ExtFloodFill clipped 120,100 rgb=255,0,0 ok
checks=84 errors=0
```

沙盒拒绝调优先级、跨进程送句柄，部分测试目录的套接字路径也太长。没有提权。原命令继续运行，五题两种位数均退出 0，没验证跨进程送句柄。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座：别的进程往这个进程放不了句柄：path must be shorter than SUN_LEN
```

## 用时

64 位调试版同一批 exe，预热一次，再量五次，单位毫秒。每行最后一数为中位数。前四行改前，后四行改后，pr64 带 --fresh。
包含启动，期间也补齐了旧版 imm32，打印实际完成的作业数不同，不能据此断言单个接口加速。字体整题中位数增加 34.7 毫秒。

```text
winproc64 [286.9, 295.3, 349.8, 276.1, 231.3] 286.9
captionmore64 [296.5, 544.0, 325.6, 209.4, 160.1] 296.5
fe64 [1005.8, 1003.2, 974.5, 972.2, 972.3] 974.5
pr64 [734.7, 772.2, 829.1, 841.2, 836.4] 829.1
winproc64 [150.2, 148.0, 166.3, 154.6, 166.3] 154.6
captionmore64 [160.8, 155.7, 161.8, 158.0, 156.7] 158.0
fe64 [1005.9, 1009.2, 1078.1, 1019.9, 993.1] 1009.2
pr64 [690.9, 733.5, 722.0, 704.7, 732.6] 722.0
```

## 还要问真 Windows

工作目录的 `target-cx/qa39/` 有这三题各两个 exe。复制到真机后在 PowerShell 里运行。打印只投虚拟 PDF。请把每份标准输出带回，--trace 可多跑一次看回调次数稳不稳。

```powershell
foreach ($bits in 64,32) {
    & ".\fontedge$bits.exe" --raster > "raster$bits.txt"
    foreach ($arg in 'trace','abort-only','idle-only','rle-first') {
        & ".\print$bits.exe" "--$arg" > "$arg$bits.txt"
    }
}
```

--raster 问逐档度量。--trace 记每个作业在开始、开页、绘图、结束页、结束作业后的累计次数，未到的阶段保留 0。
--abort-only 和 --idle-only 分别只保留取消和空闲调用，比较 portrait 和第一份样本。--rle-first 换新 DC 后先画 RLE4，再试普通图形。
主屏缩放 200% 时另跑下面两条。请保留 dpi 值。

```powershell
.\captionmore64.exe > captionmore64-200.txt
.\captionmore32.exe > captionmore32-200.txt
```

Mac 上如要在沙盒外复核，用含 0394～0396 的运行时，把 RT 指到它的根目录。下面默认复用本次工作目录里的底座和运行时。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=4
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_PRINT_TEST=1
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/r.XXXXXX")"
for src in winproc.c captionmore.c fontedge.c ime.c print.c; do
    nice tools/nt-answers/small.sh "$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base" \
        "${RT:-$CARGO_TARGET_DIR/qa39/rt}" "$KEAINIE_HOME" "$src" || break
done
```

## 第三轮，分开问打印和点阵字体

2026-12-27。依据是 [print](../../tools/nt-answers/print/) 的 trace、abort-only、idle-only、rle-first 和
[fontedge](../../tools/nt-answers/fontedge/) 的 raster，两种位数各五份。转成 LF 后，加回分隔行能逐字拼回四份原件。
按 small.sh 的原样行计分，重复行只配对一次，不数分隔行。

|参数|64 位，前 → 后 / 总行|32 位，前 → 后 / 总行|
|---|---:|---:|
|print --trace|454 → 461 / 523|452 → 514 / 525|
|print --abort-only|377 → 382 / 389|376 → 380 / 391|
|print --idle-only|380 → 380 / 387|378 → 378 / 389|
|print --rle-first|387 → 387 / 394|385 → 385 / 396|
|打印合计|1598 → 1610 / 1693|1591 → 1657 / 1701|
|fontedge --raster|0 → 21 / 33|0 → 21 / 33|

### 虚拟 PDF

- --abort-only 单独取消后 ResetDC 也失败，接下来 StartDoc 返回 -1，不进回调。0397 补了这个分支。
  64 位两次错误码依次为 6、0。32 位单独取消两次都是 0x7a，取消后又试了空闲操作的旧卷 --reuse 两次都是 0x3f。
  没问取消后跳过 ResetDC 直接 StartDoc。
- --idle-only 不取消作业。空闲时 EndPage 失败，EndDoc 和 AbortDoc 成功且保留原错误，StartPage 失败。
  接着重置成功，StartDoc、开页、画圆角矩形、结束页、结束作业都成功。
  --rle-first 在新 DC 第一页画 setRLE4 也答 8，EndPage 失败，题目没调 EndDoc，改调 AbortDoc，下一份普通作业启动失败。
  这两段原来就对。下面依次是底座 64 位单独取消、空闲调用和 32 位新 DC 第一页的节选。

```text
Print/portrait_error	00000006
Print/portrait	0
Print/start_error_0	-1 00000000
Print/sample_0	start failed
Print/abort_calls	0
Print/endpage_idle	-1 00000057
Print/enddoc_idle	1 deadbeef
Print/abort_idle	1 deadbeef
Print/startpage_idle	-1 00000006
Print/portrait_error	0000007a
Print/portrait	1
Print/sample_RoundRect	1 deadbeef page=1 end=1
Print/sample_setRLE4	8 deadbeef page=-1 end=0
Print/start_error_1	-1 00000bbb
Print/sample_1	start failed
Print/abort_calls	1
```

--trace 的真机回调累计数只在 StartDoc 返回时增加。64 位在从 0 数的 0、8、10、16、18、45 号作业各加一次，
32 位只有 0 号加一次。上次 --fresh 同样的样本顺序，分别是 41、1 次。0398 只实现登记后首次有效 StartDoc 的询问，
先记再调，不持锁，回来重新取 DC。拒绝后下次再问。**同一次登记后一直同意的，底座只问一次**，
64 位后续作业无法靠这一回调再取消。触发条件还不知道，不能按作业序号或猜一个毫秒数补调。
32 位 62 行累计数和总数全对。64 位还差后 54 行累计数和总数。其余每卷仍差上文的 7 行驱动信息，32 位另差 4 行读文件时机。

### 枚举出来的字格能否选回

真机 Helv、MS Sans Serif 各 12 项。第 3 和第 8 项同为 20×8，最大宽分别 16、18。
第 5 和第 10 项同为 29×12，内部行距分别 5、6。题里记下的 LOGFONT 字段分不出，底座各保留先列的那项。
第 2 和第 7 项度量相同，都可以选回。Courier 的两对重复项也一样。实际列 10、10、6 项，
后移的序号也参与逐行比较，因此每个无衬线家族只对前 7 行，Courier 连总数对 7 行。

底座照真机的字格摆本机替身，按最大宽限制步长，画的时候按分到的宽度拉，基线用量到的上升高度。
--raster-select 原样选回每个 LOGFONT，量可打印 ASCII 的最大宽、Wi@xgj 的各字宽之和和整串大小，再画到白底 DIB。
最初 13 像素高的字多画到第 14 行，现按通常步长画主字体时收在格内。两种位数输出逐字相同，每份 26 项的六项度量、
最大宽、整串大小和落笔范围均核对通过。没有微软点阵字形，也没有真机逐字宽和图像的对照。未验证旋转、另给步长和混合回退。

```text
edge/select/Helv/1	lf=13,5,0,0,400,0,0,0,0,1,2,1,34 tm=13,11,2,2,5,11 maxASCII=11 sum=40 size=40,13 ink=0,3,39,12
edge/select/Courier/6	lf=25,15,0,0,400,0,0,0,0,1,2,1,49 tm=25,20,5,0,15,15 maxASCII=15 sum=90 size=90,25 ink=0,4,85,24
```

### 复核和下一问

沿用工作目录里的运行时，重编底座和两种位数的 gdi32、winspool.drv、dwrite。改前已补齐到 0396 的相关补丁。
全程无窗口、单屏、英文、虚拟打印。0397、0398 从改前源码用 patch -F 0 重打，和编译用的 dc.c 逐字相同。
逐份串行跑两题 18 组，退出码都是 0，按重复行出现次数核对 small.txt。无参数 fontedge 两种位数都从 55 到 56，
32 位 --fresh 从 451 到 452，其余旧卷分数不变。底座 fmt、base-host 库 clippy 通过。
没跑整库 scripts/check.sh 和并行的 small.sh。沙盒拒绝调优先级和跨进程送句柄，原命令继续运行，未提权。

```text
test result: ok. 12 passed; 0 failed; 1 ignored; 0 measured; 758 filtered out; finished in 0.89s
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

新题在本次工作目录 target-cx 下，已经在底座跑过。请在真 Windows 上跑下面两题。
--timed 每隔几份改变启动前的等待时间，记 StartDoc 前后毫秒数和各阶段累计数，看看追加回调是否和间隔有关。
--raster-select 看同高同宽的两项其余字段是否相同，选回后各自量到什么。

```powershell
foreach ($bits in 64,32) {
    & ".\print$bits.exe" --timed > "timed$bits.txt"
    & ".\fontedge$bits.exe" --raster-select > "selected$bits.txt"
}
```
