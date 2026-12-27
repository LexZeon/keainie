# 图片编解码（WIC，B154）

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
Wic/decoder_webp	88982f8b class=80040154
Wic/decoder_wmp	0 container=wmp class=0
Wic/encoder_wmp	88982f50 class=80040111
```

## 登记和缺口

照 `wic.c info` 按组件标识比，下面是能枚举到的数量。整行完全相同的只有 85 个像素格式。
0153 让高色深、N 通道和 WMPhoto 转换器共用实际转换路径。0156 和 0158 补元数据签名、块偏移、写入头和已有编解码器的能力查询。
签名状态有 23 行只差 `signed=0` 和 `signed=1`，不冒充签过名。其他还有作者、格式清单、次序等差异。

| 类别 | 本地 / Windows | 缺什么 |
|---|---:|---|
| 解码器 | 8 / 14 | CUR、DNG、HEIF、JPEG XL、Raw、WebP |
| 编码器 | 6 / 9 | HEIF、JPEG XL、WMPhoto |
| 转换器 | 4 / 5 | Planar |
| 像素格式 | 85 / 89 | 8 位 Depth，8、24、32 位 Gain |
| 元数据读器 | 17 / 45 | 下列共缺的 26 项，另缺 WebP ANIM、ANMF |
| 元数据写器 | 7 / 43 | 共缺的 26 项，另缺 XMP、PNG tEXt、gAMA、cHRM、hIST 和 GIF 五种 |

读写都缺 App0、App13、SubIFD、Interop、Thumbnail、IPTC、IRB、8BIM 的 IPTC、Resolution Info、IPTC Digest、
XMP Struct、Bag、Seq、Alt、JPEG Comment、Chrominance、Luminance、PNG iTXt、iCCP、sRGB、DDS、
HEIF Primary 和 HDR Image Properties、JPEG XL Animation Properties 和 Frame、Gain Map。
已有的 Unknown、App1、IFD、Exif、GPS、bKGD、tIME 七种写器可在内存编辑，公共的 `MetadataHandler_SaveEx` 仍返回 E_NOTIMPL，不能据此声称可写回文件。

Windows 的 `Reg/` 38 行只有 Raw、JPEG XL 解码器和 JPEG XL 编码器。这三个未实现，没登记。本地 Wine 靠注册表找内建组件，实际输出 714 行，交集 0。
WebP 只做坏头识别。Wine 的 libs、配置、底座依赖和 Rust 锁文件没找到可给两种 PE 用的 WebP 解码库。候选是 libwebp（BSD-3-Clause），动画还需 demux。
引入前要核对所选版本的 COPYING、PATENTS、固定版本和校验值，两个位数都要编，保留声明。这轮没下载。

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

下一步在真 Windows 两种位数各跑两次不带参数的 wic2.exe。它正反序建位图，问四种未登记格式的通道掩码、BGRA 到各格式及转回的首行字节、元数据类型和值。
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
