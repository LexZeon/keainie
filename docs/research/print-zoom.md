# 普通 EMF 大图非整倍放大（B177）

真 Windows 的 [Window/stretch_wide、stretch_tall、stretch_up_modes](../../tools/nt-answers/window/windows-2025.tsv) 给出横向 8→12 的 011233455677、纵向 4→7 的 0012233。中点落在两个点的分界上时取后一点。[StretchBlt](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-stretchblt)、[StretchDIBits](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-stretchdibits) 和 Window/stretch_mirror 另给方向。透明图层按 Window/be_alpha_stretch、be_transparent_down 取中点，不合点。

## 从选区到纸面

- 以前[普通 EMF 打印](../../base/crates/host/src/cocoa/pdf-bitmap.inc)只要来源超过 3200 万点、放大倍数又不是整数，就中止转换。比如 600 DPI 的 Letter 扫描图，取 4×4 画成 7×7，整份 PDF 都没有输出。
- 现在和 [base_nt::stretch::Axis](../../base/crates/nt/src/stretch.rs) 一样，按整个目标编号。对从零起的第 i 格，用 (2i+1) 乘来源长度，除以两倍目标长度取整数商。先在需要缩小的轴上合点并处理翻转，再从所得行列中取样。跨带仍用原坐标，同一行多次用到只解一次。画刷按纸面定位，抠色在转灰前比较，预乘透明度保留到后续反色重画前文时。
- 据 Apple Quartz 2D Programming Guide 的 Transforms，回设备坐标后按纸面和剪区外框求交，只展开交集。复制、透明贴图直接写带，光栅运算仍逐带读纸面。沿用每带 400 万点、页内 6400 万点的限制，按整幅来源和可见目标较大者扣，重画前文、画刷分界另扣。整倍放大的复制和透明图仍用原来的紧凑图。
- 沿用 BI_RGB、BI_BITFIELDS、单位来源变换和目标轴对齐落在整数设备格的限制。非整倍半色调**缩小**、掩码缩放、斜放和压缩大图未扩展。小图路径未改。尚无真机大图录制答卷，见[补题](questions-for-windows.md#self-b-093b177)。

## 内存实测

用 f28487d7e 和本轮转换器分别编[同一份题](../../base/tests/print-emf.m)。arm64 和 x86_64 分别跑，表中每格是单架构的输出。新卷的两份输出用 cmp 核对一致。arm64 再用 -fsanitize=address,undefined -fno-omit-frame-pointer 和 UBSAN_OPTIONS=halt_on_error=1 重跑两卷、两份实录，均与普通版相同。

| 参数 | 改前 | 改后 |
| --- | --- | --- |
| --zoom | checks=203 errors=198 | checks=203 errors=0 |
| --zoom-letter | checks=5 errors=5 | checks=5 errors=0 |
| --zoom-files，每份实录 | checks=8 errors=8 | checks=8 errors=0 |

- 96 张小页按真机两条序列取点，覆盖两种记录、四种模式、双轴正反向、单轴减半和画刷。100 张用半透明、抠色、灰度和反色，另 7 项核上限、截断、空交集、放到 65536×65536 只画纸内部分等。每张小页 300×300，单通道容差 20。
- 五张 Letter 把 3402×4402 放成 5103×6603，纸边裁掉一圈，剪区挖孔，最后反色一列宽条。独立按每三格取前一点一次、后一点两次逐点查 RGB。含 StretchBlt 复制和异或、StretchDIBits 横翻、TransparentBlt 和逐点 AlphaBlend。摘录如下。

~~~text
zoom 77 kind=0 letter bytes=0
zoom 77 kind=0 letter samples=33660000 bad=0
zoom 81 kind=1 letter samples=33660000 bad=0
zoom 77 kind=2 letter samples=33660000 bad=0
zoom 116 kind=3 letter samples=33660000 bad=0
zoom 114 kind=4 letter samples=33660000 bad=0
~~~

[printwhole.c](../../tools/nt-answers/printwhole.c) 用初编宿主和夜跑 rt，在内存 DC 录制，逐条回放和直画各比 64 点。两种位数各 8 页，日志相同。沙盒报「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。实录只加假脱机头尾，交给两种架构的转换器。第 1 页如下。

~~~text
Zoom/1_0 direct=1/bbrrrrr./bbrrrrr./bbrrrbb./bbrbbrr./bbrbbrr./bbrbbbb./bbrbbbb./........ record=1 stretch=0,0,4,4>1,1,7,7 bytes=4224000 play=1/bbrrrrr./bbrrrrr./bbrrrbb./bbrbbrr./bbrbbrr./bbrbbbb./bbrbbbb./........ diff=0
~~~

两架构原卷各 `checks=5430 errors=0`。source、source-letter、whole、blend、mask、scans、rop 各 118、7、102、119、104、230、38 项全过。离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。

## 复测

在干净夜跑树根执行，需 rt 和 wine/src。最后两条留给沙盒外虚拟队列、显卡和预览。另在真实报表中核纸边、翻转和水印。

~~~bash
(
    set -euo pipefail
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p target-cx
    work=$(mktemp -d "$PWD/target-cx/zoom.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export CARGO_TARGET_DIR="$work" KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/$a"
        "$work/$a" > "$work/$a.main"
        tail -1 "$work/$a.main"
        for t in zoom zoom-letter source source-letter whole blend mask scans rop; do
            "$work/$a" "--$t" > "$work/$a.$t"
            tail -1 "$work/$a.$t"
        done
    done
    for t in zoom zoom-letter; do cmp "$work/arm64.$t" "$work/x86_64.$t"; done
    bash base/tests/print2d.sh "$PWD/wine/src"
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$work/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$b"/build/base-host/*/out/*.so "$work/"
    for v in x86_64 i686; do
        "$v-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printwhole.c -lgdi32 -o "$work/$v.exe"
        (
            cd "$work"
            timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" \
                "$work/$v.exe" --emit-zoom 2>"$v.err" | gzip -1 > "$v.gz"
            grep '^Zoom/' "$v.err" > "$v.txt"
            test "$(grep -c ' diff=0' "$v.txt")" = 8
            for a in arm64 x86_64; do gzip -dc "$v.gz" | "./$a" --zoom-files; done
        )
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    SMALL_COUNT=1 bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" print.c print2d.c
    bash base/tests/print-preview.sh "$work/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
