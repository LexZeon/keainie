# 底座打印，2026-12-27

32 位、64 位程序都在临时运行时里用打印 DC 生成了可搜索的 PDF。单页内容、页间转横向、取消作业都量过。
**没有接触真实打印队列。** 完整 Wine 构建和有窗口的操作还没验。做法见 [ADR 0334](../adr/0334-base-print.md)。

## 从哪里接

任务给的起点是 EnumPrinters 为 0、GetDefaultPrinter 失败报 2，wineps.so 缺 win32u 的入口。这轮没有重跑会列名字的旧程序。
Wine 的 `gdi32/emfdc.c` 已经按 [MS-EMFSPOOL] 给每页写一条 EMRI_METAFILE_DATA，后面可以跟 DEVMODE，最后有 EMRI_METAFILE_EXT。
[0330](../../base/wine-patches/0330-winspool-print.patch) 接管打印池的常用入口，把记录、设备号、输出选择交给
[底座](../../base/crates/host/src/print.rs)。[0331](../../base/wine-patches/0331-gdi32-print.patch) 让打印 DC 找得到该驱动，
开始失败时也不另试别的去处。

- `print/device.rs` 管清单、纸和 DEVMODE。按 NSLocale 的地区和 Unicode CLDR 的纸张表选 Letter 或 A4，虚拟设备另有 A3、A5、A6、Legal、Tabloid、JIS B5。
  这台虚拟设备定为 300 DPI、四边无留白，和真 Windows 的驱动可以不同。实体设备按 CUPS 的队列名登记，instance 预设不重复列，
  优先用它报告的媒体、留白、分辨率、颜色、份数、方向、双面。问不到能力时用常用纸、单面、黑白兜底。清单和能力按进程缓存。
- `cocoa/pdf.m` 读 [MS-EMF]。用 Core Text 画 Unicode，Quartz 画线、面、矩形渐变、裁剪和图。按页读设置，换纸不重排旧页。
- `cocoa/print.m` 按需打开系统库。给出文件名就写文件，位置用底座已有的盘符映射。未给位置的虚拟设备在主线程调 NSSavePanel。
  真实队列按 IPP 的 media、copies、sides、orientation-requested、print-color-mode 交 PDF。RAW 直接用 CUPS_FORMAT_RAW，不附加上述选项。
  交作业失败时请求取消刚建的那个作业。

## 量了哪一条路

Mac 上的底座 dev 构建，x86_64 经 Rosetta，借来的源树写着 Wine 11.0。按工作目录限制没有另查机器型号、系统版本和整机负载。
没有外接打印机要求。测试时同时设 `KEAINIE_BASE_PRINT_TEST=1`、`KEAINIE_BASE_HEADLESS=1`、独立的 `KEAINIE_HOME`。
第一项在查清单和提交两端关掉真 CUPS，清单里的 1 台就是虚拟设备。测试只给它明确的输出文件，没弹框。

没有全套 Wine 构建树。这轮把 0330 新增的 `keainie.c` 加上从 OpenPrinterW 转到 OpenPrinter2W 的一行包装，用 MinGW 单编为两种位数的测试 DLL，
在工作目录另摆测试运行时。旧 gdi32 对 WINSPOOL 直接调 LoadLibrary，所以只在这份临时运行时把同一模块同时摆成
`winspool.drv` 和 `winspool.dll`。实际跑的探针用 `CreateDCW(L"WINSPOOL", ...)`。执行的是已有 gdi32 的真实 EMF 记录和假脱机代码，
以及新驱动和新底座。**没执行 0331 的新选驱动和失败分支，没链接整份 winspool，没验 A 版转换和属性面板。**
正式构建只需按顺序打补丁，不需要这个别名。

### 复测

完整构建后在项目根目录，用该运行时的 `keainie-base` 和同一份运行时的 x86_64 `ntdll.dll` 分别设好 `BASE` 和 `NTDLL`。
[探针](../../tools/nt-answers/print.c) 在 Windows 临时目录下新建 `keainie-print-<进程号>`，避免盖掉旧结果。
文件是 `1.pdf`、`2.pdf`，中止的 `0.pdf` 应该不存在。它不打印路径、队列名、文档正文。
[验图程序](../../base/tests/print-pdf.m) 单独链接 PDFKit 和 CoreGraphics，不进底座。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR"/print.XXXXXX)"
for a in x86_64 i686; do
    nice "$a-w64-mingw32-gcc" -Wall -Werror -O2 -static tools/nt-answers/print.c \
        -o "$CARGO_TARGET_DIR/print-$a.exe" -lwinspool -lgdi32 -lmsimg32 -lcomdlg32 -lole32
    "$BASE" --ntdll-start "$NTDLL" "$CARGO_TARGET_DIR/print-$a.exe"
done
nice clang -fobjc-arc -Wall -Werror base/tests/print-pdf.m -framework Foundation \
    -framework CoreGraphics -framework PDFKit -o "$CARGO_TARGET_DIR/checkpdf"
find "$KEAINIE_HOME" -type d -name 'keainie-print-*' \
    -exec "$CARGO_TARGET_DIR/checkpdf" '{}/1.pdf' '{}/2.pdf' \;
```

### 原始输出

两种位数各 86 行，`cmp` 一致。以下是本轮底座答案，尚无真 Windows 对照。调用前放的 `deadbeef` 用来识别错误码有没有变。
成功时留下的错误码不能当失败。探针读 PDF 的明文页字典，只答页数和第一种尺寸，读不出页数用 -1，准确尺寸以下面的 CGPDFDocument 为准。

```text
Print/default	1 deadbeef
Print/enum_short	0 0000007a
Print/count	1
Print/pdf	default=1 attr=00000040 status=00000000 priority=1 typeRaw=1 processor=1
Print/enum_mode	spec=1025 driver=1 size=220 extra=0 fields=00013d03 paper=1 width=2159 length=2794 orientation=1 copies=1 color=2 duplex=1 dpi=300,300 scale=0 bin=7 collate=0 tt=0
Print/open	1 deadbeef
Print/mode_bytes	220
Print/properties	1 deadbeef
Print/mode	spec=1025 driver=1 size=220 extra=0 fields=00013d03 paper=1 width=2159 length=2794 orientation=1 copies=1 color=2 duplex=1 dpi=300,300 scale=0 bin=7 collate=0 tt=0
Print/papers	8 deadbeef
Print/merge	1 deadbeef
Print/merged	spec=1025 driver=1 size=220 extra=0 fields=00013d03 paper=1 width=2159 length=2794 orientation=2 copies=3 color=1 duplex=3 dpi=300,300 scale=0 bin=7 collate=0 tt=0
Print/landscape	3300 2550
Print/dialog	1 00000000
Print/dlgdc	1
Print/dlgex	00000000 dc=1
Print/dc	1
Print/DRIVERVERSION	1
Print/TECHNOLOGY	2
Print/HORZSIZE	216
Print/VERTSIZE	279
Print/HORZRES	2550
Print/VERTRES	3300
Print/BITSPIXEL	24
Print/PLANES	1
Print/NUMBRUSHES	-1
Print/NUMPENS	-1
Print/NUMMARKERS	0
Print/NUMFONTS	0
Print/NUMCOLORS	-1
Print/PDEVICESIZE	0
Print/CURVECAPS	11
Print/LINECAPS	6
Print/POLYGONALCAPS	11
Print/TEXTCAPS	1
Print/CLIPCAPS	1
Print/RASTERCAPS	10881
Print/ASPECTX	300
Print/ASPECTY	300
Print/ASPECTXY	424
Print/LOGPIXELSX	300
Print/LOGPIXELSY	300
Print/SIZEPALETTE	0
Print/NUMRESERVED	0
Print/COLORRES	24
Print/PHYSICALWIDTH	2550
Print/PHYSICALHEIGHT	3300
Print/PHYSICALOFFSETX	0
Print/PHYSICALOFFSETY	0
Print/SCALINGFACTORX	0
Print/SCALINGFACTORY	0
Print/VREFRESH	0
Print/DESKTOPVERTRES	0
Print/DESKTOPHORZRES	0
Print/BLTALIGNMENT	0
Print/SHADEBLENDCAPS	19
Print/COLORMGMTCAPS	0
Print/start1	1 deadbeef
Print/startpage1_0	ok
Print/text	1 deadbeef
Print/rotate	1 deadbeef
Print/line	1 deadbeef
Print/rect	1 deadbeef
Print/clip	3 deadbeef
Print/clipped	1 deadbeef
Print/gradient	1 deadbeef
Print/alpha	1 deadbeef
Print/endpage1_0	1 deadbeef
Print/end1	1 00000006
Print/one	pages=1 points=612.0x792.0
Print/start2	1 deadbeef
Print/startpage2_0	ok
Print/endpage2_0	1 deadbeef
Print/reset	1 3300 2550
Print/startpage2_1	ok
Print/endpage2_1	1 deadbeef
Print/end2	1 00000006
Print/two	pages=2 points=612.0x792.0
Print/start0	1 deadbeef
Print/startpage0_0	ok
Print/abort	1 00000006
Print/aborted	absent
Print/endpage_idle	-1 deadbeef
Print/enddoc_idle	0 deadbeef
Print/abort_idle	0 deadbeef
Print/startpage_idle	0 deadbeef
```

第 1 份应有一页。按 300 DPI 在白底重画，采样从左上角算，通道容差 18。蓝线、红面、裁剪外白和里面红、渐变两端、
半透明图上绿下蓝，九个点都通过。旋转字所在区域有 3167 个深色像素。PDFKit 抽出的第一份文字含 `Keainie PDF 123` 和「你好」，
第二份两页分别含 `First` 和 `Second`。第 2 页是 ResetDC 后的横向 Letter。两种位数的验图输出相同。

```text
pdf1 page1 612.0x792.0 text=1
200,300 rgb=0,0,255
300,500 rgb=255,0,0
650,500 rgb=255,255,255
800,500 rgb=255,0,0
950,500 rgb=255,255,255
180,900 rgb=228,0,26
820,900 rgb=25,0,229
200,1160 rgb=127,255,127
200,1440 rgb=127,127,255
rotated ink=3167
pdf2 page1 612.0x792.0 text=1
pdf2 page2 792.0x612.0 text=1
```

没有活动作业时的几题还走到了旧 gdi32 的未实现调用，不能据此定 Windows 行为。

```text
底座还没做这个系统调用：NtGdiEndDoc（0x119b）
底座还没做这个系统调用：NtGdiAbortDoc（0x1084）
底座还没做这个系统调用：NtGdiStartPage（0x128e）
```

### 构建和检查

两份补丁对借来的树逐一 `patch -f --dry-run -p1` 通过。两种 MinGW 对补丁后的 C 分别用
`-std=gnu11 -Wall -Werror -fsyntax-only -D__WINESRC__ -D__WINE_PE_BUILD`，头文件用 Wine 的 include、include/msvcrt 和各 DLL 自己的目录，
gdi32 另加 `-D_GDI32_`。两种 windres 都能编出资源，有 Wine 的 winuser.h 和 winuser.rh 重复定义 RT_MANIFEST 等警告。

```text
x86_64 winspool.drv/keainie.c ok
x86_64 winspool.drv/info.c ok
x86_64 winspool.drv/wspool.c ok
x86_64 gdi32/dc.c ok
i686 winspool.drv/keainie.c ok
i686 winspool.drv/info.c ok
i686 winspool.drv/wspool.c ok
i686 gdi32/dc.c ok
```

在 `base/` 跑了 fmt 检查，原生和 `--target x86_64-apple-darwin` 都跑了
`nice cargo clippy --offline -j 4 -p base-host --all-targets -- -D warnings`、同包的定向单测和 `--test main_thread`。
单测包括假清单、纸和留白、DEVMODE 往返、选项、假队列分次写 RAW、超限后不得交作业、取消、两种语言的键和原来的映射测试。
主线程在用框架前用 RTLD_NOLOAD 查 CoreFoundation、CoreGraphics、CoreText、libcups。没有跑全仓脚本，脚本会找工作目录外的运行时。

```text
test print::tests::cancel_and_raw ... ok
test print::device::tests::ipp_papers_and_margins ... ok
test print::device::tests::default_and_modes ... ok
test print::tests::spool_calls ... ok
test result: ok. 7 passed; 0 failed; 0 ignored; 695 filtered out; finished in 0.00s
交给主线程来回一次：中位 10.042µs，p99 17.125µs
main_thread：全过
```

原生这组的末尾如下。

```text
test result: ok. 7 passed; 0 failed; 0 ignored; 591 filtered out; finished in 0.01s
交给主线程来回一次：中位 8.333µs，p99 11.417µs
main_thread：全过
```

### 没打印的程序

改前、改后都是同样的 x86_64 dev 参数，入口和 dylib 各放一份。同一份借来的运行时，同一个独立环境。
小程序只有 `int main(void){return 0;}`。最初不用 `--ntdll-start` 报「没能运行：还没做：有线程局部变量（TLS）的程序」，不算数据。
改用 `--ntdll-start`。用单调钟量从起进程到结束的毫秒数，先各跑一次，再交替各跑 11 次。

```text
target-cx/before first 5004.6
target-cx/x86_64-apple-darwin/debug first 1346.9
target-cx/before (161.1, 150.7, 156.5, 151.8, 157.5, 168.5, 167.0, 171.4, 160.7, 162.6, 164.0) median 161.1
target-cx/x86_64-apple-darwin/debug (150.6, 152.1, 154.3, 160.4, 165.2, 158.5, 156.4, 157.7, 172.4, 155.7, 161.7) median 157.7
```

两份共用缓存，首次用时不能拿来断言冷启动快了。后 11 次中位 161.1 → 157.7 毫秒，没看到明显变慢。
没有清系统缓存，也没有量发布版的冷启动。沙盒拒绝了 nice 的调优先级和底座跨进程放句柄的服务，原命令自己继续了。
没提权，没换办法调优先级或传句柄。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

## 还差什么

- 真 Windows 请用两种位数跑同一份 `print.c`，只认 Microsoft Print to PDF 的队列、驱动和 PORTPROMPT: 三者相符。
  重点对默认和合并后的 dmFields、纸号、横向留白和 DPI，PrintDlg 和 PrintDlgEx 的 PD_RETURNDEFAULT，ResetDC 后第二页尺寸，
  AbortDoc 后是否留文件，以及四条 idle 的返回值和错误码。默认不是虚拟设备时主动跳过对话框题，别为了测去改系统默认。
- 手动另问一题。只选虚拟 PDF，省略输出文件，在保存面板点一次「取消」，记 StartDocW 的原始返回值和紧随的 GetLastError。
  公开文档只够判断失败和用户取消，底座目前把取消映射成 SP_ERROR、ERROR_CANCELLED，具体数值待核。自动探针不会做这步。
- Mac 完整重编后仍设 `KEAINIE_BASE_PRINT_TEST=1`，先跑上述无窗口复测。交互验收由人操作，只选「存成 PDF」，在打印属性里改纸和方向，
  看保存面板能否保存、取消时是否不留文件。不要提交到实体队列。这轮没开窗口，也没实测真实 IPP 的可用性、队列接收 PDF 或标签机接受 RAW。
- 没有通用的局部光栅回退。复杂位块运算、三角渐变、图案刷、部分路径和区域组合等还不全，遇到不支持的绘图记录会失败。
  字体替换、逐字间距可能和 GDI 不同，纯字形号没有原文，不保证可搜。不同页能换纸，交给 CUPS 的整份作业选项取首页。
  作业仍在内存中收齐，限 256 MiB 和 65536 页。没有做后台队列管理和打印机热插拔。

## 第二轮，2026-12-27

依据是同一份 print.c 的 [Windows 64 位原始答案](../../tools/nt-answers/print/windows-2025.tsv)、微软 DEVMODEW、GetDeviceCaps、EnumForms、FORM_INFO_1、
[MS-EMFSPOOL]、[MS-EMF]、[MS-WMF]、[MS-EMFPLUS] 和 Apple Quartz 2D、Core Text 的公开接口。前面的 300 DPI 和未对答记录保留作第一轮基线。

全程设 `KEAINIE_BASE_HEADLESS=1`、`KEAINIE_BASE_PRINT_TEST=1`，每种位数用工作目录内新建的 KEAINIE_HOME。
测试清单只含虚拟设备。每个 StartDocW 明给 lpszOutput，问默认对话框仍只用 PD_RETURNDEFAULT。没有开窗口、访问真实队列或真正打印。
[small.sh](../../tools/nt-answers/small.sh) 在打印题的子进程里另设禁印开关。跑题指定 en-US 时按 CLDR 的美国地区选 Letter，日常默认纸仍按 Mac 地区。
只量了这一题，没跑整份 small.sh。新题放在旧 86 行以后，等真机答卷，计分仍只拿原来的 86 行。用 small.sh 的排序、comm -12 和 grep -c . 计数。

```text
cx-things/ours-now.txt 36
target-cx/new-x86_64.txt 81
target-cx/new-i686.txt 81
```

### 天生不同的五行

微软 DEVMODEW 规定 dmSize 是公开部分，dmDriverExtra 是这个驱动附在后面的私有字节数。
Keainie 没有微软驱动的私有状态，保留自己的版本 1，不造空的 5208 字节，也不冒用微软的驱动版本号。

| 行 | 真 Windows | 底座 | 原因 |
|---|---|---|---|
| Print/enum_mode | driver=1539 extra=5208 | driver=1 extra=0 | 枚举带出的驱动版本和私有区 |
| Print/mode_bytes | 5428 | 220 | 各自的 220 加上私有区 |
| Print/mode | driver=1539 extra=5208 | driver=1 extra=0 | DocumentPropertiesW 的同一份布局 |
| Print/merged | driver=1539 extra=5208 | driver=1 extra=0 | 合并后仍是本驱动的布局 |
| Print/DRIVERVERSION | 20481 | 1 | GetDeviceCaps 报的是本驱动版本 |

其余 81 行逐字一致。上表三条 mode 行去掉这两个字段也一致。虚拟设备单面、彩色，600 DPI、32 位，Letter 横向 6600×5100。
合并题给了横向、3 份、黑白和横向双面，收下前两项。只量到了这一种组合。原有 8 种纸之外选了 76 种 DMPAPER 标准尺寸，
只对上数量 84，纸号、顺序和每种尺寸仍要问。实体设备继续取 IPP，EnumFormsW 一级把原始尺寸和留白换成千分之一毫米，
不拿舍入成十分之一毫米的数据倒推。假队列和留白有单测，没拿实体机验。

[0332](../../base/wine-patches/0332-winspool-pdf.patch) 和 [0333](../../base/wine-patches/0333-gdi32-print.patch)
把答卷量过的成功错误码和空闲调用放在对应的入口。StartDoc、TextOut、EndPage、AbortDoc 成功清零，EndDoc 成功留下 87。
空闲时只对打印 DC 直接答，不再进 NtGdiEndDoc、NtGdiAbortDoc、NtGdiStartPage。以下是 64 位输出节选。
`mode_copy` 按 dmSize+dmDriverExtra 复制后用复制品查能力。

```text
Print/default	1 00000000
Print/pdf	default=1 attr=00000240 status=00000000 priority=1 typeRaw=1 processor=1
Print/open	1 00000000
Print/properties	1 0000007a
Print/papers	84 0000007a
Print/merge	1 0000007a
Print/merged	spec=1025 driver=1 size=220 extra=0 fields=00012d03 paper=1 width=2159 length=2794 orientation=2 copies=3 color=2 duplex=1 dpi=600,600 scale=100 bin=15 collate=1 tt=3
Print/endpage_idle	-1 00000057
Print/enddoc_idle	1 deadbeef
Print/abort_idle	1 deadbeef
Print/startpage_idle	-1 00000006
Print/mode_copy	1
Print/forms_short	0 0000007a
Print/forms	1 deadbeef
Print/forms_count	84
Print/portrait	1
Print/setabort	1 deadbeef
Print/queryband	0 deadbeef
Print/sample_Flood	0 deadbeef page=1 end=0
Print/nextband	1 deadbeef
Print/band	0 0 5100 6600
Print/abort_calls	62
```

### 从打印 DC 到纸上的点

[0334](../../base/wine-patches/0334-winspool-forms.patch) 让 EnumFormsW 使用同一张纸表。
[0335](../../base/wine-patches/0335-gdi32-emf.patch) 修了记录阶段的两处问题。PathToRegion 会消耗路径，
打印记录取边界时先吃掉它，后面 StrokeAndFillPath 等会报 1003。现在留空边界，路径只给真正的画笔用。
压缩图和 SetPixel 已经记入打印 DC，不再向屏幕要这些像素。图案画刷从创建时留的副本给 EMF 取头和像素。
[0336](../../base/wine-patches/0336-gdi32-mask.patch) 直接问单色掩码的格式。原先从来源 DC 拷到临时位图，
MaskBlt、PlgBlt 返回成功，两个样页的红点却都是 0。改后分别为 32、12140。

[重放器](../../base/crates/host/src/cocoa/pdf.m) 按设备坐标保存路径和裁剪。弧线按射线与椭圆交点定角，区域轮廓先合并再向内描边。
文字按 EmrText 的偏移读，逐组推进，背景、下划线跟着基线转。双格式 EMF+ 用普通 GDI 备份，不重复画。
[位图](../../base/crates/host/src/cocoa/pdf-bitmap.inc) 先验段界、尺寸乘积、颜色表、位域和压缩流，
按三元光栅操作的真值表判断要不要底色。要读底色时在设备像素里重放到本条为止，之前算过的局部图复用。PDF 设备是 600 DPI，
实体设备用它的 DPI。页内别处仍可以搜字。遇到解释不了的绘图、坏长度或越界，转换器不交出 PDF。

[探针](../../tools/nt-answers/print.c) 比第一轮多问 EnumForms、DeviceCapabilities 1～35、纸号和尺寸、ResetDC 转回竖向、
SetAbortProc、QUERYESCSUPPORT 和 NEXTBAND。另做 61 个独立的单页作业，一种画法失败不拖掉其他页。
[验图](../../base/tests/print-pdf.m) 给两个路径仍验 1.pdf 和 2.pdf，给一个目录验 sample-0.pdf 到 sample-60.pdf。
全页洪泛这一份要求文件不存在，另 60 份在 600 DPI 回画左上角的 300×300，按颜色数点。两种位数各 276 行，
答卷和验图分别用 cmp 比过。以下是节选。

```text
pdf1 page1 612.0x792.0 text=1
200,300 rgb=0,0,255
300,500 rgb=255,0,0
650,500 rgb=255,255,255
800,500 rgb=255,0,0
950,500 rgb=255,255,255
180,900 rgb=228,0,26
820,900 rgb=25,0,229
200,1160 rgb=127,255,127
200,1440 rgb=127,127,255
rotated ink=3167
pdf2 page1 612.0x792.0 text=1
pdf2 page2 792.0x612.0 text=1
sample11 red=1 blue=0 black=0 cyan=0
sample14 red=32 blue=0 black=0 cyan=0
sample15 red=12140 blue=0 black=0 cyan=0
sample55 red=25600 blue=0 black=0 cyan=0
sample56 red=25600 blue=0 black=0 cyan=0
sample57 red=64 blue=0 black=0 cyan=0
sample58 red=64 blue=0 black=0 cyan=0
sample59 red=24649 blue=0 black=4 cyan=0
sample60 red=0 blue=0 black=89 cyan=0
text=ABC
samples errors=0
```

### 手写记录和改坏输入

GDI 会把 PolyTextOut 拆开、把 A 转成 W，短字符串也不一定录成 SmallTextOut。
[内存测试](../../base/tests/print-emf.m) 自己写这些记录和假脱机页，不经过队列。
除了量点，还查了 SRCINVERT 那一页的 PDF 资源字典，只有一个 160×160 的图像对象。输入变异包含翻位、改整字、截断，
按变异后的长度单独分配。不是每次变异都会破坏格式。下面是复测命令，在项目根目录运行。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR"/print.XXXXXX)" ASAN_OPTIONS=symbolize=0
nice clang -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror -fsanitize=address \
    base/tests/print-emf.m -framework Foundation -framework CoreGraphics -framework PDFKit \
    -framework ImageIO -o "$CARGO_TARGET_DIR/emf"
"$CARGO_TARGET_DIR/emf"
"$CARGO_TARGET_DIR/emf" --mutate 2>"$CARGO_TARGET_DIR/asan.err"
```

```text
ExtFloodFill bytes=0
ExtFloodFill clipped 120,100 rgb=255,0,0 ok
EMF+ dual 100,100 rgb=255,0,0 ok
EMF+ incomplete bytes=0
partial scans 42,44 rgb=255,0,0 ok
offset bytes=0
overlap bytes=0
RLE overrun bytes=0
tile=160x160 SRCINVERT 80,80 rgb=0,0,0 ok
text=A C text-83 31,32 rgb=255,0,0 ok
text=A C text-84 31,32 rgb=255,0,0 ok
justified background 145,32 rgb=255,0,0 ok
underline 80,60 rgb=0,0,0 ok
text=A C text-96 31,32 rgb=255,0,0 ok
text=A C text-97 31,32 rgb=255,0,0 ok
text=ABC text-108 31,32 rgb=255,0,0 ok
text=ABC text-109 31,32 rgb=255,0,0 ok
checks=81 errors=0
seed=03342026 cases=30000 accepted=7335 rejected=22665
```

两次退出码都是 0，没见 AddressSanitizer 报错。这只覆盖这个种子和这些样本。

### XPS 和 Direct2D，只查现状

依据是微软 StartXpsPrintJob、Print Ticket API、PrintManager、ID2D1Device::CreatePrintControl 和工作目录内已打补丁的 Wine。
下表中的回退指底座是否替调用者重试。没有运行浏览器、Office 或 WPF 程序，不能据此断定某一版本的应用自己会不会重试。

| 路径 | 现在答什么 | 失败和回退 |
|---|---|---|
| StartXpsPrintJob、StartXpsPrintJob1 → IXpsPrintJob | Wine 的 xpsprint.spec 两个入口都是 stub，没有作业和流。只查源码，没启动这个调用。 | 直接调用会进 Wine 未实现函数异常，不能指望拿到可供重试的 HRESULT。只走 XPS 的打印失败，底座没有转 GDI。 |
| PTOpenProvider、PTOpenProviderEx | prntvpt/main.c 通过 OpenPrinterW 打开设备。虚拟设备版本 1 实测 S_OK，PTCloseProvider 也是 S_OK。普通入口的版本不为 1 时源码答 E_INVALIDARG。 | 能打开提供者不代表能转换或提交。这里没有 GDI 重试。 |
| PrintTicket 和 DEVMODE 互转 | 两向实测 0x80070057。prntvpt/ticket.c 的 initialize_ticket 第二次 GetPrinterW 给空的 needed，现有 winspool 返回 87，单独问也相同。 | 依赖票据的这一步失败。调用者可自行改用 DocumentProperties 和 GDI。 |
| PTGetPrintCapabilities | 给内存流写最小票据再调用，实测 0x80040154。解析路径会用 CoCreateInstance 创建 DOMDocument30，未单独追踪每个 COM 类。 | 在得到能力 XML 之前失败，不自动改问 DeviceCapabilities。 |
| Windows.Graphics.Printing.PrintManager | RoGetActivationFactory 实测 0x80040150。combase/roapi.c 打不开 WinRT 登记根键时走 REGDB_E_READREGDB。 | 取不到工厂，纯 WinRT 路径到此为止。桌面调用者要另有 GDI 路径才行。 |
| ID2D1PrintControl | 查了 [0167](../../base/wine-patches/0167-d2d1-print.patch)、0172 和本地 device.c、rest_print.h。参数有效时 CreatePrintControl 成功，AddPage 保留关好的命令列表，第一次 Close 只设 closed 并答 S_OK。 | **优先处理这一条**。从未把页面交给 document_target，调用者还会以为成功，连按失败重试的机会也没有。 |

64 位临时探针只打开已核对的虚拟设备，用内存流，不建作业。第一次测试用的精简 winspool 漏导出了 IsValidDevmodeW，
补进同一份 Wine info.c 的原函数后重测。以下用 openPT、convert、reverse、getcaps、closePT 分别指 PTOpenProvider、
PTConvertDevModeToPrintTicket、PTConvertPrintTicketToDevMode、PTGetPrintCapabilities、PTCloseProvider。

```text
RoInitialize(RO_INIT_MULTITHREADED) 00000000
RoGetActivationFactory(id,&IID_IUnknown,(void **)&object) 80040150
openPT(all[j].pPrinterName,1,&h) 00000000
CreateStreamOnHGlobal(NULL,TRUE,&s) 00000000
CreateStreamOnHGlobal(NULL,TRUE,&c) 00000000
convert(h,m->dmSize+m->dmDriverExtra,m,2,s) 80070057
IStream_Write(s,xml,sizeof(xml)-1,&n) 00000000
reverse(h,s,0,2,&n,&dest,NULL) 80070057
getcaps(h,s,c,NULL) 80040154
Print/get_null_needed	0 00000057
closePT(h) 00000000
```

### 构建范围和限制

0332～0336 在已含 0330、0331 的目录副本里依次用 patch -f -p1 打过，结果和编译输入逐个 cmp 一致。
两种 MinGW 对 winspool 的 keainie.c、info.c 和 gdi32 的 dc.c、text.c、emfdc.c 跑了 -Wall -Werror -fsyntax-only。
运行测试时在本目录另编 gdi32 的 C 文件，临时导入库用 Wine 的接口表和链接所需符号，winspool 只链 keainie.c、
OpenPrinterW 的转接和 IsValidDevmodeW。用目录里的运行时、x86_64 dev 底座，i686 和 x86_64 探针均设显式输出。
完整 Wine 和正式打包没编，没验交互面板。没有运行会找目录外运行时的 scripts/check.sh、scripts/check-base.sh。
在 base 下查了 cargo fmt --all --check、x86_64-apple-darwin 的 base-host --lib clippy -D warnings 和打印单测。
沙盒拒绝了 nice 调优先级和底座跨进程放句柄，原程序自己继续，未提权。第 53 种是有意问的全页洪泛。

```text
test print::tests::cancel_and_raw ... ok
test print::device::tests::ipp_papers_and_margins ... ok
test print::tests::spool_calls ... ok
test print::device::tests::default_and_modes ... ok
test result: ok. 4 passed; 0 failed; 0 ignored; 699 filtered out; finished in 0.00s
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座：打印读不出 EMF 第 53 种记录
```

- ExtFloodFill 要读连通区域。现在只做裁剪范围小于整页、至多 400 万像素的实色复制，超出就拒绝整份作业。
  不裁剪的 Letter 600 DPI 有 3366 万像素。普通图和单块局部光栅各限 3200 万像素，一页的回放缓存限 6400 万像素。
- 这一轮的单格式 EMF+ 只做 Clear 和显式像素单位下的实色 FillRects、FillEllipse。后续已接[画刷、路径、多边形和世界变换](print-plus.md)。
  EMF 双格式按标记信任 GDI 备份，不验证两份内容语义是否相同。
- 直接来的 ExtTextOutA、PolyTextOutA 只做西欧单字节。复杂文字的塑形、双向排版、纯字形号的可搜索性没有保证。
  ETO_PDY 和多行文字的背景、下划线还没有逐字形对答。调色板索引画刷、任意来源变换、负源宽高、压缩图分段扫描、
  三角渐变等仍有缺口。没有逐项验证全部光栅码、映射模式和裁剪交错的组合。
- EnumFormsW 只实现一级。DeviceCapabilities 扫过 1～35，没依据的编号仍答 -1，不拿探针自己的答案充当真机值。

### 请真 Windows 再答

1. 用更新后的 print.c 在 32、64 位各跑一次。仍只允许名称、驱动和 PORTPROMPT: 都相符的虚拟 PDF，所有作业显式给文件。
   请保留完整答卷，特别是 84 项纸号和尺寸顺序、EnumForms 数量、DC 1～35、复制 DEVMODE、ResetDC、SetAbortProc 调用次数、
   NEXTBAND 的矩形和单页样本返回值。原卷只量到 64 位。
2. 分别只改 dmColor、dmDuplex、dmPrintQuality、dmDefaultSource，和同时改这些项相比，合并是否仍保留原值。
   还需单问默认 A4 的地区，不能从 Letter 一份推断。
3. 在同一份 GDI 作业中组合裁剪、带间距文字、RLE 和掩码，再核实成功错误码、局部像素和字能否搜索。
   没有询问不带 lpszOutput 的保存或取消，这轮也不运行这种题。

交付时 git add 被沙盒拒绝，停在暂存这一步，未改用别的索引，未提权、提交或推送。改动留在工作目录。

```text
fatal: Unable to create '<草稿夹>/b/.git/index.lock': Operation not permitted
```

## 第三轮，新式打印，B177，2026-12-27

依据是微软 ID2D1Device::CreatePrintControl、ID2D1PrintControl::AddPage 和 Close、D2D1_PRINT_CONTROL_PROPERTIES、
IPrintDocumentPackageTargetFactory、IPrintDocumentPackageStatusEvent、IConnectionPoint、Print Schema Framework 和 Keywords、
Print Ticket API、XmlLite、[MS-EMF]、[MS-EMFSPOOL]，以及 [ADR 0334](../adr/0334-base-print.md)。
上一轮表里的 PrintControl 只保存列表，Close 不出作业。本轮把交付放到 Close。**没问过真 Windows，没跑完整的 PE 调用链。**
全程禁印、无窗口，未列举、记录或访问 Mac 的真实打印队列。

### 从一页到一份作业

- [0480](../../base/wine-patches/0480-winspool-package.patch) 和 [print.rs](../../base/crates/host/src/print.rs)。
  有输出流的作业用单独的开始、结束和取件入口，普通 EndDocPrinter 不能把它交给队列。用同一份 WritePrinter、页状态和 PDF 转换器。
  先核实全部页，再把成品取到 PE 侧写 IStream 并 Commit。流短写或提交失败报错，调用者的流可能已收到部分字节。
  没有指定流才走原来的 StartDocPrinterW 和 EndDocPrinter。虚拟设备沿用选文件流程。
- [0481](../../base/wine-patches/0481-prntvpt-package.patch)。由 prntvpt 的 WINE_REGISTRY 资源登记目标工厂。
  一份目标限一个控制器，作业号来自底座开始作业时返回的编号。通过连接点发出开始、逐页和结束通知，最多同时 16 个订阅者。
  锁内只复制订阅节点和增加内部引用。取消能在通知里调用，发布前接受取消，发布开始后拒绝。没有实现连接点枚举。
  默认 DEVMODE 直接问 DocumentPropertiesW，避开 GetPrinterW 的空长度指针。用 XmlLite 读流，禁止 DTD，不再激活 DOMDocument30。
  支持纸号、方向、份数、颜色、双面。先用作业票据，再用本页票据覆盖页级选项。命名纸用标准关键词，表里没有的纸号用私有名称。
  互转保存请求值，提交时仍按设备能力合并。虚拟 PDF 的份数不复制成重复页面，实际队列的整份选项取首页。
  能力 XML 只覆盖这五项。没做完整命名空间校验、任意自定义纸、冲突求解、缩放、分辨率或纸盒的往返。
- [0482](../../base/wine-patches/0482-d2d1-print.patch)。AddPage 同步重放已关闭的列表，保存 EMF 后释放列表引用。
  按每英寸 96 DIP 和设备 DPI 写坐标。没有显式票据纸号时用 AddPage 的宽高，票据指定方向时调整宽高顺序。
  有纸号时输出介质取设备纸表，绘图仍裁到 AddPage 的区域。实色矩形、线和简化的几何路径留作矢量。
  有原文的普通字形串写 ExtTextOutW，简单字形保留推进量，复杂排版、竖排和字体替换不能保证逐字等价。
  必须光栅化时取单条命令或配对图层的包围盒，按 rasterDPI（省略属性时 150）画到透明 BGRA，读回写 EMR_ALPHABLEND。
  普通网格从关好的三角形表建路径，渐变网格和特效用已有重放器。单块每边至多 16384、共 3200 万像素。
  不能取边界、无法重放、读回失败或超限就报错。非默认混合、像素单位、部分遮罩和图层内 Clear 暂不支持。
  首次失败保留到 Close。空作业按失败处理，未关闭就释放不发布。
- [0483](../../base/wine-patches/0483-xpsprint.patch)。目标不公布 XPS 类型，GetPackageTarget 答 E_NOINTERFACE。
  StartXpsPrintJob 和 StartXpsPrintJob1 清空输出、答 E_NOTIMPL，由应用决定是否重试 GDI。没有改 WinRT PrintManager。

### 量到的范围

工作目录没有可启动的 ntdll.dll。用 [无设备测试](../../base/tests/print2d.sh) 从重新打好补丁的源码副本中取函数。
[作业测试](../../base/tests/print-package.c) 用单线程替身检查状态、回调中取消、短写和第二页失败。
[票据测试](../../base/tests/print-ticket.m) 用 NSXMLDocument 提供读事件，两种纸、两个方向、两种份数、两种颜色、三种双面设置共 48 组，
另验最小票据的能力 XML 和坏根。没有执行 Wine 的 XmlLite 或注册流程，不能据此声称原先的两个 HRESULT 已在完整环境消失。

[重放测试](../../base/tests/print2d.m) 从列表记录开始，用测试类型替代设备、字体查询和画刷，实际执行补丁的重放循环、记录写入和底座 pdf.m。
另一份用手写 GDI EMF，基线在 (400,600) 设备像素，600 DPI。PDFKit 检查每页文字和逐字位置，Core Graphics 每点取四个样本量红矩形四边。
另一个样页给已画好的透明块，检查 PDF 图像对象大小和块外文字。**没有实际调用打印 DC、D3D11、局部光栅器或 COM 工厂。**

以下是最后一轮输出。时间从构造第一张列表到取回 20 页 PDF，含逐页写记录和 Quartz 转换，未计磁盘写入、验图、PE 进程或显卡。
Apple getrusage 的进程峰值从 6,766,592 到 13,041,664 字节，增加约 5.98 MiB。一次测量，不是每份作业的独占内存。
旧 Close 没有 PDF 产物，没有同口径的改前耗时。

```text
jobs=7 success=1 empty=1 second_page_error=1 callback_cancel=2 short_write=1 bad_ticket=1
roundtrip=48 capabilities=5 bad_root=rejected
20 pages ms=9.99 peak_before=6766592 peak_after=13041664 pdf_bytes=18833
image=40x20
red=48.00,96.00 72.00x36.00
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
```

0480～0483 依次用 patch -f -p1 打到工作目录给的对应模块副本，include/Makefile.in 先补 0102 已加的那行。逐文件按字节比过。
两种 MinGW 用 Wine 的 include、msvcrt 和各自 WIDL 生成的头编目标文件，-Wall -Werror，关掉 Wine 原代码的格式和嵌套初始化括号警告。
两种 windres 编了 prntvpt.rc。两种位数都链接了探针，没有链接整套 DLL。以下为节选。

```text
i686 dlls/winspool.drv/keainie.c ok
x86_64 dlls/winspool.drv/keainie.c ok
i686 dlls/prntvpt/schema.c ok
x86_64 dlls/prntvpt/schema.c ok
x86_64 dlls/prntvpt/package.c ok
i686 dlls/prntvpt/package.c ok
x86_64 dlls/d2d1/device.c ok
i686 dlls/d2d1/device.c ok
x86_64 dlls/d2d1/mesh.c ok
i686 dlls/d2d1/mesh.c ok
i686 dlls/d2d1/command_list.c ok
i686 dlls/xpsprint/job.c ok
x86_64 dlls/d2d1/command_list.c ok
x86_64 dlls/xpsprint/job.c ok
```

base 下 cargo fmt --all --check、原生 base-host --lib 的 Clippy -D warnings 和新脚本 shellcheck -S warning 通过。
原生、x86_64-apple-darwin 的打印单测都跑到流作业、取消、错用普通结束入口、第二页截断。忽略的是原来的手动内存题。
扩到 --lib --tests 的 Clippy 停在已有的文字测试。全仓检查脚本会找本目录外的运行时，没有运行。
沙盒拒绝 nice 调优先级，原命令自行继续，未另外调优先级或提权。

```text
test print::tests::package_stream ... ok
test result: ok. 15 passed; 0 failed; 1 ignored; 0 measured; 678 filtered out; finished in 0.06s
test result: ok. 15 passed; 0 failed; 1 ignored; 0 measured; 790 filtered out; finished in 0.05s
error: using `chunks_exact` with a constant chunk size
   --> crates/host/src/calls/paint/bitmap/text.rs:547:34
nice: setpriority: Operation not permitted
```

### 复测和真机题

在项目根目录，WINE_SRC 指向打完补丁的源码树。无设备脚本输出验图程序路径。同一份 [print2d.c](../../tools/nt-answers/print2d.c)
在真 Windows 和配套底座都能用。真 Windows 只在默认设备已经是 Microsoft Print to PDF 时跑，核对端口和驱动，其他情况跳过，不改默认设备。
请在有显卡的 Mac 上用同一次完整构建的 BASE 和 NTDLL，后者是 x86_64 的 ntdll.dll。禁印开关和独立目录都要保留。

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/print2d-home.XXXXXX")"
export TMPDIR="$(mktemp -d "$CARGO_TARGET_DIR/print2d-tmp.XXXXXX")"
sh base/tests/print2d.sh "$WINE_SRC"
(cd base && nice cargo test --offline -j 4 -p base-host --lib print::)
nice make -j 4 -f - <<'MAKE'
all: x86_64 i686
.PHONY: all x86_64 i686
x86_64 i686:
	$@-w64-mingw32-gcc -Wall -Werror -O2 -static tools/nt-answers/print2d.c -o target-cx/print2d-$@.exe -ld2d1 -ld3d11 -ldxguid -luuid -lole32 -lgdi32 -lshlwapi -ldwrite -lprntvpt -lwinspool -lpsapi
MAKE
for a in x86_64 i686; do
    "$BASE" --ntdll-start "$NTDLL" "$CARGO_TARGET_DIR/print2d-$a.exe"
done
# CHECK 设成上面无设备脚本输出的 check 完整路径。
find "$KEAINIE_HOME" -type d -name 'keainie-print2d-*' -exec "$CHECK" '{}/gdi.pdf' '{}/d0.pdf' \;
```

**没问过**：请在真 Windows 分别跑 print2d-x86_64.exe 和 print2d-i686.exe，保留各步 HRESULT、状态次序、作业号是否非零、页计数、
二次 Close 和关闭后 AddPage 的结果。case 0 是 20 页，1 空作业，2 坏页票据，3 坏作业票据，4 加页后取消，
5 同页画半透明层、三角形和模糊效果，指定 192 DPI。另问 A4、横向、三份、黑白、短边双面的票据往返及坏根。
输出在 Windows 临时目录新建的 keainie-print2d-* 子目录。探针先建文件流，所以失败后可能有零字节文件。
底座上请核对 gdi.pdf 与 d0.pdf 是否都为 20 页、Letter、字能选、最大偏差不超过一点，另看 d5.pdf 三处局部图和图外文字。
真 Windows 如未输出 PDF，请记录实际格式和返回码，不自动重试到任何其他设备。

暂存时沙盒拒绝创建索引锁，停在这一步。没有改用其他索引、提权、提交或推送。以下把目录前缀缩成相对路径。

```text
fatal: Unable to create '.git/index.lock': Operation not permitted
```

## 第四轮，B177，2026-12-27

依据是 [64 位](../../tools/nt-answers/print2d/windows-2025.txt)和 [32 位](../../tools/nt-answers/print2d/windows-2025-32.txt)
真 Windows 的原卷、[GDI 合并结果](../../tools/nt-answers/print/windows-2025.tsv)、微软 DocumentPropertiesW 和 PrintDocumentPackageStatus。
两卷各 163 行，含 30 条通知。给定的改前底座记录两种位数各 152 行，含计时和 END。

### 通知和票据

- [0484](../../base/wine-patches/0484-prntvpt-status.patch) 按 case 0 在每次 AddPage 写完后、返回前通知一次。
  文档和页从 0 数，累计数从 1 数，状态 E_PENDING。交付成功后才发完成。空作业也取内存作业号，立即中止，
  文档和页为 -1，Close 和失败通知都报 80520114。case 4 的 Cancel 先标记，Close 报 8007003f，取消通知本身报成功。
  回调里取消由收页方收尾。通知不持订阅锁。底座在收尾函数内同步通知，真机终态可晚于 Close 返回，没模拟线程调度。
  case 2、3 的坏页票和作业票按整张忽略，读到一半也不会改掉原设置。
- [0485](../../base/wine-patches/0485-prntvpt-mode.patch) 只在 PTConvertPrintTicketToDevMode 把票据格式错误转为 8007000e。
  [原题](../../tools/nt-answers/print2d.c) 给的是黑白 1、短边双面 3。DC_DUPLEX 为 0，DC_COLORDEVICE 却为 1，
  DM_COLOR 也在支持字段里。能印彩色不能推出能切换黑白。DC_COPIES 为 1，往返仍保留 3 份。
  真机 print/merged 和 print2d/mode 的这三项相同，所以转回时调用驱动的 DocumentPropertiesW，
  复用 [Caps::merge](../../base/crates/host/src/print/device.rs)。有可选颜色和双面的设备仍能保留请求值。
  只有最终结果的实测，不能断定真机在哪一向改了值。要分辨，请另问转出的 XML 中这两项，以及直接给黑白、短边双面的 XML 时的返回值。
- 两份改前记录的 case 5 都在 AddPage 报 80004001。[d2dprops](../../tools/nt-answers/d2dprops/windows-2025.tsv)
  给的默认高斯模糊是标准差 3、均衡、软边。原来的边界和着色器两处都拒绝这个组合。
  [0486](../../base/wine-patches/0486-d2d1-default-blur.patch) 按 [d2dround2](../../tools/nt-answers/d2dround2/windows-2025.tsv)
  的 GaussianBlur/1，每侧扩 11。用这两种格式的稀疏样点拟合总和为 1 的对称核。下列最后一行是
  `python3 -B tools/nt-answers/d2dmodel.py` 的最大分量差，依次为 BGRA8 和 RGBA16F。是拟合样本的 CPU 复算，没验整图或 GPU。

### 验证范围

用 patch -f -F 0 -p1 在目录内的 Wine 副本上重打三份补丁，与编译输入逐文件相同。两种 MinGW 都编过三个目标文件，
按 small.txt 的库用 -Wall -Werror -O1 -static 链接了探针。按第三轮的环境变量跑 base/tests/print2d.sh，
只用内存作业、XML 读取替身和手写列表，20 页为无设备重放。全程无窗口，未接触真实队列。输出节选如下。

```text
i686 prntvpt/package.c ok
i686 prntvpt/schema.c ok
i686 d2d1/effect.c ok
x86_64 prntvpt/package.c ok
x86_64 prntvpt/schema.c ok
x86_64 d2d1/effect.c ok
jobs=9 pages=20 empty=80520114 cancel=8007003f callback_cancel=2 bad_ticket=2 short_write=1 second_page_error=1
roundtrip=48 capabilities=5 bad_root=rejected fixed=9,2,3,2,1
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
GaussianBlur/1 2 0.00592
```

[小题](../../tools/nt-answers/small.sh) 两种打印都强制 KEAINIE_BASE_PRINT_TEST=1。探针不再计时，每份作业有自己的事件和通知表，
失败和取消也等终态。真机原卷不改，计分时把同一作业的通知按原顺序放到末尾，逐字比对，包括探针的 END，END 不计分。
两种位数各登记 163 为目标。工作目录没有 ntdll.dll，没有在新底座实跑这两卷，也没验 d5.pdf。
配套运行时可用 `tools/nt-answers/small.sh "$BASE" "$RT" "$CARGO_TARGET_DIR/print-small" print.c print2d.c` 复查。
全仓检查会访问目录外的运行时，未运行。沙盒拒绝 nice 调优先级，原命令自行继续，未提权。

### GDI 忙时少行

按 [test-small.sh](../../tools/nt-answers/test-small.sh) 用替身复现了两轮共用输出目录时的撞名。第一轮写完 275 行，计分前让第二轮
截短同名 print.raw，写到第 225 行暂停。第一轮读到半份并删文件，第二轮打开失败，沿用旧的 print.txt。改前两轮都只数到 225 行。
现在程序、临时输出和分数按轮隔开，先打开本轮分数再把结果移到原位置。打印退出失败在 .err 记退出码和最后一行，收尾成功也不计半份。
以下用同一份真机答案当替身输出，只测脚本。单轮内的不同参数本来就分目录，未复现单轮忙时掉分，缺当次 .err 和原始输出，不能确认同因。

```text
小题 1 份，一样 225 行；退步：  print.c（225，上回 268）
print.raw: No such file or directory
小题 1 份，一样 225 行；退步：  print.c（225，上回 268）
小题 1 份，一样 275 行，没有退步；多对了，把 small.txt 的数改上去：  print.c（275，上回 268）
小题 1 份，一样 275 行，没有退步；多对了，把 small.txt 的数改上去：  print.c（275，上回 268）
nice: setpriority: Operation not permitted
nice(5) failed: operation not permitted
```

ShellCheck 和 test-small.sh 通过，后者也检查通知倒序和退出码 124 必须报退步。两种位数的真机卷按作业分开通知后相同，
用替身回放给脚本，scores.tsv 的新题两行如下。

```text
print2d.c	163	163
print2d.c	163	163
```

暂存时沙盒拒绝创建索引锁，停在这一步。没有提权、换索引、提交或推送。以下省去工作目录前缀。

```text
fatal: Unable to create '.git/index.lock': Operation not permitted
```
