# WIC 按行取大幅黑白、灰度和索引 PNG（B154）

据 [PNG 规范的扫描线和 Up 滤波](https://www.w3.org/TR/PNG/)、微软 [WIC 原生像素格式](https://learn.microsoft.com/windows/win32/wic/-wic-codec-native-pixel-formats)
和 [IWICBitmapSource::CopyPixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels)，
1、2、4 位的样本从字节高位开始排，每行单独补齐。解一行可能需要上一行，调用者可以只要右下角一个点。
[0584](wicpacked.md) 已让小图和隔行图从字节中间取矩形。顺序图仍有两处限制。

- 每像素不足 8 位就进不了分行解码。展开超过本地整图预算 128 MiB，建解码器就报 8007000e。
- 即使放开入口，原先复制一行的字节数是宽度乘以每像素的整字节数，在这三种图上算出来都是零。

[0585](../../base/wine-patches/0585-wic-packed-rows.patch) 保留能整张存下的低位深图，反复读小块仍只解一次。
超过 128 MiB 才按行解，沿用[已有的上限和回读](wicleft.md#分行取图和图标)，展开最多 1 GiB，单行最多 128 MiB。
从流里顺着解到矩形底部，跳过的行也解滤波。要交出的行按位偏移和有效位数调用 0584 的 png_packed_row。
每像素至少 8 位的顺序图仍在超过 16 MiB 时按行复制。读流仍在解码器锁外。

## 四幅顺序图和一份截断流

[造图脚本](../../tools/nt-answers/wicadam.py) 的旧十张图与 ef5858177 重造的结果逐字节相同。
顺序图第一行不滤波，以后每个字节减去上一行同位置的字节。末字节单独清好两行的空位再做差。
[C 题](../../tools/nt-answers/wicadam.c) 按坐标独立排出有效位。四张图都是 16384 行，前三张每行 8193 字节，展开刚过 128 MiB 多 16 KiB。
第四张每行 8192 字节，恰好到整图上限。

每图九次请求含跳行、重复末点、回头读窄长条和空矩形指针取全图。另取末 37 列的全部 703 个连续区间，
从行号 16 起每次前进两行，查连续取行时 libpng 保留的上一行。每次先给少一字节的空间，须失败且缓冲区不动。
再给到末行最后一个字节，逐行查有效位、行后七个字节和缓冲区前一个字节。未用行末空位判真机对错。

## 本轮能认定的结果

用现有 Wine 源码在 0584 后单独反打、重打 0585，patch -F 0，两次 cmp 与各自原稿相同。make -j3 编两种位数，测试题 -Wall -Werror。
用 rt/bin/keainie-base 无头单屏跑原入口，两种位数旧库各过 12/16。64 位把新库摆到题旁，LoadLibraryA 指到这份库，
普通 COM 入口仍过 12/16。没有证据说明 COM 创建 PNG 解码器时也选了这份库。

因此另编临时题，逐次把待测库拷为题旁的 probe-wic.dll，用该库的 DllGetClassObject 取 CLSID_WICPngDecoder 的 IClassFactory，
逐图 CreateInstance 取 IWICBitmapDecoder，再 Initialize 同一批内存流（WICDecodeMetadataCacheOnDemand）。取帧、裁剪、核对都沿用原题。
同一份临时程序换新旧库，64 位和 32 位各从 12/16 到 16/16。旧库两边均有以下输出。

~~~text
rows11 line=125 hr=8007000e
rows12 line=125 hr=8007000e
rows13 line=125 hr=8007000e
rows12-cut line=125 hr=8007000e
passed=12/16
~~~

下表为本轮一次 GetTickCount 差值，含分配和核对，单位毫秒。前三张原来读不了，没有可比耗时。

| 编号 | 格式、宽度 | 64 位旧 → 新 | 32 位旧 → 新 |
|---|---|---:|---:|
| rows11 | 黑白 65537 | 失败 → 984 | 失败 → 1281 |
| rows12 | 2 位索引 32769 | 失败 → 985 | 失败 → 1281 |
| rows13 | 4 位灰度 16385 | 失败 → 968 | 失败 → 1282 |
| rows14 | 2 位灰度 32768 | 438 → 469 | 531 → 547 |

新库各张都答 rects=712。截半 rows12 内存流，两次取末点均失败，答 `rows12-cut failed=2 guards=ok`。
另用 [wicleft.c](../../tools/nt-answers/wicleft.c) 的 24 位顺序 PNG 同法指定解码器，129 MiB 五块、十二次变异各过，
64 位 `png 129MiB rects=5 ms=375`，32 位 `png 129MiB rects=5 ms=469`，各答 `png mutations=12 copied=0`、`errors=0`。
没量峰值内存和频繁逆读耗时。逆读仍从头解，同尺寸换流的颜色表未另核对。截断在哪一步失败[待真机](questions-for-windows.md#self-b-025b154)。

## 沙盒外复测

在带夜跑工具、Wine 构建目录和 rt 的工作目录，先给 target-cx 留 500 MiB 余量。以下会重打全套补丁、换入两种位数的 windowscodecs.dll，
用常规 COM 工厂跑。核对两边各答 passed=16/16 和其余题的 errors=0。本轮未换 rt，未跑这套整合复测。

~~~bash
(
    set -eu
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
    bash night-tools/dll.sh windowscodecs
    bash tools/nt-answers/wicleft.sh rt
)
~~~
