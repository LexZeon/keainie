# 单格式 EMF+ 打印 16 位图（B177）

微软 [MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) 的 EmfPlusBitmap 在原始位图中给出格式、行距和像素。EmfPlusImage 既能独立贴图，也能嵌在 EmfPlusTextureBrushData 中，画笔也能带这种画刷。单格式没有普通 GDI 备份。[上轮读图](print-image.md)已接索引图和 24、32 位图，遇到下列三种格式会在读对象时终止，整份 PDF 没有输出。

## 取色

据微软 [GDI+ Pixel Format Constants](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-constant-image-pixel-format-constants) 和 [wic2 真机答卷](../../tools/nt-answers/wic2/windows-2025.tsv) 的 16bppBGR555、16bppBGR565、16bppBGRA5551 转 32bppBGRA，[plus_raw](../../base/crates/host/src/cocoa/pdf-plus-image.inc) 从小端字的低五位取蓝，向上取绿、红。五位补高三位，六位补高两位。例用 [wic2.c](../../tools/nt-answers/wic2.c) 第一行的第二点 25 36。

| 格式 | 最高位 | 绿 | 真机 BGRA | 送给 Quartz 的预乘 RGBA |
| --- | --- | --- | --- | --- |
| RGB555 | 忽略 | 五位 | 29 8c 6b ff | 6b 8c 29 ff |
| RGB565 | 红的最高位 | 六位 | 29 c7 31 ff | 31 c7 29 ff |
| ARGB1555 | 一为不透明 | 五位 | 29 8c 6b 00 | 00 00 00 00 |

按 Apple Quartz 2D 的预乘格式，透明点四通道都清零。沿用[图片](print-image.md)和[纹理](print-texture.md)的正行距、核长度、转灰、镜像和按页计数。未改普通 EMF 的位域取色。真机答卷覆盖相同位布局的 WIC 转色，GDI+ 的绘制和插值另列[真机题](questions-for-windows.md#self-b-084b177)。

## 2026-12-29 内存实测

[print-emf.m](../../base/tests/print-emf.m) 原卷 arm64 和 x86_64 各 checks=4482 errors=0。终卷分别包含 2b0231ef5 的 pdf.m、pdf*.inc 和本轮文件，两个架构改前、改后各自用 cmp 核对输出相同。arm64 加 -fsanitize=address,undefined 和 UBSAN_OPTIONS=halt_on_error=1，终卷和外部页输出与普通版相同。

~~~text
改前
packed 21005 decoded=0 bad=0
enlarge packed 1/1/1/0 bytes=0
packed tile 2/3/5 bytes=0
checks=4638 errors=135
改后
packed 21005 decoded=65536 bad=0
packed 21006 decoded=65536 bad=0
bad=0 enlarge packed 1/1/1/0 100,100 rgb=16,130,24 ok
packed 61007 decoded=65536 bad=0
bad=0 packed tile 2/3/5 100,100 rgb=255,255,255 ok
checks=4638 errors=0
~~~

- 三种格式各遍历 65536 个位型，用奇数行宽、带补齐的正行距。解码后直接对照四通道，五位分量乘 33 除 4、六位乘 65 除 16，均向下取整。这里是按位布局推算的全量自测，真机每种只有八个样点。
- 60 页黑底图片，交叉五种记录写法、整图和局部、彩色和裁剪灰度，三点图另转直角。72 页白底纹理，交叉四种平铺、矩形、多边形、路径、区域、实线和虚线。用 CGPDFDocument 在 600 DPI 下逐页查 300×300 点，逐通道容差 20，放大时关闭阅读端平滑，132 页均从零字节到 bad=0。另拒绝 21 份截短、行距或尺寸错误、未知格式和负行距的记录。
- [gdipembed.c](../../tools/nt-answers/gdipembed.c) 以 GdiComment 写入手工构造的单格式记录，GetEnhMetaFileBits 取出整页。为限制目录占用，用上轮 target-cx/b083/bin 的宿主和本树 rt 生成。32、64 位的 --packed-emf 各 15 页，--packed 各 483 行，--check 各三行，分别经 cmp 一致。--packed 每种格式五种写法各 16 组，按真机色值构造独立 ARGB 参照图，逐条回放和整图绘制各比 240 次。--check 是原卷。
- 两架构旧转换器读 32 位的 15 张原页全部返回零字节。新转换器分别读两种位数的页，只包假脱机头尾，15 页逐点全对。共用的十六进制读入也复测了上轮两种位数的六张文字页。下列最后一行是离线 Direct2D。

~~~text
draw=0 failed=0 wrong=0
draw=1 failed=0 wrong=0
errors=0 blank=0 guard=0 cuts=0 accepted=0
errors=0 blank=0 guard=0 cuts=66240 accepted=0
packed file 0/0 bytes=0
bad=0 packed file 0/0 5,6 rgb=57,33,90 ok
bad=0 packed file 1/0 5,6 rgb=156,146,90 ok
bad=0 packed file 2/0 5,6 rgb=57,33,90 ok
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。仅验同进程。未验真 Windows、真实报表、跨进程打印或显卡。不接负行距、16 位灰度、跨记录分段或小数来源框。

## 沙盒外复测

在带 rt、wine/src 和空 target-cx 的夜跑树根运行。复建宿主再跑虚拟打印、预览和显卡卷。另取使用 16 位插图和透明纹理的实际报表，检查打印预览和 PDF 中的图案、图边及透明处。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-packed.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    export KEAINIE_BASE_TRASH_TEST="$work/trash" KEAINIE_BASE_OPEN_TEST=1
    bash night-tools/small.sh print.c print2d.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    for b in x86_64 i686; do
        "$b-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipembed.c -lgdiplus -lgdi32 -o "$work/$b.exe"
        for flag in packed-emf packed check; do
            (cd "$work" && "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$b.exe" "--$flag" > "$b.$flag")
        done
    done
    for flag in packed-emf packed check; do cmp "$work/x86_64.$flag" "$work/i686.$flag"; done
    tail -3 "$work/i686.packed"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" > "$work/$a.log"
        tail -1 "$work/$a.log"
        "$work/check" --packed-emf < "$work/i686.packed-emf"
    done
    cmp "$work/arm64.log" "$work/x86_64.log"
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
)
~~~
