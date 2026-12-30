# 打印单格式 EMF+ 的位图（B177）

据微软 [MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) 的 EmfPlusHeader，单格式没有 GDI 备份。[GDI+ 回放](gdipembed.md)已能读嵌图，但打印另走一遍 EMR_COMMENT。原来遇到第一个图片对象就停，整份 PDF 都拿不到。

## 从记录到纸面

- 据 EmfPlusImage、EmfPlusBitmap、EmfPlusPalette 和 [GDI+ 像素格式](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-constant-image-pixel-format-constants)，[读取图片](../../base/crates/host/src/cocoa/pdf-plus-image.inc)先核正行距和实际数据长度。1、4、8 位索引从高位起，逐点检查调色板下标。24 和 32 位 RGB 按不透明处理。32 位 ARGB 先乘透明度，PARGB 已经乘过。黑白作业对预乘分量转灰，保留透明度。
- 压缩图从流里取宽高。与[普通 GDI 位图](../../base/crates/host/src/cocoa/pdf-bitmap.inc)共用 PNG、JPEG 起止标记检查和 Quartz 数据提供者。先验尺寸，再展开成 RGBA。单图每边至多 65536、一张至多 3200 万点、一页累计至多 6400 万点，均为本地限制。对象换号重用也不返还额度。
- 据 EmfPlusObject、EmfPlusDrawImage、EmfPlusDrawImagePoints 和 [Graphics::DrawImage](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-graphics-flat)，画图时核对图片和可选的属性对象。来源框只接图内整数像素。矩形和三点的目标都可用浮点或短整数，三点还可用有符号 Integer7 位移。左上到右上、左上到左下分别决定横轴和纵轴。按 Apple Quartz 2D Programming Guide 的 Bitmap Images and Image Masks 和 CGImageCreateWithImageInRect，从左上裁出来源图再定位，保留斜放和旋转。
- [回放器](../../base/crates/host/src/cocoa/pdf-plus.inc)跨注释保留图片，同号替换或图结束时释放。沿用世界变换、页面缩放和[图内裁剪](print-area.md)。图形状态恢复不回滚对象，双格式仍只画 GDI 备份。局部异或重画背景时也能读到图片。

## 2026-12-29 内存对照

[print-emf.m](../../base/tests/print-emf.m) 手写 EMF+ 记录，内存生成 PDF，用 CGPDFDocument 画回 600 DPI 的 300×300 白底。原版取 7d07059ec 的 pdf.m、pdf-bitmap.inc、pdf-plus.inc、pdf-plus-clip.inc 放在同一目录，终卷只换包含路径。改前和改后都用 cmp 对过 arm64、x86_64 的输出。每个架构的节选如下。

~~~text
改前
enlarge 7/4/0 bytes=0
native 7 bytes=0
picture turn XOR bytes=0
checks=544 errors=104
改后
bad=0 enlarge 7/4/0 100,100 rgb=255,0,0 ok
bad=0 enlarge 7/4/1 100,100 rgb=76,76,76 ok
bad=0 native 7 100,100 rgb=0,0,0 ok
bad=0 picture turn XOR 100,100 rgb=255,255,0 ok
picture shear 110,160 rgb=0,0,255 ok
checks=544 errors=0
~~~

- 原卷 399 项。新增 104 张单格式正常页，改前全是零字节。另验 1 张双格式页和 40 张拒绝页。101 张逐点核每通道误差不超过 20，每架构共 909 万点。斜放另用 4 张各取一点，检查四个色块。
- 90 张放大页覆盖九种图片、五种定位、彩色和带裁剪的灰度。初测一位图行距误写成 5，改成对齐后的 8。另有 60 张在阅读端平滑放大后，色块边缘混色。只在这组放大页回读时用 kCGInterpolationNone，核对像素所属色块，不断言阅读器默认插值和 Windows 相同。
- 默认阅读设置下，9 张原大页各从同一对象取两个不同的长方形，第二处另剪掉一列，保留外层 GDI 路径再填红。PNG 分四色验上下方向，JPEG 为纯红。另有同号替换后旋转叠异或、双格式备份。拒绝页含越界选区、短行距、错号、失效引用、无穷坐标、截短记录和图片特效。
- arm64 加 `-fsanitize=address,undefined` 和 `UBSAN_OPTIONS=halt_on_error=1`，整卷与普通版输出相同。按[内存页复测](print-plus.md#范围和复测)第一段运行，单测只筛 `print::`（不跑会移除无窗口标记的 quiet_guest_streams）。两个架构各 `21 passed; 0 failed; 0 ignored`。离线 Direct2D 输出节选如下。

~~~text
jobs=9 pages=20 empty=80520114 cancel=8007003f callback_cancel=2 bad_ticket=2 short_write=1 second_page_error=1
roundtrip=48 capabilities=5 bad_root=rejected fixed=9,2,3,2,1
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
~~~

## 边界和沙盒外复验

限显式像素单位。负行距、分段图片、图片特效、图外平铺、显式插值和像素偏移、非整数来源框仍拒绝。[取样题](questions-for-windows.md#self-b-068b177)仅用两种 MinGW-w64 编过。未验真实文档、真 Windows、打印机或显卡。

本树已有近 1.9 GiB 构建和测试文件，没另起完整 Windows 环境。请在有 rt、wine/src 和足够空间的干净夜跑树根复验虚拟打印。看 print.c 各组是否达底、print2d.c 两份是否各对 163 行，再看预览和取样输出。cmp 只比较底座两个位数。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/image.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    bash night-tools/small.sh print.c print2d.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipprintimage.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        (cd "$work" && timeout --foreground 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe") > "$work/$a.txt"
        cat "$work/$a.txt"
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
)
~~~
