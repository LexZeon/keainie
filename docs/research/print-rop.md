# 普通 EMF 打印整页反色和异或（B177）

据微软 PatBlt、Ternary Raster Operations、SetROP2、InvertRgn 和 [MS-EMF]，反色要看目标原有的颜色。PATINVERT 把画刷和底图逐位异或，SRCINVERT 换成来源图。真 Windows [Window/line_rop2](../../tools/nt-answers/window/windows-2025.tsv) 中，[红笔](../../tools/nt-answers/w_line.h)在白底上异或得青，在黑底上得红。原来的[打印转换器](../../base/crates/host/src/cocoa/pdf-bitmap.inc)碰到大面积的这类操作，会让整份作业没有 PDF。

## 两处限制

- EMR_BITBLT 的目标宽高也用于检查来源图。DSTINVERT 和 PATINVERT 都不读来源，目标即使只露出一角，只要宽高相乘超过 3200 万，原先也不能打印。现在只在要读来源或掩码时检查这项面积。单边、位图解码和掩码选区仍分别校验。PATCOPY 的[直接铺图](print-brush.md)照旧。
- Letter 纸 600 DPI 的 5100×6600 个点放不进一块 3200 万点的底图。根据 Apple Quartz 2D 的 Transforms，先撤映射取设备剪区外框，再与纸边和绘图范围求交，沿用[连通填色](print-flood.md)的分带办法。大框按整行切开，每带最多 400 万点，每边最多 65536 点。原来能用一块的仍只读一次，避免反复重画已有的渐变和图案，多扣页内额度。
- 每带画到本条记录之前为止。笔迹和来源在原映射下画，图案按纸面位置取色，见 Window/stretch_rop 和 dibdraw_tile_*。撤一次映射后逐带贴回，后续反色按[记录](../../base/crates/host/src/cocoa/pdf.m)取齐各带。底图与遮罩在带内使用，输出图缓存保留到页尾。页内累计仍限 6400 万点，包含重画时要计的部分。整页操作叠得多、前面有复杂图案的页面仍可能超额。

## 离屏对照

用 b699a2a28 的回放器和改后版本分别编[终卷](../../base/tests/print-emf.m)。两架构各自跑，改前两份日志逐字一致，改后两份也一致。初编后原卷在两架构均为 `checks=5162 errors=0`。arm64 加 `-fsanitize=address,undefined -fno-sanitize-recover=all` 跑终卷和 Letter 卷，输出与常规编译逐字相同。

| 600 DPI，每种架构 | 旧版 | 新版 |
| --- | --- | --- |
| 常规卷 | checks=5200 errors=36 | checks=5200 errors=0 |
| Letter 卷 | checks=7 errors=6 | checks=7 errors=0 |
| 六张大图各自结果 | bytes=0 | samples=33660000 bad=0 |
| 叠两次超额 | budget letter bytes=0 | budget letter bytes=0 |

- 常规卷增加 36 张 300×300 页，6000×6000 的逻辑目标分别用反色、实色异或、图案异或，交叉原坐标、镜像、各向异性缩小和四种裁剪，再恢复 DC 局部反色。逐点读回，每通道容差 20。另两张缺来源、掩码不够大的页仍拒绝。
- 大页直接比 RGB，不留容差。DSTINVERT 画到纸边。其余五张留 5054×6520 的元区域，再挖跨带的孔。每带 791 行，避免恰好是图案三行的整数倍。分别用镜像缩放的 3×3 图案 PATINVERT、8×8 不同色的 SRCINVERT、带孔路径异或、12 点宽红笔异或和两个分离的区域反色。每页最后再反一条竖带，验证已贴回的首尾和中间各带。第七张叠加超额，检查不交付半页。
- 这是手写记录的 PDF 对照。负宽高的起点和大目标录制是否改写留给[真机题](questions-for-windows.md#self-b-087b177)。未验证真实报表、跨进程和显卡。

## 复测

在带 rt 和 wine/src 的干净夜跑树根运行。最后两条在沙盒外验虚拟打印、显卡卷和预览。另用带整页反色、异或宽笔或底纹的实际文档核对预览。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-rop.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" > "$work/$a.log"
        tail -1 "$work/$a.log"
        "$work/check" --rop-letter > "$work/$a.letter"
        cat "$work/$a.letter"
        "$work/check" --flood-letter
    done
    cmp "$work/arm64.log" "$work/x86_64.log"
    cmp "$work/arm64.letter" "$work/x86_64.letter"
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
