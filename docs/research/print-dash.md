# 普通 EMF 打印的虚线和加宽路径（B177）

[MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/) 的 EMR_EXTCREATEPEN 带样式表，EMR_WIDENPATH 把原路径换成笔的轮廓。旧[打印回放](../../base/crates/host/src/cocoa/pdf.m)只查了表占多少字节。自定虚线、双点划线和交替笔都画成实线，其他几种统一按笔宽估长度，加宽时又没设虚线。这样图例、表框和用轮廓裁出的图会混在一起，作业仍报成功。和[单格式 EMF+ 描边](print-stroke.md)走两套记录。

## 依据和实现

- 据微软 [ExtCreatePen](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-extcreatepen)、[CreatePen](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-createpen) 和 [Window/extpen_*、line_styles](../../tools/nt-answers/window/windows-2025.tsv)，[读笔和画线](../../base/crates/host/src/cocoa/pdf-dash.inc)与 [Pen::dashes](../../base/crates/nt/src/line.rs) 对照。细笔长划画 18 空 6，化妆笔自定 3、1 画 9 空 3，交替笔画 1 空 1。宽 2 的几何长划画 6 空 2。几何笔自定表用逻辑单位。范围检查在读表之前，选笔后保留原记录的地址，恢复 DC 不会读到新笔的表。
- 据 [LineTo](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-lineto)、[SetBkMode](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-setbkmode) 和 Window/line_octants、line_clip、line_styles_more、line_dash_restart，细虚线按设备点走，半格取较小坐标，略过终点。横竖线合并成矩形。剪掉的开头计入步数，连续 LineTo 和中途重选笔接着走，MoveToEx 从头来。普通笔的不透明空段填背景。轴对齐矩形从右上向左，画刷只填内圈。局部异或重画时，复用前面的图块也要推进当前位置和节拍。
- 据 [WidenPath](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-widenpath)、Window/dc_path_widen_3、4 和 Apple CGContextSetLineDash、CGContextReplacePathWithStrokedPath，描边和加宽共用线帽、接角和虚线。宽 6 的长划在直角处还剩两点。加宽后按奇偶填充，内侧重叠的 3×2 点留空，直接描边覆盖。ExtCreatePen 的化妆笔加宽失败，后续仍取原路径。
- 据 Apple CGPathApplyWithBlock、CGPathCreateCopyByFlattening，在设备坐标压平细虚线。局部保护按页累计，含[局部回放](../../base/crates/host/src/cocoa/pdf-bitmap.inc)。几何笔按控制多边形长度除最短段，细笔复杂路径按每四点一份，加上控制边数，合计最多 524288 份。细笔另限纸面主方向 200 万步。单条细直线先跳过纸外部分。局部重画只算碰得到那一小块的虚线，细线只走小块盖住的那一段：以前每次都照整张纸再算一遍，二十条横贯 A4 的虚线后面放二十来个透明小图标就整份不交（print-emf.m 的 dash_under_icons）。超限不交作业。

## 离屏实测（2026-12-29）

[print-emf.m](../../base/tests/print-emf.m) 从内存手写假脱机记录，经 CGPDFDocument 按 600 DPI 画回。旧版取 55138ddf5 的 pdf.m 和同目录 pdf*.inc，只换终卷的包含路径。原卷 arm64、x86_64 各 2217 项全过。终卷前后各自用 cmp 比两架构，输出相同。节选如下。

~~~text
改前
first=20,99 want=ffffff got=7e7eff bad=836 thin dash 0/0 100,100 rgb=255,255,255 FAIL
first=33,69 want=ffffff got=0000ff bad=60 geometric dash 2/0 100,100 rgb=255,255,255 FAIL
first=20,99 want=ffffff got=ffff00 bad=404 replay dash 100,100 rgb=128,128,255 FAIL
checks=2515 errors=296
改后
bad=0 thin dash 0/0 100,100 rgb=0,0,255 ok
bad=0 geometric dash 2/0 100,100 rgb=255,255,255 ok
bad=0 replay dash 100,100 rgb=0,0,255 ok
checks=2515 errors=0
bad=0 offscreen dash 100,100 rgb=0,0,255 ok
dash huge curve bytes=0
dash huge pen bytes=0
dash huge pen bytes=0
dash page limit bytes=0
~~~

- 每架构新增 298 项。286 页逐点查 300×300、每通道容差 20，错点 166363 → 0。含 96 页细笔、4 页直角、144 页几何笔、32 页斜线、8 页正反矩形和两页局部重画或映射。另 3 页抽查粗普通笔、库存笔和加宽失败后的原路径，共 289 张正常页纠正。9 页拒绝题有 7 页原来出图。首版把直接描边与加宽后填充的内角混用，按 [dc_shot](../../tools/nt-answers/w_dcs.h) 高位在左逐行核后改测试。另发现矩形从左上起且空段有底色，已改。
- 单列的五项只跑新版，避免旧阅读路径展开过长虚线。两架构都能从 INT_MIN 画到 INT_MAX，另四份超限作业都拒绝。arm64 加 ASan、UBSan 跑终卷和五项也通过。临时追加种子 0x03342026 的 512 张图，每张六段折线、2～16 项正偶数表，用浮点沿主轴插值读点。另改 4096 次笔样式、宽度、画刷、项数或表值。输出为 `random=512 failed=0 mutated=4096 accepted=2339 rejected=1757`，变异只查稳定性。
- 离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。两工作区格式、底座两架构全目标 Clippy 禁警告通过。旧目录接近 2 GiB，分架构在临时工作区直接引入本树 line、widen、gdi、path、paint、region 等模块，window 只取 Near 和常量，各 85 passed。单编 print.rs 的 Job、options、finish、render_pdf、blank、converted 和五项 review，连入 device.rs、语言模块、print.m、pdf.m，文件保存用报错替身且未调用。各 8 passed，含 512 页和 2048 方图。
- [真机补题](questions-for-windows.md#self-b-077b177)两种位数已编未跑。只接实色表，最多 16 项。奇数项第二遍画和空对调（同 base_nt::widen、Wine 的 skip_dash 和 Quartz），长度为 0 的段照走，全是 0 的当实线，都等真机核对。以前这几样整份作业不交，2026-12-29 验收时改成照印。几何点划比例沿用底座，跨记录的几何笔相位等真机核对。曲线压平、非整数端点、旋转框和非平头仍可能和 GDI 差点。未验实际文档、整套宿主、预览和真显卡。

## 沙盒外复测

在有 rt、night-tools 和 wine/src 且空间充足的干净夜跑树根运行。另用实文档核对图例和表框。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-dash.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" > "$work/$a.log"
        tail -1 "$work/$a.log"
        "$work/check" --dash-limits
    done
    cmp "$work/arm64.log" "$work/x86_64.log"
    for a in x86_64 aarch64; do
        (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-host --lib print:: -- --include-ignored --test-threads=1)
        (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-nt --lib -- line:: widen:: path:: paint:: region:: gdi:: --test-threads=1)
    done
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
