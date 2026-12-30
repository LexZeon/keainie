# 普通 EMF 打印图案画刷（B177）

从 [Window/dibdraw_tile_* 和 sh_hatch 的 Windows 答卷](../../tools/nt-answers/window/windows-2025.tsv)取出 28 幅小图，比对 PDF 回读的图案，错图由 16 幅降到 0 幅。600 DPI 的 Letter 整页用 PATCOPY 铺一张 3×3 的图，原来转换失败，现在四角和页内抽查的 20480 个点都对。空笔矩形的录制边界还没有确定，下面单列。

## 从哪一格开始铺

- 据微软 SetBrushOrgEx 和 [MS-EMF] 的 EMR_SETBRUSHORGEX，原点是设备坐标。[回放器](../../base/crates/host/src/cocoa/pdf-bitmap.inc)原来给 Quartz 铺图时没传原点，位块运算又在逆变换后的坐标里取色。现在先把形状放好，再撤掉映射铺图。局部回贴也按纸面取色。[细虚线矩形](../../base/crates/host/src/cocoa/pdf-dash.inc)已在设备坐标中，填内部时不再撤一次。
- 据 [w_dibdraw.h](../../tools/nt-answers/w_dibdraw.h) 和 [Surface::brush](../../base/crates/nt/src/paint.rs)，横向从每段左边减原点，按无符号 32 位取余。比如原点在 7，起点在 1，宽度是 3，第一列要取 (2³²−6) % 3 = 1。到第 7 列仍沿用这一段的次序。若中间挖了孔，右边一段从第 9 列开始，就取 (9−7) % 3 = 2。纵向照常循环。
- 每行只有跨过原点的那段会把左边的次序带到右边。只有两种次序不同且都可能用到时，才从原点前一列起画单通道覆盖图，逐行找到第一处空白。连续的行共用分界，Quartz 最多铺两遍。罩图沿用局部回贴的单块 3200 万点、每页累计 6400 万点上限，另限 65536 行。计算时看原路径、元区域和程序剪区，即使只重画右边的一小块也不另起头。
- 据 Window/be_hatch_0～5 和 [hatch_dot](../../base/crates/nt/src/gdi.rs)，8×8 阴影线横线在第 3 行，竖线在第 4 列，从 0 开始数。据 [w_shapes.h](../../tools/nt-answers/w_shapes.h) 的 tnull、tpat、trgn，透明背景的形状、区域露出底图，PatBlt 仍用背景色。微软 PatBlt 的 PATCOPY 只用画刷，正向 EMR_BITBLT 在路径录制外直接平铺，不再为整张纸分配读回图。

## 离线测量

2026-12-29，Darwin 27.2.0 arm64，Apple clang 21.0.0，单项串行，未采集整机负载。取 a0d87444f 的 pdf.m、pdf-bitmap.inc、pdf-dash.inc 和改后代码分别编[同一份测试](../../base/tests/print-emf.m)。CGPDFDocument 按 600 DPI 画回白纸，逐页核对 300×300 点，每通道容差 20。旧树原卷为 4638 项全过。终卷 arm64、x86_64 改前各自输出相同，改后也相同。

| 终卷项目 | 数量 | 旧版失败 | 旧版逐点错数 | 新版失败 |
| --- | ---: | ---: | ---: | ---: |
| 3×3 图案，五个原点、五种画法 | 25 | 15 | 2246 | 0 |
| tnull、tpat、trgn | 3 | 1 | 90 | 0 |
| 单色、彩色、镜像与局部重放 | 48 | 40 | 766222 | 0 |
| 恢复原点的黑白页、细虚线框内部 | 2 | 1 | 1800 | 0 |
| 六种阴影线、背景模式、变换和异或 | 240 | 168 | 2068698 | 0 |

另把原有横线取样从 y=80 改到答卷所示的 y=83。该点旧版为白色，计一次失败。终卷合计 `checks=4956 errors=226` → `checks=4956 errors=0`。上表新卷错点都是 0。细虚线框不比外沿。另从 TSV 直接读小图，色号 1～9 映成相邻差 25 的红色阶，和常规卷独立算出的图案比。arm64 ASan、UBSan 跑终卷输出相同。

- 首轮没区分 tpat 和 tnull，另有一题灰阶之差小于容差。中途的 4903 项和 4953 项结果作废。终卷相邻灰阶至少差 22。旧版 tpat 应为黄色的 90 点画成黑色。
- tnull 直接调用 Rectangle 的框是 12×10，空笔实际填了 11×9。把调用参数原样手写成 EMR_RECTANGLE 时，右下边多 5 个黑点。终卷用四边形给出相同的 11×9 内区，检验图案。未改矩形边界。[真机题](questions-for-windows.md#self-b-085b177)问原始录制框、错切、镜像和异或。只在 Mac 用两种位数的 MinGW-w64 严格编过。

## 单页代价

同一张 1200×1200、600 DPI 内存页，3×3 PATCOPY，原点 (7,5)。用 clock() 量进程时间，含创建和关闭 PDF，不含阅读。先热身一次，再量五次。尺寸从 29162 变为 4546 字节。此项只代表这种整块填色。

| 架构 | 版本 | 五次毫秒 | 中位数 |
| --- | --- | --- | ---: |
| arm64 | 旧 | 61.576、61.209、61.310、60.646、60.673 | 61.209 |
| arm64 | 新 | 0.371、0.332、0.305、0.297、0.294 | 0.305 |
| x86_64 | 旧 | 76.727、76.706、78.358、77.912、75.953 | 76.727 |
| x86_64 | 新 | 0.562、0.384、0.349、0.345、0.347 | 0.349 |

## 复测

在带 rt、wine/src 和空 target-cx 的夜跑树根执行。前半段只在内存里画。后半段的虚拟队列、预览、跨进程和显卡卷留给沙盒外。另用带网纹背景和裁剪孔的实际报表核对打印预览、PDF 放大和整页效果。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-brush.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    grep '^Window/dibdraw_tile_' tools/nt-answers/window/windows-2025.tsv > "$work/tiles"
    grep '^Window/sh_hatch' tools/nt-answers/window/windows-2025.tsv > "$work/hatch"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" > "$work/$a.log"
        tail -1 "$work/$a.log"
        "$work/check" --tile-answers < "$work/tiles"
        "$work/check" --hatch-answers < "$work/hatch"
        "$work/check" --brush-letter
        "$work/check" --brush-cost
    done
    cmp "$work/arm64.log" "$work/x86_64.log"
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
