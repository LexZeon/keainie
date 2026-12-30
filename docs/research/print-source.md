# 普通 EMF 大图光栅运算（B177）

微软 [BitBlt](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-bitblt)、[StretchBlt](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-stretchblt)、[StretchDIBits](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-stretchdibits) 和 [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/) 允许记录带整张位图，再指出参与运算的部分。600 DPI 的 Letter 整页有 5100×6600＝3366 万点。[大图复制](print-whole.md)和[透明贴图](print-blend.md)已能分带，[整页异或](print-rop.md)也能分带读底，但异或的来源图仍须一次展开。只取图角上的 8×8 也会在 3200 万点的单块限制处丢掉整份 PDF。

## 取样和合成

- 据 [Window/stretch_rop、stretch_pick、stretch_mirror、stretch_combine_1、stretch_combine_2、stretch_halftone](../../tools/nt-answers/window/windows-2025.tsv)，[回放器](../../base/crates/host/src/cocoa/pdf-bitmap.inc)沿用复制时的裁源、翻转和合点规则。用整个目标算行列，先缩成一行，整倍放大时重复用这一行。纸面剪区和带缝都不改变取样位置。
- 据微软 [Ternary Raster Operations](https://learn.microsoft.com/windows/win32/gdi/ternary-raster-operations) 和 Window/dibdraw_tile_*，每个设备点按图案、来源、纸面三者的位查表，完成后才按作业要求转灰。大小图共用画刷的行分界和起点。按 Apple Quartz 2D 的 Transforms，撤逻辑映射后逐带贴回，保留剪区。后续反色用本条记录下的全部带。
- 纸面每带上限 400 万点。来源行另需至多 65536×4 字节。两者同步处理，页内按整幅来源和可见目标外框的较大者计一次，先预留来源多出的差额，读底时再逐带扣。重画前文和画刷分界的开销仍另计。合计上限 6400 万点。成图缓存和 PDF 仍保留到页尾，不能把单带大小当作总用量。
- 沿用大图复制的范围。只扩展 BI_RGB 和 BI_BITFIELDS 的三种记录，单位来源变换，目标轴对齐、正向映射，边界落在设备格。BitBlt 只接原大，两个缩放入口可镜像、缩小、整倍放大。非整倍半色调、掩码、斜放、压缩大图仍受限。新路径即使只反转来源也会回放底图，复杂前文可能耗尽额度。

## 离线对照

以 d03f11a93 和本轮的回放器分别编 [print-emf.m](../../base/tests/print-emf.m)。改前和改后，arm64、x86_64 每种架构各得以下结果。两种架构改后的三种新卷输出逐字相同。arm64 加 `-fsanitize=address,undefined -fno-sanitize-recover=all` 跑三种新卷，输出和普通版一致。

| 卷 | 改前 | 改后 |
| --- | --- | --- |
| --source | checks=118 errors=111 | checks=118 errors=0 |
| --source-letter | checks=7 errors=7 | checks=7 errors=0 |
| 各张 Letter | bytes=0 | samples=33660000 bad=0 |
| --source-files，两份各 | checks=9 errors=9 | checks=9 errors=0 |

- 108 张小页交叉三个入口、九种运算和四种画法。选 5100×6600 末八行中的一小块，查正倒行、翻转、一轴缩小另一轴放大、黑白作业、画刷、映射、剪区挖孔及后续反色。每页查 300×300 点，单通道容差 20。另十页验 6400 万点刚好用完、多读一点、来源过大、来源变换、缺行、坏索引、宽度超限、零长度和两种空交集。七页应拒绝，均为零字节。
- 七张大页用独立的布尔公式比整页 RGB，不留容差。前三张原大，后四张按四种模式缩半，每张在孔洞外合成，再反转贯穿全高的竖条。原 --whole 卷第十号边界例改为验白底异或得到 cd6935。两架构原卷各 checks=5430 errors=0，--whole、--blend、--rop 分别 102、119、38 项全过，--whole-letter、--rop-letter 各 7 项全过。离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。
- [printwhole.c](../../tools/nt-answers/printwhole.c) 的 --emit-rop 在改前底座的内存 DC 上直画并录制，白纸上带一条黑线。32、64 位各九条，逐条回放和直画点阵 9/9 相同，两份文字输出经 cmp 一致。黑线记录 bytes=0，来源图均为 bytes=4224000。各架构读两份实录，每页都能在 PDF 中复原。例取 64 位日志的一行。

~~~text
Whole/1_1 rop=008800c6 direct=1/rkr...../bkb...../rkb...../.k....../.k....../.k....../.k....../.k...... record=1 copy=0,0>2,1,1,8 bytes=0 stretch=0,0,8,8>3,1,-3,3 bytes=4224000 play=1/rkr...../bkb...../rkb...../.k....../.k....../.k....../.k....../.k......
~~~

底座提示「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。未验真实文档、打印机、显卡和真 Windows。录制会否改写来源框、翻转后的实际取点另列[真机题](questions-for-windows.md#self-b-091b177)。

## 复测

在带 rt 和 wine/src 的干净夜跑树根执行。最后两条留沙盒外验虚拟队列、显卡和预览。另用有整页扫描图和按位叠印的报表核对预览。

~~~bash
(
    set -euo pipefail
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/source.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/$a"
        "$work/$a" > "$work/$a.main"
        tail -1 "$work/$a.main"
        for t in source source-letter whole blend rop whole-letter rop-letter; do
            "$work/$a" "--$t" > "$work/$a.$t"
            tail -1 "$work/$a.$t"
        done
    done
    for t in source source-letter; do cmp "$work/arm64.$t" "$work/x86_64.$t"; done
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$work/"
    for f in ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    for v in x86_64 i686; do
        "$v-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printwhole.c -lgdi32 -o "$work/$v.exe"
        (cd "$work" && timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$v.exe" --emit-rop) 2>"$work/$v.err" | gzip -1 > "$work/$v.gz"
        grep '^Whole/' "$work/$v.err" > "$work/$v.txt"
        cat "$work/$v.txt"
        for a in arm64 x86_64; do gzip -dc "$work/$v.gz" | "$work/$a" --source-files; done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    SMALL_COUNT=1 bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" print.c print2d.c
    bash base/tests/print-preview.sh "$work/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
