# 打印单格式 EMF+ 的横向渐变（B177）

据微软 [EmfPlusHeader](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/fa7c00e7-ef14-4070-b12a-cb047d964ebe)，单格式图没有完整的 GDI 备份。原先 PDF 回放遇到第一把线性渐变画刷或笔就停下，整份作业没有输出。

## 支持范围

- [EmfPlusLinearGradientBrushOptionalData](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/af50f5e3-e5c2-43ce-b819-d9476e93378e) 明确规定 BrushDataBlendFactorsH 沿水平方向混色。先读可选的矩阵，再按 [LinearGradientBrush::SetBlend](https://learn.microsoft.com/windows/win32/api/gdiplusbrush/nf-gdiplusbrush-lineargradientbrush-setblend) 读位置和终色比例。位置须从 0 严格递增到 1，比例可以往回走。黑白作业先将各点转灰。
- [EmfPlusLinearGradientBrushData](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/55bba6b0-bb57-4545-93f1-4c64f02b0a80) 用对角线描述矩形内的渐变线。底座借用的 GDI+ 读该对象时从横向画刷开始。没有显式横向比例表时，默认方向和预设颜色表先等[真机题](questions-for-windows.md#self-b-070b177)。[附录 A 注 7、13、14](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/55111093-ff77-4fb7-9065-c246a07e42c6) 还单列了竖向比例和保留色的差异。只接两处保留色与首尾色分别相同的记录。
- 据 Apple [Quartz 2D Programming Guide 的 Gradients](https://developer.apple.com/library/archive/documentation/GraphicsImaging/Conceptual/drawingwithquartz2d/dq_shadings/dq_shadings.html)，[画刷](../../base/crates/host/src/cocoa/pdf-plus-gradient.inc)用 CGGradient 保存各点。PDF 不能按点改变透明度，只接统一透明度，画时一次设置。拒绝渐变透明度、伽马校正、Clamp、分段对象和非正宽高。
- [回放器](../../base/crates/host/src/cocoa/pdf-plus.inc)先按图形裁剪。描边先转成外轮廓，笔宽不跟着画刷缩放。再切换到画刷坐标，按剪区的横向范围逐段画。按微软 WrapMode，TileFlipX 和 TileFlipXY 在奇数段反向，含负数。渐变和纹理共用局部矩阵读取、剪区、同号替换和图尾释放逻辑，双格式仍走 GDI。
- 本地限制沿用显式像素页面，表长 2～256 项，每周期垂直于等色线的宽度至少 1/16 个设备点。段号绝对值至多十亿。每个周期按相邻色标间隔数计入每页 65536 次放置限额，含纹理、异或重画。

## 2026-12-29 内存页实测

[print-emf.m](../../base/tests/print-emf.m) 直接构造假脱机页。改前从 15d582e51 取 pdf.m、pdf-bitmap.inc、pdf-plus.inc、pdf-plus-clip.inc、pdf-plus-image.inc，终卷只换包含路径。按[内存页复测](print-plus.md#范围和复测)第一段在两架构编译。改前和改后各自用 cmp 核对两架构输出一致。

~~~text
改前
ramp 0/0/0/0 bytes=0
ramp 3/4/2/2 bytes=0
ramp XOR bytes=0
checks=1060 errors=303
改后
bad=0 ramp 0/0/0/0 100,100 rgb=221,0,34 ok
bad=0 ramp 3/4/2/2 100,100 rgb=37,37,37 ok
bad=0 ramp XOR 100,100 rgb=34,0,35 ok
bad=0 ramp alpha 100,100 rgb=238,127,144 ok
bad=0 ramp limit 100,100 rgb=221,0,34 ok
checks=1060 errors=0
~~~

- 原卷 726 项。新增 300 页为四种平铺 × 五种矩阵 × 三种比例表 × 五种画法。表分别为两点直线、33 点平方曲线采样和三点折线。画法含两块相邻的矩形、多边形、裁剪后缩放平移的灰度路径、区域、矩形描边。另验同号替换后叠异或、统一半透明、256 项表和双格式备份。前 303 页从零字节恢复，双格式页改前改后均通过。
- CGPDFDocument 将 304 页画回 600 DPI 的 300×300 白底，逐点从纸面中心反算画刷横坐标和颜色，每架构共 2736 万点，各通道容差 20。另有 30 页仍拒绝，含截短矩阵、比例越界、错标志、保留色不符、非数、超长和超密表。结果只说明本机 PDF 回读与预期相符。
- arm64 加 -fsanitize=address,undefined 和 UBSAN_OPTIONS=halt_on_error=1，输出与普通版相同。离线 Direct2D 另测 20 页。打印单测只筛 `print::`，带 `--include-ignored --test-threads=1`，两个架构各 `21 passed; 0 failed; 0 ignored`。

~~~text
jobs=9 pages=20 empty=80520114 cancel=8007003f callback_cancel=2 bad_ticket=2 short_write=1 second_page_error=1
roundtrip=48 capabilities=5 bad_root=rejected fixed=9,2,3,2,1
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
~~~

## 沙盒外复验

开工时 target-cx 已有 1954 MiB，未再建完整 Windows 家。[方向和保留色题](../../tools/nt-answers/gdipprintramp.c) 仅用两种 MinGW-w64 编过。未跑 Windows 程序、实际文档、显卡和打印机。在有 rt、wine/src 和足够空间的干净夜跑树根复验虚拟打印，核 print.c 不低于第三列、print2d.c 各 163 行，另查预览和底座两位数的输出。真 Windows 单独按[问题](questions-for-windows.md#self-b-070b177)复验。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/gradient.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    bash night-tools/small.sh print.c print2d.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipprintramp.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        (cd "$work" && timeout --foreground 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe") > "$work/$a.txt"
        cat "$work/$a.txt"
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
)
~~~
