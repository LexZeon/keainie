# 图片编解码（WIC，B154）

## 第二轮，0190～0194

[第二卷 64 位](../../tools/nt-answers/wic2/windows-2025.tsv)和 [32 位](../../tools/nt-answers/wic2/windows-2025-32.tsv)
各有 362 行题。原始整行交集从 193、203 到 243、253。只去掉新建位图行末的 `first` 后，两边都是 **253 → 303**，原来答对的没有丢。
同一格式正反序、不同位数读到的旧内存不一样。保持本地清零，不模仿这个值。[wic.py](../../tools/nt-answers/wic.py) 的
`--score 真答案 本地输出` 只在两边的位图行删这一栏，再按重复次数求交集。`small.sh` 对两卷调用它，原先生成登记表的用法不变。
第一卷原始得分仍为 317、324。去掉这一栏后有效题各 348/349，差 WMPhoto 编码器。32 位答案另含一行 `END`，照 small.sh 旧口径计入，所以底是 348、349。

### 先验查界，再跑坏图

依据 PNG、GIF89a、TIFF 6.0、T.81 和 BITMAPINFOHEADER，[wicfuzz.c](../../tools/nt-answers/wicfuzz.c)
直接拼出五张单像素图。TIFF、JPEG 带 Exif 和 GPS，JPEG 再带 XMP，GIF 有两帧、控制块、注释和应用扩展。
先把 PNG tEXt 键名上限从 79 临时改为 3。四字节的 Note 读不到了，虽然还能取一项未知数据。两种位数都输出如下，随后还原原文件。

```text
png seed frames=1 items=1 text=0 xmp=0
exit=1
```

随机数种子为 0xb1542025，按序号派生。四份里一份截断、一份改长度、两份改一至六处字节，PNG 对仍完整的块重算 CRC。
拒绝坏图允许返回失败。对成功打开的每帧读原像素、转 BGRA、检查写入界限，对容器和帧的块按索引、枚举器两条路取属性，
递归读子目录。原图另查帧数、枚举计数和关键块。份数按调用计，截断等操作可能产生重复输入。

初版在 JPEG 第 279 份卡住。XML 1.0 的元素必须闭合。这里 XMP 最后一个结束标签破损，XmlLite 在同步流尾反复返回同一文字节点。
0192 对这种截断和未结束的注释、处理指令、CDATA 返回错误，也传回实体引用错误。可用 `wicfuzz.exe 1 jpeg 279` 单跑。
测试加了进度监测线程，间隔五秒两次看到同一序号就退出 4。修复前两次试跑没有这个保护。第一份没有记录启动 PID，
第二份按启动时记录的 PID 发停止信号被拒，没改用别的办法，未确认它们退出。计时期间存在额外负载。

0190、0191 在乘法前核算扫描行、像素和 TIFF 向量，限制 GIF 码长、前缀栈、扩展块长度，失败时回收已读属性和待交给下一帧的扩展块。
本地单次预算为图像或图块 128 MiB、单项元数据 16 MiB，超出可能拒绝合法大图。不是整进程上限。
两种位数各 25 万份输出相同，frames 是成功转出的帧数，items 是按索引读到的属性数。一次坏图也可能有多帧。

```text
png seed frames=1 items=1 text=1 xmp=0
png done=50000 frames=7140 items=3993
gif seed frames=2 items=38 text=0 xmp=0
gif done=50000 frames=15068 items=296604
tiff seed frames=1 items=13 text=0 xmp=0
tiff done=50000 frames=9553 items=31040
jpeg seed frames=1 items=16 text=0 xmp=2
jpeg done=50000 frames=16759 items=145246
bmp seed frames=1 items=0 text=0 xmp=0
bmp done=50000 frames=13256 items=0
```

### 像素、短缓冲区和还要问的题

第二卷的 48、64 位整数 RGB/BGR、RGBA/BGRA 取高字节。比如 0x02f1 取 2，而非四舍五入到 3。
预乘先在原位深反算、截断并饱和。正向先把字节扩成重复两次的字，再按透明度整除。13 位小数的定点颜色转到 sRGB 后取高八位。
0194 按第一卷的名称、第二卷的掩码补齐四个 GUID，8 位有 Depth 和 Gain 两项。没有据此添加新的转换对。

```text
Wic2/format_{4c9c9f45-1d89-4e31-9bc7-69343a0dca69}	0 8 1 2 0 0/ff
Wic2/format_{a884022a-af13-4c16-b746-619bf618b878}	0 8 1 2 0 0/ff
Wic2/format_{a5022b24-7109-443b-9948-25b6ed8f39fd}	0 24 3 2 0 0/ff0000 0/00ff00 0/0000ff
Wic2/format_{837d6738-208a-43e0-8995-79ab74407402}	0 32 3 2 0 0/ff000000 0/00ff0000 0/0000ff00
Wic2/64bppPBGRA_32bppBGRA	0 a5,a5 2971b87affffff024281c08affffff12568ec79affff07226699ccaaffff5632
```

两份真答案的 CanConvert 都通过了下列组合，但后续操作答 `88982f8c`（WINCODEC_ERR_INSUFFICIENTBUFFER），像素和哨兵都没动。
源全是 32bppBGRA，目标共 14 个。

| 位深 | 目标 |
|---|---|
| 16 | GrayFixedPoint、GrayHalf |
| 32 | GrayFixedPoint、RGBE |
| 48 | BGRFixedPoint、RGBFixedPoint、RGBHalf |
| 64 | BGRAFixedPoint、PRGBAHalf、RGBAHalf、RGBFixedPoint、RGBHalf |
| 96 | RGBFixedPoint |
| 128 | RGBFixedPoint |

原题给两行，每行间距 160 字节，最后只给有效字节。0193 在 CopyPixels 的短缓冲区检查返回该错误。
原题合并了 Initialize 和 CopyPixels 的结果，尚不能从答案证明具体失败在哪一步，也没测过 Windows 给足末行的行为。
本地两种位数依次跑无参数、all、full。前两次退出 1 是题里把失败算进 bad，full 给足 320 字节并保留哨兵检查。

```text
Wic2/matrix	tested=159 bad=14 skipped=4
Wic2/matrix	tested=6410 bad=14 skipped=0
Wic2/matrix	tested=6410 bad=0 skipped=0
```

还差 59 行，其中 48 行是 CMYK 和四个以上设备色通道。三通道 16 位缩到 8 位按 257 整除。四通道及以上与 CMYK 的前四通道行为相同，
无透明度的多余位置保留哨兵，有透明度的多余位置填零。真机纯红转 CMYK 是 00 fe fe 02，白色转 64 位 CMYK 是 0000 0e00 0600 0000。
简单取补色和黑版不能复现，仍保留近似换算。八个样点无法确定具体配置或插值方法。其他 11 行涉及浮点、半精度、16 位灰、101010、XR 和 RGBE。
例如 64bppPRGBAHalf 转回最后一个蓝分量是真机 0b、本地 0a。

下一次请在真 Windows 上分别记录 Initialize 和 CopyPixels 的返回值，末行给有效长度、少一字节、整行三种，另跑 `wic2.exe full`。
对 CMYK 请记录默认颜色配置的公开名称，测灰阶、各单通道斜坡、只变黑版、只变第五通道，分别对照显式指定颜色配置和未指定的结果。

### 常用转换

按上轮的 `wic2 bench` 预热一次、七次取中位数，4096×4096 每张毫秒。对照是给定源码重编的 0159，两个位数都在测试运行时副本里交替换 DLL，
每轮对调先后，各跑五轮再取中位数。最后又补了 TIFF 分平面临时缓冲、PNG 和 JPEG 的块表、空 GIF 控制块的查界，没动转换代码。
负载波动明显，例如 64 位旧版 BGR → BGRA 五轮是 12.966、12.680、16.051、14.534、10.122，不能把本次差值当成所有机器的提速幅度。

| 转换 | 64 位原版 → 改后 | 32 位原版 → 改后 |
|---|---:|---:|
| BGRA → PBGRA | 18.423 → 6.923 | 14.250 → 6.720 |
| PBGRA → BGRA | 33.451 → 14.864 | 33.330 → 12.661 |
| BGR → BGRA | 12.966 → 2.671 | 10.283 → 2.264 |
| Gray → BGRA | 1.971 → 1.630 | 1.936 → 1.517 |

只加向量换算时 Gray → BGRA 从 1.890、1.983 到 1.992、2.005。最终对模块自有、无映射且输出不重叠的位图直接逐行读，免去中转复制。
其他源照旧调 CopyPixels。按 IsProcessorFeaturePresent 选择 SSSE3，末尾单独处理。两种位数各用临时程序把 256 种分量与 256 种透明度组合，
逐字节对照整数预乘、反算和行尾哨兵。透明度零时反算沿用旧路径保留分量的做法，这点还要问真机。

```text
alpha pairs=65536 directions=2 widths=253..256 bad=0
20 bench runs: pixels OK
5 patches OK
```

### 重跑第二轮

按上文的参数编译，再把 `dlls/xmllite/{x86_64,i386}-windows/xmllite.dll` 也编出来并换进测试副本。wicfuzz 和两卷用相同的库。
用新的 KEAINIE_HOME，打开无窗口模式。每个位数运行 `wicfuzz.exe`、`wic.exe`、`wic2.exe`，再给第二卷分别传入 `all`、`full`、`meta`、`bench`。
用 `patch -p1 -F 0` 从给定源码副本重放 0190～0194，和实测源码逐文件比较相同。没有在真 Windows 上重跑，没跑全仓检查。
未提权。调优先级、跨进程放句柄、向旧复现进程发信号、读取计时统计的限制如下。没有取得内存峰值，也没拦截底层库的每次分配。

```text
nice: setpriority: Operation not permitted
zsh:11: nice(5) failed: operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
zsh:kill:1: kill 76533 failed: operation not permitted
time: sysctl kern.clockrate: Operation not permitted
```

## 第一轮，0150～0159

对照 [Windows Server 2025 的 64 位答案](../../tools/nt-answers/wic/windows-2025.tsv)，三份合起来从 233/598 到 402/598。
单跑 [wic.c](../../tools/nt-answers/wic.c) 无参数，64 位从 178 到 317，按 [32 位答案](../../tools/nt-answers/small32/wic.windows-2025.txt) 从 184 到 323，各 349 行。
两个位数的格式、转换表、读写样图、坏图识别和 GDI+ 都对上了。还差新位图的首字节和 JPEG XR 编码器。组件清单差得更多。

想知道能不能把 WIC 告诉程序的转换都做出来，尤其是灰度和透明度。约定每类改完都重跑，原来对的行一行也不能丢，四对常用转换都不能变慢。
能转必须能取到像素。组件要能用才登记，不能拿登记表代替实现。

## 怎么比

本地 Apple 芯片 Mac，仓库 `d1b52d84`，题目给的底座和打过补丁的 Wine 11.0，没采集机型、系统小版本和当时负载。
给的 `cx-things/our64.txt` 按整行比是 175/349。原版重跑有五行 GDI+ 存盘读回的输出不同，其中 BMP、JPEG、PNG 多对三行，原先对的都还在。
第一次试跑误用了工作区已有的 `target-cx/home`，这次结果作废。另建 `target-cx/wic-home` 后从原版重新跑。
原版 DLL 和同一套编译器重编的未改版分数一样。只替换测试运行时副本里的 DLL。最后再新建一个管理目录重跑，两种位数各三份输出都和表中最后一轮逐字节相同。

去掉行尾回车，取含制表符的整行做集合交集。无参数和 info 的 `Wic/factory` 只计一次。
64 位答案拆开是 349、211、38 行。32 位真答案仅有无参数，另外两份也跑了，两种位数的 info 完全相同，reg 把 64 位的 system32 换成 syswow64 后完全相同。
逐次比较前一版对上的行和这一版对上的行，表内每一步两种位数都没丢行。

| 最后加到哪一份补丁 | 64 无参数 | 64 info 新增 | 64 reg | 64 合计 | 32 无参数 |
|---|---:|---:|---:|---:|---:|
| 原版、重编原版 | 178 | 55 | 0 | 233 | 184 |
| 0150 转换 | 271 | 55 | 0 | 326 | 277 |
| 0151 位图 | 276 | 55 | 0 | 331 | 282 |
| 0152 像素格式 | 297 | 85 | 0 | 382 | 303 |
| 0153 转换器登记 | 297 | 85 | 0 | 382 | 303 |
| 0154 编解码 | 311 | 85 | 0 | 396 | 317 |
| 0155 GIF 透明色 | 315 | 85 | 0 | 400 | 321 |
| 0156 元数据登记 | 315 | 85 | 0 | 400 | 321 |
| 0157 XMP | 315 | 85 | 0 | 400 | 321 |
| 0158 编解码器信息 | 315 | 85 | 0 | 400 | 321 |
| 0159 GDI+ | 317 | 85 | 0 | 402 | 323 |

0151 试过按 GUID 连号整段紧排，64 位 274，32 位 280。40、80 位 CMYKAlpha 两行从对变错，废弃，单独排除后才有表里的结果。

## 像素和位图

[Learn 的原生像素格式](https://learn.microsoft.com/en-us/windows/win32/wic/-wic-codec-native-pixel-formats)给出通道顺序、预乘、整数 sRGB、浮点和定点 scRGB。
按 `converts_*`，80 种互转，另十种只复制自己（Y、Cb、Cr、CbCr、三种 DCT 系数、两种 R10G10B10A2 和 DontCare）。
0150 让 CanConvert 和 Initialize 查同一张布局表。每像素解成四个浮点数，在线性空间用未预乘的 RGB 和透明度，再按目标布局写回。
CMYK 之间、多通道之间单独按通道搬运和变位深，保留黑版和额外通道。常用路径直接处理字节，分块取源图，每块约 256 KiB，至少一行。
锁内只发布初始化结果，调源图、调色板和流都放到锁外。

`load_png_8bppGray` 的红、绿、蓝、804020 对应 127、220、76、82。按线性亮度系数 0.2126、0.7152、0.0722 加权再转回 sRGB 能复现。
固定点用 13 或 24 位小数。无色彩配置时 CMYK 用黑版和三个色量换算，通用多通道和 RGB 互转取前三个位置，多出的目标通道清零。
这些数值细节仍要用第二卷逐字节核实，尤其是无配置的设备色、零透明度、预乘取整、定点极值、RGBE、XR 和调色板最近色。没有实现高级抖动和 ICC 色彩管理。

0151 按 `bitmap_*` 对通用多通道、16 位灰和 48 位 RGB 半精度紧排，其他默认行距对齐到 4 字节，传入的行距照用。
锁的大小只计最后一行的有效字节，24 位 BGR 的 5×3 是 16×2+15。0152 保留底座已经登记好的名称和掩码。
两边 `format_*`、`converts_*` 各 90/90，位图去掉 first 两边各 90/90。连 first 一起比是 59/90、65/90。
例如 112 位六通道带透明度，Windows 64 位首字节是 224，32 位是 136。两份样本不能证明有固定初值，继续清零，避免泄露旧内存。

0154、0155 依据 [BMP 文档](https://learn.microsoft.com/en-us/windows/win32/wic/bmp-format-overview)和读写答案，默认写 BI_RGB，显式启用 V5 才带透明掩码。
BMP 总长算上调色板。GIF 把透明索引写进图形控制扩展。0159 对没有调色板的真彩图用 FixedHalftone252 加透明色，在线性空间找最近一级，样图的 804020 读回 662B00。
两边 load 20/20、save 20/20、sniff 15/15、plus 8/8。64 位实测节选如下。

```text
Wic/bitmap_24bppBGR	0 5x3 same=1 lock=0 stride=16 size=47 first=0
Wic/bitmap_112bpp6ChannelsAlpha	0 5x3 same=1 lock=0 stride=70 size=210 first=0
Wic/sniff_jpeg	88982f61
Wic/load_png_8bppGray	0 png frames=1 get=0 8x8 8bppGray dpi=96,96 convert=0 copy=0 FF000000 FFFFFFFF FF7F7F7F FFDCDCDC FF4C4C4C FF525252 FF525252 FF000000
Wic/save_bmp_8bppGray	0 init=0 frame=0 0,0,0 format=8bppIndexed 0,0,0,0 head=424d7604
Wic/decoder_wmp	0 container=wmp class=0
Wic/encoder_wmp	88982f50 class=80040111
```

## 登记和缺口

照 `wic.c info` 按组件标识比，下面是能枚举到的数量。整行完全相同的只有 85 个像素格式。
0153 让高色深、N 通道和 WMPhoto 转换器共用实际转换路径。0156 和 0158 补元数据签名、块偏移、写入头和已有编解码器的能力查询。
签名状态有 23 行只差 `signed=0` 和 `signed=1`，不冒充签过名。其他还有作者、格式清单、次序等差异。

| 类别 | 本地 / Windows | 缺什么 |
|---|---:|---|
| 解码器 | 11 / 14 | CUR、DNG、Raw |
| 编码器 | 6 / 9 | HEIF、JPEG XL、WMPhoto |
| 转换器 | 4 / 5 | Planar |
| 像素格式 | 85 / 89 | 8 位 Depth，8、24、32 位 Gain |
| 元数据读器 | 17 / 45 | 下列共缺的 26 项，另缺 WebP ANIM、ANMF |
| 元数据写器 | 7 / 43 | 共缺的 26 项，另缺 XMP、PNG tEXt、gAMA、cHRM、hIST 和 GIF 五种 |

读写都缺 App0、App13、SubIFD、Interop、Thumbnail、IPTC、IRB、8BIM 的 IPTC、Resolution Info、IPTC Digest、
XMP Struct、Bag、Seq、Alt、JPEG Comment、Chrominance、Luminance、PNG iTXt、iCCP、sRGB、DDS、
HEIF Primary 和 HDR Image Properties、JPEG XL Animation Properties 和 Frame、Gain Map。
已有的 Unknown、App1、IFD、Exif、GPS、bKGD、tIME 七种写器可在内存编辑，公共的 `MetadataHandler_SaveEx` 仍返回 E_NOTIMPL，不能据此声称可写回文件。

Windows 的 `Reg/` 38 行只有 Raw、JPEG XL 解码器和 JPEG XL 编码器。JPEG XL 的解码器后来有了（见下一节），另两个没有。本地 Wine 靠注册表找内建组件，实际输出 714 行，交集 0。

### WebP、HEIC、AVIF、JPEG XL（2027-01-01，补丁 1061）

客户端的 Windows 自带 WebP、HEIF 的组件，软件拿来就用。原来想带一份 libwebp，后来没带：Mac 自己的 ImageIO 四种都会，
组件（`windowscodecs/mac.c`）把整个文件经一个自有的号交给底座（`host/src/cocoa/images.rs`），解好的像素交回来，成品一个字节不多。

- 扩展名、类型、字节花样、交什么像素格式照真机组件自己说的：WebP 是 RGBA，HEIF、AVIF 是 BGR（透明度不给），JPEG XL 是 24 位 RGB。
- 会动的 WebP 每帧都是合成好的整张。HEIF 里的转向是解码的一部分，像素摆正再交。带着别的色彩配置时给一份颜色上下文，平常的 sRGB 不给。
- 问得到的真 Windows 都没装这几个扩展，开 WebP 答 88982f8b，所以题是自己定的答案（`twenty/pics.c`，图是自己造的）；
  `wic.c` 里问 WebP 的两行拿掉了。默认运行时没有底座，照旧答 88982f8b。
- 没做的：十位、HDR 的 HEIF 只给八位；动画的间隔和循环次数（元数据读器）；HEIF、JPEG XL 的编码器；CUR、DNG、Raw。登在 BACKLOG 的 B334。

JPEG XR 已有 Wine 的 wmphoto.dll（LGPL-2.1-or-later 包装）和 libs/jxr。只查了后者的 LICENSE，没读微软源码。
它是 BSD 两条款式许可，源码保留版权、条款和免责声明，分发二进制也要在随附材料中重现。已能创建单帧解码器，没用真实 JPEG XR 文件验图。
编码端还要接 IWICBitmapEncoder 和 IWICBitmapFrameEncode，核实库的编码入口、格式协商并做双位数往返。

## 元数据和第二卷

依据 [Learn 的元数据查询表](https://learn.microsoft.com/en-us/windows/win32/wic/-wic-native-image-format-metadata-queries)和 reader 的签名、偏移，
保留 Wine 已有的 IFD、Exif、GPS、PNG tEXt、GIF 逻辑屏幕、图像描述、图形控制、应用和注释读器。0157 用 XmlLite 读 XMP 的 rdf:Description 属性和简单子元素，
JPEG APP1 跳过 33 字节头。读流和解析在锁外，成功后才交换结果。尚未覆盖 XMP 数组、结构、写入和 TIFF、PNG 内嵌 XMP。
测过独立 XML 和工厂识别的 JPEG APP1 块，未测整张 JPEG 内嵌 XMP。

[第二卷 wic2.c](../../tools/nt-answers/wic2.c) 的 meta 跑 10 个独立块、4 个工厂识别，两种位数输出相同。
all 对每个答能转的组合，用两行 8 像素调 Initialize 和 CopyPixels，检查行尾和缓冲区后的哨兵。
三个 DCT 和 DontCare 建不成位图，在 all 里另给自定义像素源核对原样复制。下面是本地输出节选，尚无 Windows 第二卷的数值答案。

```text
Wic2/matrix	tested=6410 bad=0 skipped=0
Wic2/meta_Ifd	0 n=1 112=18/6
Wic2/meta_Exif	0 n=1 8827=18/100
Wic2/meta_Gps	0 n=1 1=30/N
Wic2/meta_PngText	0 n=1 Note=30/ok
Wic2/meta_GifComment	0 n=1 TextEntry=30/ok
Wic2/meta_XMP	0 n=2 [http://ns.adobe.com/xap/1.0/] CreatorTool=31/Brush [http://ns.adobe.com/xap/1.0/] Label=31/Blue & Red
Wic2/container_xmp	0 same=1 n=1
```

第一轮结束时计划在真 Windows 两种位数各跑两次不带参数的 wic2.exe。它正反序建位图，问四种未登记格式的通道掩码、BGRA 到各格式及转回的首行字节、元数据类型和值。
本地默认模式两边都是 `tested=159 bad=0 skipped=4`。要另取 32 位第一卷的 info 和 reg 才能给这两项打分。

## 4096×4096 每张用时

`wic2.exe bench` 在建好源图和转换器后用 QueryPerformanceCounter 量 CopyPixels。预热一次，随后七次取中位数，单位毫秒。每格依次是 64 位、32 位，四对首像素前后一致。

| 转换 | 原版 DLL | 原版同参数重编 | 0150 | 0159 |
|---|---:|---:|---:|---:|
| BGRA → PBGRA | 36.132 / 129.346 | 24.567 / 102.730 | 15.130 / 14.825 | 14.841 / 14.202 |
| PBGRA → BGRA | 73.141 / 111.402 | 108.159 / 89.205 | 26.664 / 34.486 | 25.792 / 32.205 |
| BGR → BGRA | 28.139 / 105.500 | 27.744 / 30.630 | 10.924 / 17.103 | 10.158 / 10.177 |
| Gray → BGRA | 13.027 / 24.637 | 13.249 / 15.664 | 2.021 / 1.890 | 1.943 / 2.023 |

## 重跑

按 [wic.c 的题头](../../tools/nt-answers/wic.c) 编两卷，32 位把编译器换成 i686-w64-mingw32-gcc。
在已有补丁之后顺序打 [0150 到 0159](../../base/wine-patches/)，用 `patch -p1 -F 0` 在原文件副本重放，逐文件比较和实测源码相同，输出 `10 patches OK`。
测试构建缺 FreeType 开发文件，配置选 `--without-freetype`，仅构建下列模块。PE 编译参数为 `-g0 -O2`，32 位另加 `-msse2 -mfpmath=sse`。
从项目根目录开始，以下假定测试构建目录已配置，rt 是底座副本，测试程序已按位数命名放在 target-cx 下。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/wic.XXXXXXXX")"
cd "$CARGO_TARGET_DIR"
nice make -C build -j 4 dlls/windowscodecs/{x86_64,i386}-windows/windowscodecs.dll \
    dlls/gdiplus/{x86_64,i386}-windows/gdiplus.dll
for arch in x86_64 i386; do
    cp build/dlls/{windowscodecs,gdiplus}/"$arch"-windows/*.dll "rt/lib/wine/$arch-windows/"
done
run_wic() {
    nice "$PWD/rt/bin/keainie-base" --ntdll-start "$PWD/rt/lib/wine/x86_64-windows/ntdll.dll" "$@"
}
for bits in 64 32; do
    run_wic "$PWD/wic$bits.exe" >"final.$bits.main"
    for mode in info reg; do run_wic "$PWD/wic$bits.exe" "$mode" >"final.$bits.$mode"; done
    run_wic "$PWD/wic2$bits.exe" >"final.$bits.more"
    for mode in all meta bench; do run_wic "$PWD/wic2$bits.exe" "$mode" >"final.$bits.$mode"; done
done
```

沙盒拒绝调优先级和跨进程放句柄，未提权，未重试这些操作。命令本身继续执行并给出上面的输出。没有跑全仓检查和真实 Windows。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```
