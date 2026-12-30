# 普通 EMF 打印连通填色（B177）

据微软 ExtFloodFill 和 [Window/be_flood](../../tools/nt-answers/window/windows-2025.tsv)，遇到指定颜色停下（FLOODFILLBORDER）和只涂指定底色（FLOODFILLSURFACE）是两种操作。比如白纸上先有红线再有黑线，找黑边时红线也会被涂掉，找白底时红线挡住填色。[旧回放器](print.md)只接有限裁剪内的小块实色和[空白纸](window-font-print.md)。遇到已有图形的整页或图案刷就拒绝整份作业。

## 怎样保留边界

- 据微软 [MS-EMF] EMR_EXTFLOODFILL、SetMetaRgn 和 Window/dc_world，起点转到设备格，比较色先按当前调色板解开。[回放器](../../base/crates/host/src/cocoa/pdf-bitmap.inc)把元区域和程序剪区先画到单通道图上，只有两层都允许、且颜色符合的点才能通过。没画过的白纸用实色刷时沿用直接填满的办法。真机 print.c --fresh 两种位数都答过 `Print/sample_Flood  1 deadbeef page=1 end=1`。
- 每次读至多 400 万点，按整行分带。用一个字节记每点是否能走、来时方向。照 [base_nt::blend::flood](../../base/crates/nt/src/blend.rs) 只走上下左右，遇死路按来路退回。整张图一起找连通区，哪怕两边只在最后一行相通，也能绕到另一侧。每边限 65536 点，读底图和其他局部回贴共用每页 6400 万点的额度。对每带都要重放此前的记录，复杂页面可能更早用完额度。
- 据 Window/be_flood、be_hatch_*、dibdraw_tile_*，按[画刷原点](print-brush.md)逐段铺色。透明十字线只在有线处落色。每带缩到实际连通区的外框，框内未到过的点留透明，空带不嵌图。[后续局部运算](../../base/crates/host/src/cocoa/pdf.m)重用同条记录的所有带。纸面以外的起点、空画刷及非 R2_COPYPEN 仍可能让转换失败。录制和回放时空刷、异或、无效起点、半格位移的结果待[真机](questions-for-windows.md#self-b-086b177)。

## 双架构实测

2026-12-29，Mac 上串行编译 arm64 和 x86_64。用 8852acc61 的回放器和改后的回放器分别编[同一份终卷](../../base/tests/print-emf.m)。通过 CGPDFDocument 在 600 DPI 的白纸上读回，每通道容差 20。旧树原卷各 `checks=4956 errors=0`，终卷两架构改前日志逐字相同，改后也逐字相同。

| 项目 | 旧版 | 新版 |
| --- | --- | --- |
| 完整卷 | checks=5162 errors=203 | checks=5162 errors=0 |
| 直接读真机边界、底色、十字线三张小图 | checks=3 errors=3 | checks=3 errors=0 |
| Letter 5100×6600，墙只在末行有缺口，首尾局部反色 | flood letter bytes=0 | flood letter samples=40960 bad=0 |
| Letter 1200 DPI 超额 | 旧版在上一项已返回 | flood budget bytes=0 |

- 恢复的 203 页中有 2 页原先只查转换失败，现查纸角颜色。另 201 页逐点查 300×300，含 192 页交叉组合（黑线、元区域、程序裁剪 × 有无缺口 × 镜像与否 × 两种模式 × 有无局部反色 × 四种画刷），3 页按真机布局重建，另 6 页查斜角、调色板、灰度、小孔单色刷和双色墙。小孔输出 `tile=160x160 bad=0`。单行、单列、单点原来就能画，短记录和错模式仍拒绝。
- 真机小图取自 [w_blend.h](../../tools/nt-answers/w_blend.h) 的内存位图。按答卷给的黑点位置写 BLACKNESS，不用矩形外框推测边线。另从 TSV 直接读 18×13、6×5、18×13 的色号，与 PDF 对照。这三次独立复核不计入 203 页。整页另在四列十行取 32×32 小窗，含八条带缝和页边。
- 中间卷把实画的黑线也当成剪区，漏算 DSTINVERT 会将黑线反白，错 32 页。已修期望值后重跑两版。早期仅抽查 20480 点的整页结果由上表替代。

## 一张裁剪页的开销

同一张 1200×1200 内存页，裁到 1100×1100，黑线到倒数第二行。以 clock() 量转换到关闭 PDF 的进程时间，不含阅读。热身一次，再量五次。只代表这种页面。透明回贴后这张 PDF 从 29352 增至 32943 字节。

| 架构 | 版本 | 五次毫秒 | 中位数 |
| --- | --- | --- | ---: |
| arm64 | 旧 | 134.601、134.970、136.548、135.497、133.477 | 134.970 |
| arm64 | 新 | 18.169、18.281、17.968、18.283、18.200 | 18.200 |
| x86_64 | 旧 | 268.387、259.111、255.257、251.148、254.985 | 255.257 |
| x86_64 | 新 | 27.243、27.211、24.690、27.512、24.395 | 27.211 |

## 复测

从带 rt、wine/src 和空 target-cx 的夜跑树根运行。前半只在内存中画。后半在沙盒外跑虚拟打印、显卡卷和预览。另用含封闭线条和透明阴影线的实际文档比对打印预览。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-flood.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    grep '^Window/be_flood' tools/nt-answers/window/windows-2025.tsv > "$work/flood"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" > "$work/$a.log"
        tail -1 "$work/$a.log"
        "$work/check" --flood-answers < "$work/flood"
        "$work/check" --flood-letter
        "$work/check" --flood-cost
    done
    cmp "$work/arm64.log" "$work/x86_64.log"
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
