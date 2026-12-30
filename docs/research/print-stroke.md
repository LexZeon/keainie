# 单格式 EMF+ 打印图表的描边（B177）

据微软 [MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) 的 EmfPlusHeader 和 Drawing Record Types，单格式图没有双格式图的 GDI 备份。此前[填色](print-plus.md)能出 PDF，但同页出现一支笔就会在读对象时中断。屏幕上 GDI+ [能画出折线](gdippoints.md)，打印时用的是另一套回放器。

## 笔和线

- 据 EmfPlusPen、EmfPlusPenOptionalData 和 EmfPlusDashedLineData，[回放器](../../base/crates/host/src/cocoa/pdf-plus.inc)先给内嵌画刷留足空间，再按标志读线帽、接角、斜接限制、线型和长度表。对象表区分画刷、笔和路径。同号换笔立即生效，结束一张图后不能再用旧号。DrawPath 的低字节是路径号，笔号在数据里。其余四类直接从标记取笔号。
- 据 DrawRects、DrawEllipse、DrawLines、DrawBeziers 和 DrawPath，框和点可用短整数或浮点。折线按 L 位收口，贝塞尔曲线在起点后每三点一段。点列和填色共用有符号 Integer7 解码。路径对象仍在世界坐标中，落笔时才套用变换。
- 据微软 Pen::SetDashPattern、DashStyle 和 Apple Quartz 2D Programming Guide 的 Paths，线段和间隔按笔宽换算。每次描边单独设线宽、线帽、接角和虚线，保留普通 GDI 正在录的路径。透明度和黑白换算与填色相同。后续局部光栅操作也能读到这些线。

## 2026-12-29 内存回放

[print-emf.m](../../base/tests/print-emf.m) 组合假脱机数据和 EMR_COMMENT，生成 PDF 后由 CGPDFDocument 按 600 DPI 画回白纸。用 119987a07 的 pdf-plus.inc 和改后版本分别跑同一份终卷。arm64 和 x86_64 改前、改后两次分别 cmp 相同。原有 177 项保留。新增正常页 69 张，旧版全部返回零字节。另有 24 张无效或暂不支持的页，前后都拒绝。

~~~text
改前
stroke dash bytes=0
stroke XOR bytes=0
checks=270 errors=69
改后
stroke cubic 140,80 rgb=0,0,255 ok
stroke join 112,88 rgb=0,0,255 ok
bad=0 stroke dash 100,100 rgb=29,29,29 ok
bad=0 stroke XOR 100,100 rgb=255,0,255 ok
bad=0 stroke restore 100,100 rgb=0,0,255 ok
checks=270 errors=0
~~~

- 56 张各查 300×300 点，每通道容差 20。36 张分别用矩形、闭合折线和路径画同一个半透明框，横竖放大倍数不同，按点中心到框的距离核对内外缘。12 张是平帽和方帽的两段线，含向左的相对位移。5 张在黑白页上按整数周期核对四种内建虚线和一张自定义表，再用同号实线。另 3 张查保存和恢复、GDI 路径、局部异或。
- 13 张取样看圆帽、空心椭圆、三次曲线的中点和三种接角的外沿。拒绝题含截短的可选字段、非数、超长计数、空段、残缺曲线、错类型、引用旧笔等。arm64 加 AddressSanitizer 和 UndefinedBehaviorSanitizer，开 UBSAN_OPTIONS=halt_on_error=1 重跑整卷，输出与普通版相同。
- 沿用[填色复测](print-plus.md#范围和复测)第一段 bash。两个架构的打印相关单测各 `22 passed; 0 failed`，离线 Direct2D 实测 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。

## 边界和复测

仅接显式像素页面、实色居中笔。世界笔随坐标变换，像素笔只接原大和平移。首尾须同为平、方或圆帽。虚线仅接平帽、零偏移，自定义表限正数、偶数项、最多 256 项，换算后每项至少 0.01。笔宽须大于零且不超过一百万。未接笔自身的变换、复合笔、自定义线帽、分段对象和长相对坐标。遇到不支持的记录继续拒绝作业。缩放像素笔和虚线偏移见[真机题](questions-for-windows.md#self-b-066b177)。

本轮未跑 Windows 程序，未接显卡、实际文档和打印机。沙盒外在有 rt 且空间充足的干净夜跑树根运行下段。先看 print.c 有无低于底线，print2d.c 两份应各 163 行，再核预览和两种位数的内存题。最后的 cmp 只比底座两个位数，真机另收答案。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/stroke.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    bash night-tools/small.sh print.c print2d.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipprintpen.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        (cd "$work" && timeout --foreground 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe") > "$work/$a.txt"
        cat "$work/$a.txt"
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
)
~~~
