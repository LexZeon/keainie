# 单格式 EMF+ 打印渐变和纹理文字（B177）

微软 [EmfPlusDrawString](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/ae7927c3-e416-4069-a9b8-3200113d6c41) 和 [Graphics::DrawDriverString](https://learn.microsoft.com/windows/win32/api/gdiplusgraphics/nf-gdiplusgraphics-graphics-drawdriverstring) 都接收画刷。[MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) 的 EmfPlusDrawString、EmfPlusDrawDriverString 都可以引用画刷号。之前[图表文字](print-label.md)和[逐字定位](print-driver.md)只接受实色。即使画刷已能画图形，同一把画刷用来写标题也会使整份作业没有 PDF。

## 轮廓和画刷

[回放器](../../base/crates/host/src/cocoa/pdf-plus.inc)继续按标志区分内联颜色和对象号，检查字体、格式和画刷各自的对象类型。只有渐变和纹理需要走轮廓。双格式仍走普通 EMF 备份。

- 据 Apple Core Text 的 CTLineGetGlyphRuns、CTRunGetPositions、CTFontCreatePathForGlyph，[排版文字](../../base/crates/host/src/cocoa/pdf-plus-text.inc)逐行取实际字体和位置，包括替代字体，显式定位的字按每个原点取轮廓。复用[普通 EMF 的轮廓处理](print-outline.md)，沿用每页一百万个路径元素的上限，含异或重放。确有墨迹但拿不到轮廓仍拒绝交页。
- 据 Apple Quartz 2D 的 CGContextClip，先保留外层 GDI 路径，所有行和批次汇成一条路径，一次按非零环绕裁剪。没有墨迹就跳过画刷。撤掉文字纵轴翻转，保留排版框、容器和页面变换，按世界坐标铺[纹理](print-texture.md)或[横向渐变](print-gradient.md)。这两类字在 PDF 中是轮廓，不能按原文搜索。实色字仍由 Core Text 直画。
- 首次对照发现错切灰度页上三点不同，都在镜像接缝。改用覆盖整行的一段渐变后差异消失。另造一页直接反算颜色，原来彩色、灰度各漏 74 点。据微软 WrapMode 和 Apple [Quartz 2D Gradients](https://developer.apple.com/library/archive/documentation/GraphicsImaging/Conceptual/drawingwithquartz2d/dq_shadings/dq_shadings.html)，FlipX 和 FlipXY 的相邻段在端点同色。[渐变回放](../../base/crates/host/src/cocoa/pdf-plus-gradient.inc)在核过每页 65536 个色标间隔的额度后，将可见镜像段按奇偶正放或倒放，共用接点，一次绘制。图形和文字共用。若极近的色标舍入后重合或建不成合并表，仍逐段画，可能有接缝。首尾异色的普通重复平铺仍按段画。

## 2026-12-29 内存实测

[print-emf.m](../../base/tests/print-emf.m) 原卷两架构各 checks=3955 errors=0。终卷分别编入 77ffd1dee 的 pdf.m、pdf*.inc 和本轮文件。每轮 arm64、x86_64 两份输出经 cmp 相同。改后 arm64 加 -fsanitize=address,undefined 和 UBSAN_OPTIONS=halt_on_error=1，输出也相同。

~~~text
改前
text brush 0/0/0/0/0/1 bytes=0
first=143,39 want=ff0000 got=ffffff bad=74 text brush seam 100,100 rgb=155,0,100 FAIL
first=143,39 want=4c4c4c got=ffffff bad=74 text brush seam 100,100 rgb=58,58,58 FAIL
checks=4482 errors=320
改后
text brush replay 68,90 rgb=124,127,251 ok
bad=0 text brush seam 100,100 rgb=153,0,102 ok
bad=0 text brush seam 100,100 rgb=57,57,57 ok
checks=4482 errors=0
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
~~~

新增 527 项。200 张参照页用普通 EMF 文字路径作剪区，再用同一画刷画大矩形。100 张对应排版文字，另 100 张各对照字形号和查表字符。交叉五种世界变换、五种画刷变换、两类画刷、彩色和带裁剪的灰度。300 对各查 300×300 点，每通道容差 20，全部 bad=0。另有 18 张文字页检查空行、字形回退、剪区、同号替换、跨三批、外层路径和异或。以上 318 张测试页均从零字节恢复。另两张验接缝，一张验近色标与复用，六份坏记录拒绝交页。最后一行是离线 Direct2D。

[gdipdriver.c](../../tools/nt-answers/gdipdriver.c) 用初编宿主和 rt 同进程录制。32、64 位各得 --brush 六行、--brush-emf 四页和原 --emf 两页，三份分别经 cmp 一致。两种宿主各读两种位数的页，只包假脱机页头页尾。原实色页仍能抽出 H。新页原先都报 text brush file bytes=0，改后如下。前两行是渐变，后两行是纹理。按两行或四个字格数墨迹，检查红蓝两色、过深和越界。直接绘图使用透明底，PDF 回读使用白底，未做两者逐点比较。

~~~text
ink=678,440,0,0 red=241 blue=658 bad=0 text brush file 0,0 rgb=255,255,255 ok
ink=228,69,228,69 red=143 blue=243 bad=0 text brush file 0,0 rgb=255,255,255 ok
ink=678,440,0,0 red=557 blue=561 bad=0 text brush file 0,0 rgb=255,255,255 ok
ink=228,69,228,69 red=294 blue=300 bad=0 text brush file 0,0 rgb=255,255,255 ok
~~~

底座直接画六组都报 maxAlpha=128，包括三个同原点的字。没把底座结果当作真 Windows 答案。重叠时的透明度、反向轮廓相消和真机录制方式待核，见[真机题](questions-for-windows.md#self-b-083b177)。本轮未接其他画刷或竖排。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未验跨进程、显卡、实际报表或物理打印。

## 沙盒外复测

在有 rt、wine/src 和空 target-cx 的夜跑树根运行。虚拟队列和预览需要跨进程，print2d.c 需要显卡。另用含纹理标题和旋转渐变标签的真实报表核对字形、字孔和颜色。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-text-brush.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    export KEAINIE_BASE_TRASH_TEST="$work/trash" KEAINIE_BASE_OPEN_TEST=1
    bash night-tools/small.sh glyphs/gdipic.c print.c print2d.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    for b in x86_64 i686; do
        "$b-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -static -O1 tools/nt-answers/gdipdriver.c -lgdiplus -lgdi32 -o "$work/$b.exe"
        for flag in brush brush-emf emf; do
            (cd "$work" && "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$b.exe" "--$flag" > "$b.$flag")
        done
    done
    for flag in brush brush-emf emf; do cmp "$work/x86_64.$flag" "$work/i686.$flag"; done
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" > "$work/$a.log"
        tail -1 "$work/$a.log"
        "$work/check" --driver < "$work/i686.emf"
        "$work/check" --brush-emf < "$work/i686.brush-emf"
    done
    cmp "$work/arm64.log" "$work/x86_64.log"
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
)
~~~
