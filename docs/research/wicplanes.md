# WIC 读分平面 TIFF（B154）

据 TIFF 6.0 的 PlanarConfiguration、RowsPerStrip、StripOffsets 和 TileLength，分平面图把各色样本各存一份。
条带从上往下数，末条只存图中剩余的行。分块图的边块仍补到块宽和块高。两种布局每个平面的每行都从新字节开始。
微软 [CopyPixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels)
允许反复取局部矩形。输出通道次序按 [WIC 原生像素格式](https://learn.microsoft.com/windows/win32/wic/-wic-codec-native-pixel-formats)
和 [wic2 真机答卷](../../tools/nt-answers/wic2/windows-2025.tsv)，沿用同样位深的交错图所报格式。

## 最后一行串色

例如 17×19 的 RGB 图，每色八位，每条六行。最后一条每个平面只有 17 字节。
旧版依次读到偏移 0、17、34，却去偏移 0、102、204 找红绿蓝。CopyPixels 答成功，绿蓝取自没有填过的位置。
这张图按六个矩形先后取首行、末行、首行、整图、内部选区和右下角，最后一行共被查 35 次，改前 35 次全错。
GDI+ 的逐点读图也受影响。错点数取自本次实测，旧缓冲区的内容不固定。

[0753](../../base/wine-patches/0753-wic-tiff-planes.patch) 只改 windowscodecs 的 libtiff.c。

- 用实际行数和每平面行宽核对解码字节数。只暂存一个平面，读完就写到输出块的对应分量。块和临时平面各自仍受原有的 128 MiB 上限约束。
- 每色 1、4 位的 RGB 和 RGBA 按行从高位展开到八位。8 位灰度带透明度复制灰度到三色，透明度单写。16、32 位按原精度搬运，CMYK 保留黑版。
- 先撤掉旧块坐标，所有平面都成功才登记新坐标。这样末平面报错后重取旧块会重新解码。交错图沿用原来的展开方法。没有添加锁或回调。

## 两种位数实测

夜跑树 b4f83a4ec。用树内 wine/src 和 wine/build，分别把改前、改后 libtiff.c 用 make -j3 编入两种位数的 windowscodecs.dll，去调试信息后换进 rt。
另对这一文件的 0154、0190、0573、0741、0753 五份补丁先反打再正打，patch -F 0，改前和改后各 cmp 一致。没有读取树外的 Wine 源码。

[小题](../../tools/nt-answers/wicplanes.c) 直接拼小端 TIFF，按坐标另算期望分量。12 种宽度从 1 到 33，覆盖字节、半字节和 16×16 块的边界。
测未压缩、PackBits、RGB、RGBA、预乘色、灰度带透明度、CMYK 和浮点。每次只给到最后一行的有效末字节，核对前后及行间填充。
截断题去掉最后一个平面的最后一字节，先读首行，再读出错行，最后重取首行。这里检查单个失败块没有写到输出，不保证跨块的大矩形能撤回先前已成功的部分。

x86_64 与 i686 的默认输出及 --check 汇总各自逐字相同。下表为每个位数，错点按检查次数计，读取失败的组不计未查到的像素。

| 输入和入口 | 组 | 改前错误 | 改前错点 / 检查次数 | 改后错点 / 检查次数 |
| --- | ---: | ---: | ---: | ---: |
| 多条，每色至少 8 位 | 264 | 0 | 18744 / 135300 | 0 / 135300 |
| 多条，每色 1、4 位 | 96 | 96 | 0 / 0 | 0 / 49200 |
| 分块 | 360 | 96 | 0 / 135300 | 0 / 184500 |
| 单条 | 180 | 48 | 0 / 67650 | 0 / 92250 |
| 交错存储对照 | 360 | 0 | 0 / 184500 | 0 / 184500 |
| GDI+ 读 RGB、RGBA | 48 | 0 | 1740 / 13224 | 0 / 13224 |
| 截断后重读 | 48 | 0 | 0 / 1392 | 0 / 1392 |

改后每种位数各 1356 组，660366 次检查，调用错误、错点、改到填充处都是 0。截断题的一条原始输出如下。

~~~text
cut=17 b=8 n=3 photo=2 alpha=0 w=17 rows=6 planes=1 pack=0 fmt=6fddc324-0c 00000000 80004005 00000000 hr=00000000 wrong=0
~~~

## 大图

--large 用 PackBits 写两条等高的 4096 像素宽 RGBA 图，每平面每条颜色不同。来回取两条的末行共八次，逐字节核对。
用 QueryPerformanceCounter 只量 CopyPixels，略去头一次，取余下七次的中位数。旧版每平面都按四色合计大小预留，新版按单色大小留一份。
下表的临时量按分配参数算，不含另存的输出块、libtiff 内部用量和进程其他内存。没有量常驻内存。

| 每条行数 | 临时量，旧 → 新 | 64 位，毫秒 | 32 位，毫秒 |
| --- | --- | --- | --- |
| 768 | 48 → 3 MiB | 13.369 → 5.352 | 25.050 → 6.328 |
| 2304 | 144 MiB 超限 → 9 MiB | 8007000e → 15.804 | 8007000e → 18.838 |

大条旧版第一次就失败，没有耗时可比。新版两份均为 `hr=00000000 reads=8 bad=0`。单轮内存流的数不能推到看图软件打开磁盘文件的总耗时。

## 回归与范围

两种位数各通过高位深题 168 组、照片属性含重入 951 项、分批保存 51 组和 TIFF 写流 143 个故障点。
小题按匹配行数计，wic 349、350，wic2 各 303，gdipalpha 各 23。原有的 wic2 差异未动，`tested=159 bad=14 skipped=4` 这行和真机相同。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。
没测大端文件、其他压缩、真实扫描仪输出或内存分配失败。白为零的灰度带透明度仍未接。真 Windows 接受哪些布局、具体格式和错误码见[待答题](questions-for-windows.md#self-b-045b154)。

沙盒外在备好工具、wine 和 rt 的干净夜跑树根执行，重打全套补丁。比旧库时用相同的题和旧树，--check、--large 预期非零，分别保留输出。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1000
    work=$(mktemp -d "$CARGO_TARGET_DIR/planes.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home"
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh windowscodecs gdiplus
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$work/"
    for f in ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    run_case() {
        (cd "$work" && timeout --foreground 45 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$1.exe" "${@:2}")
    }
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/wicplanes.c -lgdiplus -lwindowscodecs -lole32 -luuid -o "$work/$a-planes.exe"
        run_case "$a-planes" >"$work/$a.txt"
        run_case "$a-planes" --check
        run_case "$a-planes" --large
        for t in gdipwide gdipprops wicsource wmpfail; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
        done
        run_case "$a-gdipwide" --check
        run_case "$a-gdipprops" --check --nested
        run_case "$a-wicsource" --check
        for opt in --single --tiff; do run_case "$a-wmpfail" "$opt" --reenter; done
        run_case "$a-wmpfail" --plus
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" wic.c wic2.c gdipalpha.c
)
~~~
