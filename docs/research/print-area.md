# 打印单格式 EMF+ 的裁剪和区域填色（B177）

据微软 [MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) 的 EmfPlusHeader，单格式没有双格式可用的 GDI 备份。[GDI+ 内存绘图](gdipclip.md)已能选区、重置，打印时却要过另一套回放器。即使只画一幅实色图，只要先选矩形裁剪，整份作业就没有 PDF。此前的[填色](print-plus.md)和[描边](print-stroke.md)都受影响。

## 裁剪如何随图保存

- 据 Clipping Record Types、Graphics::SetClip、ResetClip 和 TranslateClip，[图内裁剪](../../base/crates/host/src/cocoa/pdf-plus-clip.inc)接矩形、路径和区域。对象保留世界坐标，选区时按当时的世界矩阵和页面比例把副本转到纸面。原大时可以把纸外部分平移回来。按 EmfPlusSave 和 EmfPlusRestore，跨层恢复时连同变换恢复裁剪，编号复用不改变已选区域。
- 据 EmfPlusRegion、EmfPlusRegionNode 和 EmfPlusRegionNodePath，组合节点先左后右，路径有独立长度。以记录实际长度为界，两支都要读全，整棵树必须刚好读到末尾。暂不依赖头部的子节点数，另问[真机](questions-for-windows.md#self-b-067b177)。用有限路径和是否取反表示区域，空集取反就是无限。按 CombineMode，替换、交、并、异或、左减右、右减左都保留纸外部分。
- 据 Apple Quartz 2D Programming Guide 的 Paths 和 Graphics States，画每一笔前先保住普通 GDI 正在录的路径，在已有纸边、[元区域和程序裁剪](print-clip.md)内再取交集。空集用零面积矩形挡住，补集用纸框和路径做奇偶裁剪。重置只清图内限制。据 EmfPlusFillRegion，[区域填色](../../base/crates/host/src/cocoa/pdf-plus.inc)把当次变换后的区域临时加到裁剪，再填画刷或内联颜色。后续局部光栅运算也能看见这次填色。

## 2026-12-29 离屏对照

[print-emf.m](../../base/tests/print-emf.m) 用手写 EMR_COMMENT 和假脱机记录，内存生成 PDF 后由 CGPDFDocument 画回 600 DPI 白底。旧版取 1e7b49dd8 的 pdf.m、pdf-bitmap.inc 和 pdf-plus.inc，用同一份终卷只换包含路径。改前和改后的输出分别在 arm64 和 x86_64 上用 cmp 对过。每个架构的节选如下。

~~~text
改前
area 0/0/0 bytes=0
area restore bytes=0
checks=399 errors=106
改后
bad=0 area 3/3/5 100,100 rgb=255,255,255 ok
bad=0 area restore 100,100 rgb=255,255,255 ok
bad=0 area XOR 100,100 rgb=255,0,255 ok
area cubic 140,100 rgb=0,0,255 ok
checks=399 errors=0
~~~

- 原 270 项保留。新增正常页 106 张，改前都返回零字节。103 张各核 300×300 点，每架构共 927 万点，每通道容差 20。72 张组合选区和取反，20 张填组合区域，另 11 张查跨层恢复、普通 GDI 路径、局部异或、空集、无限和同向内外圈。其余 3 张取样核三次曲线内外。
- 另 23 张截短、非数、错类型、跨图引用、过深或尚不支持的页都拒绝。中途发现高度为 NaN 的矩形经过外框计算仍能交出 834 字节，已在取外框之前检查四个数。arm64 加 `-fsanitize=address,undefined` 和 `UBSAN_OPTIONS=halt_on_error=1`，整卷输出与普通版一致。
- 在仓库根按[填色复测第一段](print-plus.md#范围和复测)运行内存页、打印单测和离线 Direct2D。两个架构各 `22 passed; 0 failed`。离线输出如下。

~~~text
jobs=9 pages=20 empty=80520114 cancel=8007003f callback_cancel=2 bad_ticket=2 short_write=1 second_page_error=1
roundtrip=48 capabilities=5 bad_root=rejected fixed=9,2,3,2,1
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
~~~

## 边界和沙盒外复验

仅接显式像素、实色和奇偶路径。区域树根为第 0 层，最多到第 128 层，每树最多 4095 个节点、嵌入路径共 16384 点。单独选入的路径最多 16384 点。每页至多 65535 次图内裁剪变更。以上是本地限制。负尺寸、分段对象、非原大平移和有限裁剪下的 Clear 仍不交页。缩放时的位移见[已有题](questions-for-windows.md#self-b-062b236)。本轮新增[区域题](../../tools/nt-answers/gdipprintarea.c)只用两种 MinGW-w64 编过，等真 Windows 答案。

收尾时 target-cx 共 1969288 KiB，余量不足以另建完整 Windows 测试家。未跑 Windows 程序、实际文档或显卡。在有 rt 和足够空间的干净夜跑树根复测虚拟 PDF。核 print.c 各组是否达底、print2d.c 每份是否对上 163 行，再看预览和新题。cmp 只比底座两个位数。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/area.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    bash night-tools/small.sh print.c print2d.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipprintarea.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        (cd "$work" && timeout --foreground 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe") > "$work/$a.txt"
        cat "$work/$a.txt"
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
)
~~~
