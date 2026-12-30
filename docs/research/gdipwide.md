# GDI+ 读写高位深 PNG 和 TIFF（B238）

据微软 [WIC 像素格式](https://learn.microsoft.com/en-us/windows/win32/wic/-wic-codec-native-pixel-formats)、
[GDI+ 像素格式](https://learn.microsoft.com/en-us/windows/win32/gdiplus/-gdiplus-constant-image-pixel-format-constants)
和 [wic2 真机答卷](../../tools/nt-answers/wic2/windows-2025.tsv)，48bppRGB 的三个 16 位分量依次是红、绿、蓝。
例如真机 48bppRGB 转 BGRA 的头四个字节是 58 36 14 ff，64bppRGBA 转 BGRA 是 58 36 14 7a。
本库 48 位位图的读点、写点和锁图按蓝、绿、红排列。直接拷整行会换掉红蓝，读入再原样保存又会换回来，单做往返看不出来。

[0751](../../base/wine-patches/0751-gdiplus-wide.patch) 在 GDI+ 和 WIC 交接时调换两个完整的 WORD。
读时在已经填好的行内换，写时另用宽 × 6 字节，写失败也不改调用方的原图。
根据 BitmapData::Stride 和 [WritePixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-writepixels)，
先用宽整数核对每行的字节数、行距和末行偏移，按有符号行距走，只交有效部分。

同一张直接复制的表里还混进三种不同布局。64 位 RGBA 和 CMYK 每点八字节，原来只给每点六字节并把行尾补齐到四字节。
宽 1 时恰好够一个点，却把四个分量当三个用。宽 2 起连一行也放不下。浮点灰度则把浮点数的四个字节直接当成了颜色和透明度。
现在这三种交给现有 WIC 转换器，跟读 64 位 PNG 一样取 32 位 BGRA，TIFF 换页也走这条路。

## 两种位数实测

[gdipwide.c](../../tools/nt-answers/gdipwide.c) 用 WIC 造图，GDI+ 读点、锁图、复制并修改末点，换容器另存，再用 WIC 直接读文件。
反向用正负行距的 48 位内存图单独保存。每次先试限长子流和锁图中保存，再用正常流重试，核原图和填充字节。
按 TIFF 6.0 另造单条带浮点灰度和 CMYK，逐点对照 WIC 直接转 BGRA。四页 TIFF 交替放 RGB 和 RGBA，先逐页往后再往前。

2026-12-29，夜跑树 d12e6bb46，改前改后分别 make -j3 重编 gdiplus，换进 rt。x86_64 与 i686 的 --check 和默认输出各自逐字一致。
下表每列是单个位数。错误计调用失败，错点计成功取值后与期望不符的次数。提前失败的组无法继续检查，两个版本的分母不同。

| 项目 | 组 | 原错误 | 原错点 / 检查次数 | 改后错误 | 改后错点 / 检查次数 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 48 位 TIFF 和另存 PNG | 14 | 0 | 8514 / 10625 | 0 | 0 / 10625 |
| 48 位 PNG 和另存 TIFF | 14 | 0 | 8514 / 10625 | 0 | 0 / 10625 |
| 64 位 TIFF | 14 | 13 | 10 / 10 | 0 | 0 / 4250 |
| 64 位 PNG | 14 | 0 | 0 / 4250 | 0 | 0 / 4250 |
| 内存图写 TIFF | 28 | 0 | 4250 / 4250 | 0 | 0 / 4250 |
| 内存图写 PNG | 28 | 0 | 4250 / 4250 | 0 | 0 / 4250 |
| 四页正反切换 | 28 | 26 | 4380 / 4380 | 0 | 0 / 59500 |
| 64 位 CMYK | 14 | 13 | 5 / 5 | 0 | 0 / 2125 |
| 32 位浮点灰度 | 14 | 0 | 2125 / 2125 | 0 | 0 / 2125 |
| 合计 | 168 | 52 | 32048 / 40520 | 0 | 0 / 102000 |

例如改前的第一点和单独保存的第一点分别为
~~~text
page=0 w=1 gdip=10300c pixel=ff927812
first=9295,78ff,1256,ffff
~~~
改后为
~~~text
page=0 w=1 gdip=10300c pixel=ff127892
first=1256,78ff,9295,ffff
save-png cases=28 errors=0 points=4250 wrong=0 precision=0 changed=0
~~~

两种位数各跑格式转换 1944 组、锁图 19602 组、局部绘制 726 组、旋转 4680 组、属性含换页重入 951 项、调色、枚举、录制和 JPEG 43 项。
wmpfail --plus 的 TIFF 短写、报满各 7 处均未报成功。gdipalpha 各 23，wic 为 349、350，wic2 各 303，达到 small.txt 下限。单跑 wic2 两种位数仍退出 1，均有 `tested=159 bad=14 skipped=4`。
image.c 的九份补丁用 patch -F 0 反打再正打，与实测文件逐字相同。

**范围**　保留底座原有的 48 位存储和编码能力。精度列按底座要求核对低字节。微软文档提到 GDI+ 会降至每通道八位，
真机的具体输出位深、锁图格式、舍入和异常状态见[真机问题](questions-for-windows.md#self-b-043b238)。
没有给 Bitmap::ConvertFormat 增加目标格式。CMYK 沿用[已有近似换算](wic.md)，未校准色彩配置。未验内存耗尽、实际磁盘满和并发修改。
沙盒拒绝跨进程放句柄，只验同进程。

## 沙盒外复测

在备好 Wine 和 rt、有空间的干净夜跑树根运行。重打全套补丁，顺次测两个位数。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1000
    work=$(mktemp -d "$CARGO_TARGET_DIR/wide.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home"
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh gdiplus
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
        for t in gdipwide gdipformat gdiplock gdipturn gdipprops gdipeffect gdipenum gdiprecord wicjpeg; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
        run_case "$a-gdipwide" > "$work/$a.txt"
        run_case "$a-gdipprops" --check --nested
        run_case "$a-gdiplock" --draw --check
        run_case "$a-gdiplock" --reuse --check
        run_case "$a-gdipturn" --stream
        "$a-w64-mingw32-gcc" -O1 -Wall -static tools/nt-answers/wmpfail.c -lole32 -loleaut32 -lwindowscodecs -lshlwapi -luuid -o "$work/$a-wmpfail.exe"
        run_case "$a-wmpfail" --plus
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c wic2.c
)
~~~
