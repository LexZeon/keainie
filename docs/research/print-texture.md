# 打印单格式 EMF+ 的纹理（B177）

据微软 [MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) 的 EmfPlusHeader，单格式文件没有普通 GDI 备份。[0765 的录制](gdiptexture.md)能把纹理写进画刷和笔。但打印时，[位图回放](print-image.md)只认独立的图片，画刷和笔只认实色。碰到一块平铺的背景或一条带图案的线，整份 PDF 都拿不到。

## 从图案到纸面

- 据 EmfPlusPen、EmfPlusBrush、EmfPlusTextureBrushData 和 EmfPlusTextureBrushOptionalData，[读笔](../../base/crates/host/src/cocoa/pdf-plus.inc)按字段标志读到虚线表末尾，剩余部分交给和独立画刷相同的读取函数。实色仍须恰好 12 字节。纹理按标志取六个浮点数，余下整段交给原有 EmfPlusImage 读取函数。画刷和笔不占第二个图片编号。
- 据微软 [WrapMode](https://learn.microsoft.com/windows/win32/api/gdiplusenums/ne-gdiplusenums-wrapmode) 和 [TextureBrush](https://learn.microsoft.com/windows/win32/api/gdiplusbrush/nl-gdiplusbrush-texturebrush)，[拼图](../../base/crates/host/src/cocoa/pdf-plus-image.inc)先按作业转灰，保留预乘透明度。横翻、竖翻或同时翻时，把相邻的镜像拼成一个周期。小图再成倍复制完整周期，尽量把两边都拼到至少 64 点，避免一像素一条命令。画刷坐标先变到世界，再变到纸面。从裁剪外框往左、往上取整，负坐标也从正确的周期开始。
- 据 Apple Quartz 2D Programming Guide 的 Paths、CGContextReplacePathWithStrokedPath，先按线宽、线帽、接角和虚线取描边轮廓，再裁剪和平铺。画刷矩阵不会拉粗线条。区域先在设备坐标下剪好，仍按当次世界变换贴图。保存恢复不回滚对象。局部异或用 [pdf-bitmap.inc](../../base/crates/host/src/cocoa/pdf-bitmap.inc) 重画，图块和临时画布计数交还原页，[pdf.m](../../base/crates/host/src/cocoa/pdf.m) 在页尾清零。

## 2026-12-29 内存实测

[print-emf.m](../../base/tests/print-emf.m) 手写假脱机记录，调用内存转换器，CGPDFDocument 在 600 DPI、300×300 白底回读。改前包含 4a41d24c5 的 pdf.m 和相邻四份 inc，改后只换包含路径。下面是每个架构的输出节选。改前两份、改后两份分别用 cmp 比过。arm64 加 -fsanitize=address,undefined 和 UBSAN_OPTIONS=halt_on_error=1 的结果也与普通版相同。

~~~text
改前
enlarge texture 3/5/5 bytes=0
texture XOR bytes=0
texture format 7 bytes=0
texture pixel bytes=0
checks=726 errors=159
改后
bad=0 enlarge texture 3/5/5 100,100 rgb=255,255,255 ok
bad=0 texture XOR 100,100 rgb=128,255,127 ok
bad=0 texture format 7 100,100 rgb=0,255,0 ok
bad=0 texture pixel 100,100 rgb=255,127,127 ok
bad=0 texture dual 100,100 rgb=255,0,0 ok
checks=726 errors=0
~~~

- 原有 544 项。新增 159 张单格式正常页，改前全部零字节。另有 1 张双格式页仍走 GDI 和 22 张拒绝页，含截短矩阵、坏图、错标志、过密图案、超额图块和错位虚线表。正常页中 156 张逐点核对（含双格式），每架构 1404 万点，每通道容差 20。椭圆另用四页各验一点。
- 144 张组合页为四种平铺 × 六种画刷矩阵 × 六种画法。逐点按纸上位置反推原图，不读回放器拼出的图块。矩阵含原大、平移、直角旋转、放大、反射和错切。画法含两块相接的矩形、多边形、路径、区域、矩形描边和自定虚线。放大页沿用上一轮的回读设置，关闭阅读端平滑。
- 另验同号替换与异或、原大一像素铺整页、七种原像素格式和 PNG、JPEG。九种格式都用平移后的区域，外层 GDI 仍能填完自己的路径。
- 初版用 CGContextDrawTiledImage，首批 96 张有 54 张不符，含放大混色和描边错行。改为整块放置后首批通过。新增错切的 24 张又发现斜边拼缝透出纸色，放大后的期望值也要按纸上点的中心反推，不能先在世界坐标舍去小数。倾斜且跨块时现在先按 CGContextGetClipBoundingBox 在原图分辨率拼出剪区，再一次变换整张。
- 按[内存复测](print-plus.md#范围和复测)第一段，只筛 print::，保留 --include-ignored 和单线程。两架构各 `21 passed; 0 failed; 0 ignored`。离线 Direct2D 输出如下。

~~~text
jobs=9 pages=20 empty=80520114 cancel=8007003f callback_cancel=2 bad_ticket=2 short_write=1 second_page_error=1
roundtrip=48 capabilities=5 bad_root=rejected fixed=9,2,3,2,1
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
~~~

## 边界和沙盒外复验

仅限显式像素页面。图块每页最多放 65536 次，含重画。相邻图块线距至少 1/16 个设备点。拼周期计入图片额度，斜边拼接计入局部回贴额度，各自单图 3200 万点、每页累计 6400 万点。这些是本地限制。未接 Clamp、分段对象、图元文件作纹理和显式插值。非整格、任意角度的取色尚未与真机核对。[真机题](questions-for-windows.md#self-b-069b177)仅用两种 MinGW-w64 编过。

开工时 target-cx 已有 1940 MiB，未另建完整 Windows 家。未跑真实文档、显卡和打印机。在有 rt、wine/src 和足够空间的干净夜跑树根运行下段复测虚拟打印，核 print.c 不低于第三列、print2d.c 两份各 163 行，再查预览和取样。cmp 只比底座两个位数。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/texture.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    bash night-tools/small.sh print.c print2d.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipprinttile.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        (cd "$work" && timeout --foreground 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe") > "$work/$a.txt"
        cat "$work/$a.txt"
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
)
~~~
