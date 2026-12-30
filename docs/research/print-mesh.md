# 普通 EMF 里的三角渐变（B177）

[打印研究](print.md)留有三角渐变的缺口。微软 [GradientFill](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-gradientfill) 的三个顶点可以各带一种颜色。普通 EMF 回放原来只接横向和纵向矩形，遇到模式 2 就放弃整份 PDF。这里处理普通 GDI 的 EMR_GRADIENTFILL，与[单格式 EMF+ 的线性画刷](print-gradient.md)分开。

## 从记录到纸面

- 按微软 [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/) 的 EMR_GRADIENTFILL、TriVertex 和 GradientTriangle，[入口](../../base/crates/host/src/cocoa/pdf.m)分别检查顶点表、索引表。三角形每片三个四字节索引，矩形仍是两个。即使剪区为空也要验完索引。实际包围框由引用的顶点求得。
- 依据[真 Windows 2025 答案](../../tools/nt-answers/window/windows-2025.tsv)中 Window/dc_world、dc_map_4、be_gradient_tri、rgn_polygon_triangle 和 dibdraw_triangle_*，[扫描线](../../base/crates/host/src/cocoa/pdf-triangle.inc)先按世界变换和映射模式取设备坐标。按 [xform](../../base/crates/nt/src/xform.rs) 先取到 1/16 再取整数。上、左边计入，下、右边不计。每行两交点向上取整。从可见区左端算三个重心权重，逐点加固定增量，保留 16 位分量到最后才取高字节。差值、叉积和分子按有符号 32 位顶点的极值留足位数。
- 根据 GradientFill 和 Window/ro_gradient，DIB 的最高字节可以有值，纸上不拿它混合。黑白作业沿用打印位图的灰度换算。按 Apple Quartz 2D 的位图约定用透明背景，着色点不透明。先裁到纸面和剪区外框，贴回时仍受实际路径限制。后面的位块异或需要重放背景，[局部回贴](../../base/crates/host/src/cocoa/pdf-bitmap.inc)会把重放的工作量计回本页。
- 按打印 DPI 局部光栅化。600 DPI 的 Letter 整页有 3366 万点，首版单图限制让这页仍出不来。改为至多 2048×2048 一块，块内沿用整页坐标。每页与局部回贴合计至多 6400 万点，单边最多 65536。每条记录不超过 100 万片，每页累计各块的片数、扫描行数和着色点数不超过 1.28 亿。以上是本地限制。分散的小片也按外框占额度，超限不交付残页。

## 2026-12-29 离屏实测

[print-emf.m](../../base/tests/print-emf.m) 手写记录，CGPDFDocument 按 600 DPI 回画。改前用 ceaa81a74 的 pdf.m 和同目录 pdf*.inc，终卷只改包含路径。arm64、x86_64 改前改后分别 cmp 相同。普通卷从 1694 项增到 1896 项，新增 187 页恢复出图、13 页坏记录拒绝、两页矩形渐变保持通过。另跑 --mesh-letter。

~~~text
改前
triangle windows bytes=0
checks=1896 errors=187
triangle letter bytes=0
改后
triangle windows 2,2 rgb=225,11,17 ok
triangle far 0,0 rgb=63,63,127 ok
bad=0 triangle grid 5/1/6/1 299,299 rgb=255,255,255 ok
bad=0 triangle XOR 100,100 rgb=160,95,0 ok
triangle precision 3,5 rgb=18,86,154 ok
checks=1896 errors=0
triangle letter samples=20480 bad=0
triangle budget bytes=0
~~~

- 六种点序逐行核真机的首尾点和 RGB。五组远顶点从一千到一千万，核对全图覆盖和三个取色点。168 页方块用两种对角线、六种点序、七种变换或剪区、彩色或灰度，按反算的红绿平面逐点精确比较。另查 16 位低字节、极值、底色、外层路径、异或、空图和错误记录。大页在四角、块边界等 20 处各核 32×32，另验 1200 DPI 超额拒绝。
- arm64 开 ASan、UBSan，普通卷和大页输出都与普通版相同。临时程序另从种子 0x03342026 生成 512 组三角形，坐标在 -210 到 509，分量随机 16 位。用三条有向边独立判内外，逐点重算叉积核色。随后对方块每次改 1～4 个四字节字段，四分之一另随机截短。变异只看是否出现内存错误，接受量不作真机判据。

~~~text
cases=512 pixels=46080000 wrong=0
mutated=4096 accepted=924 rejected=3172
jobs=9 pages=20 empty=80520114 cancel=8007003f callback_cancel=2 bad_ticket=2 short_write=1 second_page_error=1
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
~~~

根和底座格式、底座双架构 Clippy 全目标禁警告通过。base-nt 的 blend::、region::、xform:: 每架构 31 passed，0 failed。target-cx 开工已有 2059176 KiB，自动审批拒绝清理旧测试家。为控制空间，首编用 clang 编打印转换器，未完整构建宿主。临时小工作区取原 print.rs 的 Job、options、finish、render_pdf、blank、converted 和五个 review_*，连同原 device.rs、语言模块和本树 print.m、pdf.m 单独编译。文件保存用返回错误的替身，八项测试不走该分支。含 512 页与 2048 方图，两架构各 8 passed，0 failed。未跑整套 print::、虚拟队列、真实文档或显卡。两种位数的[真机题](questions-for-windows.md#self-b-075b177)已用 MinGW-w64 编过，未运行。

## 沙盒外复测

在有 rt、night-tools、wine/src 的干净夜跑树根执行。另用真实含渐变网格的文档核对预览。以下只用内存和虚拟设备。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-mesh.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" > "$work/$a.log"
        "$work/check" --mesh-letter >> "$work/$a.log"
        tail -3 "$work/$a.log"
    done
    cmp "$work/arm64.log" "$work/x86_64.log"
    for a in x86_64 aarch64; do
        (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-host --lib print:: -- --include-ignored --test-threads=1)
        (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-nt --lib -- blend:: region:: xform:: --test-threads=1)
    done
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
