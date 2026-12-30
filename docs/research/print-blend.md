# 普通 EMF 的大图透明打印（B177）

据微软 [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/) 的 EMR_ALPHABLEND 和 EMR_TRANSPARENTBLT，来源框和记录所带位图各有自己的大小。600 DPI 的 Letter 纸有 5100×6600＝3366 万点。一条记录只用 8×8 也可能带上整张图。[大图复制](print-whole.md)接了 SRCCOPY，遇到抠色或半透明图层仍会在解开来源前因超过 3200 万点放弃整份 PDF。

## 取样和混合

- 据微软 [AlphaBlend](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-alphablend)、[TransparentBlt](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-transparentblt) 和真机 [Window/be_alpha_stretch、be_transparent_down、sc_draw_half](../../tools/nt-answers/window/windows-2025.tsv)，[回放器](../../base/crates/host/src/cocoa/pdf-bitmap.inc)按设备格的中点选来源。8 缩成 4 取 1、3、5、7，3 缩成 2 取 0、2。按整张图计算行号，再找正放或倒放的存储行。遇到半色调也只取一个点。
- Window/be_transparent 中最高字节不参与抠色。先在原色上与 COLORREF 比，命中的点清成透明，其他点不透明。黑白作业最后才转灰。
- 据 [BLENDFUNCTION](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-blendfunction)、Window/be_alpha_pixel 和 be_alpha_24，AC_SRC_ALPHA 只接 32 位预乘色。未指定时，来源像素按不透明处理。整图透明度乘入四通道，除以 255 后四舍五入。例如预乘红 55550000 再乘 153 得 33330000，白底呈 ffcccc。这样后续反色重画前文，直接取缓存图也保留整图透明度。最终叠到纸面由 Quartz 完成，未保证任意颜色的末位都与 GDI 相同。
- 沿用 BI_RGB、BI_BITFIELDS 的头、色表、位域、长度验证和按需解点。每带最多展开 400 万点，缓存到页尾，按来源整图一次扣页内 6400 万点限额。这些是本地限制。新增范围限单位来源变换、正宽高、图内选区，目标轴对齐、正方向、边界在设备整数格，支持缩小、原大和整倍放大。未扩展压缩大图、斜放或掩码。逐点透明遇到非预乘色拒绝交页。原有小图路径未改。

## 离屏实测

[print-emf.m](../../base/tests/print-emf.m) 同一份终卷，分别编入 b6f6b054d 和本轮回放器。arm64 和 x86_64 各自结果如下，新增卷两架构输出用 cmp 逐字相同。

| 卷 | 改前 | 改后 |
| --- | --- | --- |
| --blend | checks=119 errors=102 | checks=119 errors=0 |
| --blend-letter | checks=8 errors=8 | checks=8 errors=0 |
| --blend-files，每种录制位数 | checks=3 errors=3 | checks=3 errors=0 |

- 100 张小页交叉五种透明设置、正负行序、彩色和黑白、五种大小，含各向异性映射、挖孔和后续反色。另 19 张核对一位来源、截短、错参数、越界和整图额度。小页 300×300，每通道容差 20。
- 八张整页分别抠蓝、整图 153、逐点透明、逐点再乘 153，各原大和缩半。黑白两种底色，挖孔后恢复剪区，再反转跨越各带的竖条。每张从 `letter bytes=0` 到 `letter samples=33660000 bad=0`，RGB 三通道逐点精确比较。
- [printblend.c](../../tools/nt-answers/printblend.c) 用本线 b089 的运行壳、宿主和本树 rt 在内存 DC 直画、录制、逐条回放。32、64 位各三张直画和回放相同，两份文本 cmp 相同。输出节选如下。用 --emit 输出带长度的 EMF，再分别送给两个架构的转换器核对 PDF。底座同进程实录不能替代[真机答卷](questions-for-windows.md#self-b-090b177)。

~~~text
type=116 op=00ff0000 bytes=134640000 src=5092,6592,8,8
type=114 op=00990000 bytes=134640000 src=5092,6592,8,8
type=114 op=01990000 bytes=134640000 src=5092,6592,8,8
~~~

arm64 加 `-fsanitize=address,undefined -fno-sanitize-recover=all`，设 `ASAN_OPTIONS=quarantine_size_mb=32 UBSAN_OPTIONS=halt_on_error=1`，三卷含两份实录，输出与普通版相同。两个架构原卷均为 `checks=5430 errors=0`。另跑 --whole、--whole-letter、--scan-letter、--rop-letter 和上轮 64 位 --whole-files，各 102、7、6、7、9 项通过。离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。未验真实报表、打印设备、跨进程和显卡。

## 复测

在有 rt 和 wine/src 的干净夜跑树根执行。实录每张约 135 MB，边写边压缩。最后两条在沙盒外验虚拟队列、显卡和预览。另选带整页透明图层、抠色图和水印的报表核对预览和导出的 PDF。

~~~bash
(
    set -euo pipefail
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/blend.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/$a"
        "$work/$a" > "$work/$a.main"
        tail -1 "$work/$a.main"
        for t in blend blend-letter whole whole-letter scan-letter rop-letter; do
            "$work/$a" "--$t" > "$work/$a.$t"
            tail -1 "$work/$a.$t"
        done
    done
    for t in blend blend-letter; do cmp "$work/arm64.$t" "$work/x86_64.$t"; done
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$work/"
    for f in ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    for v in x86_64 i686; do
        "$v-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printblend.c -lgdi32 -lmsimg32 -o "$work/$v.exe"
        (cd "$work" && timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$v.exe" --emit) 2>"$work/$v.err" | gzip -1 > "$work/$v.gz"
        grep '^Blend/' "$work/$v.err" > "$work/$v.txt"
        cat "$work/$v.txt"
        for a in arm64 x86_64; do gzip -dc "$work/$v.gz" | "$work/$a" --blend-files; done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    SMALL_COUNT=1 bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" print.c print2d.c
    bash base/tests/print-preview.sh "$work/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
