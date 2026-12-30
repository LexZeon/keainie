# JPEG 保存质量和短写（B233）

据微软 [Setting JPEG Compression Level](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-setting-jpeg-compression-level-use)、
[Encoder.Quality](https://learn.microsoft.com/dotnet/api/system.drawing.imaging.encoder.quality)、
[JPEG Format Overview](https://learn.microsoft.com/windows/win32/wic/jpeg-format-overview) 和
[WICJpegYCrCbSubsamplingOption](https://learn.microsoft.com/windows/win32/api/wincodec/ne-wincodec-wicjpegycrcbsubsamplingoption)，
GDI+ 给的是一个 0～100 的 ULONG，WIC 给的是 0～1 的单精度数。两条路最后都由 windowscodecs 写 JPEG。
从 GDI+ 参数表的桩（用 `tools/wine-checks/stubs.py` 生成） 追到保存入口，发现即使程序知道怎么给参数，也一直按默认值保存。
[旧卷](../../tools/nt-answers/wic.c)问了能不能存和读，没问换质量再存。

## 选项从哪里传

[0599](../../base/wine-patches/0599-jpeg-save.patch) 改 Wine 的 gdiplus/image.c 和 windowscodecs 的 encoder.c、wincodecs_private.h、libjpeg.c。

- GDI+ 按参数号找单个长整数，只给 JPEG 帧的 ImageQuality 赋值。不改其他格式。文件入口调用同一个流入口，实测只用内存流。
- WIC 在初始化帧时读属性包，逐项核类型和读取结果，另记有没有给质量，明确的零不会和未指定混在一起。按 IPropertyBag2::Read 和 VariantClear 的约定，在锁外释放读回的值，包括没采用的数组。写行和提交仍在锁外交给编码库。
- libjpeg 设置默认值之后、开始压缩之前，把合法质量四舍五入到整数百分数，使用基线量化表。按 T.81 附录 B，只有 YCbCr 改亮度的横纵采样因子，色差分量各为 1×1。SuppressApp0 只关 JFIF，仍可写入 Exif。
- 未指定选项时保留原编码库默认值。质量到量化表的具体换算取自本地库，未核真机取整、默认表或逐字节一致性。没改自定义量化表、旋转、异常参数的返回码和 GDI+ 参数目录。[真机补题](questions-for-windows.md#self-b-030b233)另问五个编码器的目录。

## 同图改参数

[新题](../../tools/nt-answers/wicjpeg.c)造 97×65 的 BGR 图和灰度图，颜色在两个方向上都变。WIC 在初始化后把属性包的质量改成 55% 再释放，分首行和其余行写入。
解析 SOF 的尺寸、分量和采样因子，DQT 的两个数是各 64 项的总和，再用 WIC 解成 BGR，算全部 18915 个通道值的绝对误差之和。每种路径前后各测一次默认值。

每个位数各存 32 张。改前和改后分别对过两种位数的完整输出，逐字相同。WIC 彩色和 GDI+ 的同档数值也相同。
改前彩色所有档都是 4283 字节、DQT 1858 和 2779、误差 872416。灰度都是 3749 字节、误差 134607。
改前 `errors=0 checks=43 failed=35`，改后 `errors=0 checks=43 failed=0`。以下为改后数据。

| 质量 | 彩色字节 | DQT | 彩色误差 | 灰度字节 | 灰度误差 |
|---|---:|---|---:|---:|---:|
| 默认 | 4283 | 1858、2779 | 872416 | 3749 | 134607 |
| 0 | 1228 | 16320、16320 | 1112412 | 1137 | 740490 |
| 10 | 1496 | 12560、15105 | 1081315 | 1476 | 637293 |
| 50 | 3139 | 3688、5504 | 935775 | 2940 | 263748 |
| 75 | 4283 | 1858、2779 | 872416 | 3749 | 134607 |
| 90 | 6103 | 736、1110 | 833216 | 5107 | 54903 |
| 100 | 12617 | 64、64 | 824361 | 9965 | 1491 |

质量 90 时分别给 420、422、444、440，改前亮度因子都为十六进制 22。改后为 22、21、11、12，误差依次为 833216、616668、116282、715923。
每组再关 APP0 并写 Exif 方向，读到 `app0=0 exif=1`，像素误差和量化表总和不变。质量拉满仍然有损。

## 大于一块的输出

据 [ISequentialStream::Write](https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-isequentialstream-write)、
[IWICBitmapFrameEncode::Commit](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-commit)，
流报错或写入不足都不能答保存成功。沿用 [JPEG XR 的内存流](wmpfail.md)，给 [wmpfail.c](../../tools/nt-answers/wmpfail.c) 加普通 JPEG 路径。
这里的前后都已经接通质量 100，单独比较写流修补。正常 11060 字节，10 个 1024 字节块，尾块 820 字节。每次只让一个位置报磁盘满，或少收一字节却答成功。后者是故意造的异常。

~~~text
full at=11 bytes=10240 expected=11060 identical=0
full cases=11 hit=11 success=1 later=0 refs_bad=0 split=0
short cases=11 hit=11 success=11 later=55 refs_bad=0 split=0
~~~

原来整块只查有没有写出一个字节，尾块失败只记日志。现在两个地方都核对实写数量，出错记在这一张图的编码器上，沿用库的错误出口，释放换色行，不再写流。
两种位数各跑一遍，再各加 --retry 重试失败的写行或帧提交，均为下列结果。重试若成功也计入 split。未直接测 GDI+ 返回哪个错误码。

~~~text
writes=11 seeks=0 hr=00000000
normal cases=1 hit=0 success=1 later=0 refs_bad=0 split=0
full cases=11 hit=11 success=0 later=0 refs_bad=0 split=0
short cases=11 hit=11 success=0 later=0 refs_bad=0 split=0
~~~

另跑原 JPEG XR 故障 133、133、47 次，均无误报。wicleft 无参数含 CMYK、JPEG 元数据，两边 `errors=0`。
用同一个新家串行跑 wic、wic2，按 wic.py 计分。第一卷 349、350，第二卷各 303/362，和[上一轮](wicpan.md)相同。第二卷都退出 1，矩阵 `tested=159 bad=14 skipped=4` 和两份真机答案相同。

## 集成复测

本地在已有 Wine 工作树补上 0644、0645，make -j3 编两种位数的 gdiplus 和 windowscodecs，换进 rt。
0599 在四个改前文件上以 -F 0 正打与编译源码逐字相同，反打还原。没有重打全套，也未跑整个 wicleft.sh 的大图和变异部分。沙盒拒绝跨进程放句柄，只验同进程。
外面留够编译和测试空间后，在有夜跑工具和 rt 的仓库根执行。另在真实软件里对同一张照片调整质量，保存后重开。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/jpeg.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home"
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh gdiplus windowscodecs
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host --bin keainie-base)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$work/"
    for f in libbase_host.dylib ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    bash tools/nt-answers/wicleft.sh "$KEAINIE_BASE_RT" "$work/keainie-base"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" wic.c wic2.c
)
~~~
