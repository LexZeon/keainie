# 普通 EMF 打印的调色板（B177）

[打印余项](print.md)里的索引画刷会把色号当成红色分量。比如第 3 项是 RGB(9,252,21)，旧 PDF 里量到 (3,0,0)。带调色板索引表的位图更严重，一张小图就能让整份 PDF 交不出去。此次只改普通 EMF 回放，EMF+ 的图片沿用原有转灰算法。

## 依据和范围

- 据微软 [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/) 的对象记录、[SelectPalette](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-selectpalette)、[PalUse/saved、brush_1、brush_4、brush_8](../../tools/nt-answers/paletteuse/windows-2025.tsv)，[回放器](../../base/crates/host/src/cocoa/pdf.m)按页管理调色板。SaveDC 保存选择，改色和扩缩在同一对象上做。重用编号不继承旧表。局部重画从头重建表，画到异或记录时才用新颜色。真彩目标无须修改硬件调色板。
- 据 [Palette/make_*、set_tail、set_past、resize_*](../../tools/nt-answers/palette/windows-2025.tsv)，[表的读写](../../base/crates/host/src/cocoa/pdf-palette.inc)检查版本、项数和记录长度。改到末尾只写放得下的部分，扩到 1～1024 项时补零，非法大小不改。建表按 16 位项数读取。每次回放建表和扩表累计最多 400 万项，限制反复建删的分配量。损坏记录拒交是本地处理。
- 据 Palette/brush_mem32、pen_mem32、pixels_mem32、back_mem32 和 PalUse/dibindex_32，实色笔刷、背景和点在绘制时取色。索引越界取第零项，连 0xffffffff 也按索引解析，空笔刷另留标记。默认 20 色同 [GDI](../../base/crates/nt/src/gdi.rs)。据 [CreateDIBPatternBrushPt](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-createdibpatternbrushpt)、Palette/dib_to_device、dib_table_short、explicit_* 和 [底座对照](../../base/crates/nt/src/palette.rs)，[位图](../../base/crates/host/src/cocoa/pdf-bitmap.inc)的 DIB_PAL_COLORS 一项读一个 WORD，按表长循环，PC_EXPLICIT 查 16 色。像素自身的索引仍不得超过位图表。直接铺图案也按 dmColor 转灰。
- 只接 1、4、8 位的 DIB_PAL_COLORS，未接无表的 DIB_PAL_INDICES。没有推测录制时会不会预先转成 RGB 或发改表记录。[真机补题](questions-for-windows.md#self-b-079b177)请对照录制和直接绘制。未核实际打印驱动、硬件调色板或真实文档。

## 离屏实测（2026-12-29）

[print-emf.m](../../base/tests/print-emf.m) 手写记录，在内存生成 PDF，以 600 DPI 画回白纸。9fe5ae81c 原卷两个架构各 2757 项全过。用终卷分别接该提交的 pdf.m 和同目录 pdf*.inc、改后文件。前后各自 cmp 两架构输出，相同。节选如下。

~~~text
改前
palette ink kind=0 index=3 100,100 rgb=3,0,0 FAIL
first=0,0 want=00ff00 got=000000 bad=90000 palette changes 0 100,100 rgb=0,0,0 FAIL
palette DIB 81 fmt=2 index=37 bytes=0
palette replay bytes=0
checks=3068 errors=306
改后
palette ink kind=0 index=3 100,100 rgb=9,252,21 ok
bad=0 palette changes 0 100,100 rgb=170,85,51 ok
bad=0 palette DIB 81 fmt=2 index=37 100,100 rgb=15,250,35 ok
bad=0 palette replay 100,100 rgb=243,251,28 ok
checks=3068 errors=0
~~~

- 每架构新增 311 项。302 张有效页原先 182 张没出图，120 张出图有 119 张颜色错。9 份坏记录原先误收 5 份。逐点检查 179 张，每页 300×300，每通道容差 20。原来能画的 16 张逐点页错 1224000 点，改后 179 张均为零。含 1、4、8 位、RLE4、RLE8、正倒行、异或、表尾、删号重用和黑白作业。
- 首版加测后两项仍错，空刷标记撞上 0xffffffff，黑白图案仍是绿色。修正后 arm64 ASan、UBSan 同卷通过。另用种子 0x03342026 改建表、选择、扩缩、写入和 DIB 的编号、偏移、长度或色号，得 `mutated=4096 accepted=524 rejected=3572`。变异只看稳定性。
- 临时 Cargo 工作区直接引入 palette、gdi、dib、paint 等，window 只留 Near 和相关常量，各架构 `148 passed; 0 failed`，其中调色板 4 项。另取 print.rs 的 Job、options、finish、render_pdf、blank、converted 和五项 review，连 device.rs、texts、print.m、pdf.m，文件保存用报错替身，未调用。各架构 `13 passed; 0 failed`，含打印 8 项。离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。
- 开工 target-cx 已有 2070092 KiB，未完整编宿主。两工作区格式和底座两架构全目标 Clippy 禁警告通过。分架构清本轮包，临时压缩的 b057 独立编译产物已解压并核 SHA-256。

## 沙盒外复测

在有 rt、night-tools、wine/src 和空 target-cx 的夜跑树根执行。另用实际带调色板的旧图表核对彩色和黑白 PDF。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-palette.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" > "$work/$a.log"
        tail -1 "$work/$a.log"
    done
    cmp "$work/arm64.log" "$work/x86_64.log"
    for a in x86_64 aarch64; do
        (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-host --lib print:: -- --include-ignored --test-threads=1)
        (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-nt --lib palette:: -- --test-threads=1)
    done
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh palette.c paletteuse.c print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
