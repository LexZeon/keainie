# 单格式 EMF+ 打印里的图表文字（B177）

微软 [EmfPlusDrawString](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/ae7927c3-e416-4069-a9b8-3200113d6c41) 用字体、画刷和带长度的 UTF-16 字串在指定框内画字。[0768 已接 GDI+ 的录制和回放](gdiplabel.md)，打印的假脱机转换器另读一遍记录。原先它读到字体对象就放弃整页。双格式有普通 GDI 备份，单格式的文字必须自己排。

## 能打印的范围

- 据 [EmfPlusStringFormat](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/9df612d2-fb87-44f7-93fb-0fa0b7b2f276)、[可变表](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/9567fbcd-d999-4c70-873f-12d320f02dc3) 和 EmfPlusFont，[对象表](../../base/crates/host/src/cocoa/pdf-plus.inc)借用本页原始记录。换号时按最新的对象类型查。编号、长度、补齐、表项数和 UTF-16 配对都要通过，奇数个码元后不多画字。只接显式像素页面、像素字体、正宽高矩形、明确指定格式的横排实色标签。常规、粗、斜、粗斜四种样式沿用普通 EMF 的选字，保留透明度和灰度转换。
- 据微软 StringAlignment、StringFormatFlags、StringTrimming 和 Apple Core Text Programming Guide，[排版](../../base/crates/host/src/cocoa/pdf-plus-text.inc)先按回车换行分段，再用 CTTypesetter 断行。空行占行高，按行算横向对齐，按整块算纵向对齐。不换行且按字符截断时用字形簇边界。LineLimit 只放完整的行。NoClip 跳过排版框裁剪，外层剪区仍生效。CTLineDraw 在 PDF 里保留原文。Quartz 的矩形裁剪还会清掉外层 GDI 正在构造的路径，因此绘字前后要另存和放回路径。
- 一条最多 65536 个码元、4096 行，家族名最多 255 个码元。只取 0768 里两种常用的留白和 Tracking 值，实际字距、行高和字体回退由 Core Text 定。未接竖排、显式从右到左、制表、快捷键、带省略号的裁剪、下划线、删除线和渐变文字。零宽高、默认格式编号等仍待[真机答卷](questions-for-windows.md#self-b-074b177)。不保证与 Windows 的字形和断行逐点相同。

## 2026-12-29 离屏实测

[print-emf.m](../../base/tests/print-emf.m) 手写 EMR_COMMENT 和假脱机页。改前用留存的 32f078b56 的 pdf.m 和同目录 pdf*.inc，只换测试的包含路径。下列改前、改后各自用 cmp 对照 arm64 和 x86_64，均相同。arm64 另加 -fsanitize=address,undefined 和 UBSAN_OPTIONS=halt_on_error=1，输出与改后相同。

~~~text
改前
label align 0/0/0 bytes=0
label GDI path bytes=0
checks=1694 errors=87
改后
text=HHH rows=1 box=47,41,113,65 label align 0/0/4 0,0 rgb=255,255,255 ok
text=你好 rows=1 box=45,40,108,69 label fallback 0,0 rgb=255,255,255 ok
text=HHH rows=1 box=71,62,169,97 label scaled 0,0 rgb=255,255,255 ok
bad=0 label GDI path 100,100 rgb=255,0,0 ok
checks=1694 errors=0
~~~

原卷 1572 项，新增 122 项。72 页交叉测九种对齐、两种留白和四种样式，交替用实色编号和内联色。另 14 页测换行、中文、合法代理对、灰度、对象替换、短框、容器和旋转等。PDFKit 抽字，CGPDFDocument 按 600 DPI 画到 300×300 白底。逐点量外框、实色墨迹和分离的墨迹带。半透明字的实色点数随架构略有差别，首轮同一页为 522 和 519，验收要求大于 15 点，终卷通过时只输出外框和带数。

另两页逐点核外层 GDI 路径和双格式备份，后者改前也通过。34 页拒绝错长、错类型、坏代理对、非法坐标和不支持的画法。首版曾接受一个孤立高代理，另一次仍丢外层路径，均已修复。

根和底座格式、底座两架构全目标 Clippy 禁警告通过。两架构各跑 print:: 和 quiet_guest_streams，含忽略项，均为 22 passed、0 failed。离线 Direct2D 重放得 pages=20 size=612x792 selectable=1 max_delta=0.000 pt。未跑显卡或实际打印作业。

[gdiplabel.c](../../tools/nt-answers/gdiplabel.c) 的 --paper 只量 GDI+ 内存图。为控制空间，用本树 b073 留的宿主配 rt 跑，未经过新 PDF 路径。两种位数各 108 行，--check 原卷也一致。普通无衬线字与 PDF 题指定的 Helvetica 不同，下面的上界 46 与 PDF 中的 41 不能作为同一字体对比。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。

~~~text
label=0 align=0/0 status=0 ink=684 rows=1 box=47,46,112,69
label=1 align=0/0 status=0 ink=2041 rows=3 box=45,45,109,144
total labels=480 failed_pages=0 wrong=0 empty=0 guard=0 errors=0 cuts=3440 accepted=0
~~~

## 沙盒外复测

在有 rt、wine/src 和 night-tools 的干净夜跑树根执行。用新宿主复跑内存题、虚拟队列、预览和整卷。核 print.c 的各个门槛及 print2d.c 两种位数各 163 行，另用含图表标签的真实文档看选字、折行和剪区。以下只用虚拟设备。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-label.XXXXXXXX")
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
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh print.c print2d.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdiplabel.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        for t in paper check; do
            (cd "$work" && timeout --foreground 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe" "--$t") > "$work/$a.$t"
            tail -1 "$work/$a.$t"
        done
    done
    cmp "$work/x86_64.paper" "$work/i686.paper"
    cmp "$work/x86_64.check" "$work/i686.check"
)
~~~
