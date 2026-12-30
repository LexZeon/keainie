# 普通 EMF 里的整页 JPEG 和 PNG（B177）

据微软 [BITMAPINFOHEADER](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-bitmapinfoheader)、[StretchDIBits](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-stretchdibits)、[SetDIBitsToDevice](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-setdibitstodevice) 和 [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/)，DIB 记录可直接带一份 JPEG 或 PNG。底座 [0335](../../base/wine-patches/0335-gdi32-emf.patch) 已经能录。[打印回放](../../base/crates/host/src/cocoa/pdf-bitmap.inc)先按整图判断能不能展开，超过 3200 万点就不交整份 PDF。600 DPI 的 Letter 一张有 5100×6600＝3366 万点，哪怕只印一个角也会失败。

## 按行取图

- 仍按原来小图的规则核位深 0、正高度、DIB_RGB_COLORS、压缩长度、起止标记和流内尺寸。大图只扩展两个入口。EMR_SETDIBITSTODEVICE 要求从第 0 行交整幅，按选区取出各带，只有目标起点随设备映射移动。EMR_STRETCHDIBITS 要求 SRCCOPY，按[真机 Window/stretch_dibits、stretch_mirror、stretch_combine_1、stretch_combine_2、stretch_halftone](../../tools/nt-answers/window/windows-2025.tsv)已有的规则，从底边量来源纵坐标，按整幅选区决定每个目标格合哪些点。
- 据 Apple [Quartz 2D Programming Guide](https://developer.apple.com/library/archive/documentation/GraphicsImaging/Conceptual/drawingwithquartz2d/)，每条记录共用一个 CGImage。把图平移到带大小的画布，坐标从左上角换到左下角。每次先清空，以免 PNG 透明处露出上一带。沿用小图预乘颜色，写回时置为不透明。缩小按行遍历，纵向镜像连组内的行也反过来读，跨带平均只保留一行 64 位分量和。整倍半色调在最后才除。放大、转灰和底图缓存走[整幅位图](print-whole.md)和[非整倍放大](print-zoom.md)的规则。
- 每个来源带、输出带至多 400 万点。按整图扣页内 6400 万点额度，非整倍放大的可见面积更大时按后者扣。已交的各带留到页尾，反色时直接取回。StretchDIBits 来源全在图外或放大目标被剪光时，可能没有缓存。首版在重画前文时先查有无缓存，四张空交集页都是零字节。现在先判断交集，再决定是否需要缓存。
- 每边至多 65536、宿主作业至多 256 MiB，均为本地限制。分带限制的是自己开的临时画布。Quartz 可能缓存完整解码，PDF、压缩数据和底图缓存也占内存。只核起止标记、尺寸和记录范围，未逐段验证压缩正文。大图缩放只接轴对齐且目标边落在设备格的情形，未扩展非整倍半色调缩小、部分扫描、单格式 EMF+、内存 DC 直画或驱动能力查询。

## 离屏对照

从 2b6448a76 取原版 pdf-bitmap.inc，和修改后版本分别编同一份 [print-emf.m](../../base/tests/print-emf.m)。用 ImageIO 编 JPEG 和带透明孔的 PNG，另用 CGImageSource 整张展开作参考。纸面结果从生成的 PDF 读回。下表每格是单架构结果。

| 卷 | 改前 | 改后 |
| --- | --- | --- |
| --photo | checks=70 errors=22 | checks=70 errors=0 |
| --photo-letter | checks=6 errors=6 | checks=6 errors=0 |
| --photo-files 每份录制 | checks=6 errors=6 | checks=6 errors=0 |

- 16 张局部页、4 张空交集页各核 300×300 点，每通道容差 20。另两张把全图缩成一个点，精确核 RGB。剩余 48 项验拒绝，含错尺寸、短流、错误范围和不支持的操作。初版想用大反色框耗额度，框被 300×300 的纸裁小，改成同一张大图连续取两次 8×8，确认第二次超额。
- 整页分别验扫描线、原大和双向镜像缩小一半，剪掉长孔，再反色一条贯穿各带的竖条。每张按 RGB 精确核对。第一张和最后一张的输出如下。

~~~text
photo 0/0 letter samples=33660000 bad=0
photo 1/2 letter samples=33660000 bad=0
checks=6 errors=0
~~~

## 实录

[printphoto.c](../../tools/nt-answers/printphoto.c) 在内存里用 GDI+ 生成上红下蓝的两张图。初编宿主和夜跑 rt 录制，--emit 只输出完整扫描范围的六页。x86_64 和 i686 输出及日志各自 cmp 相同，原始 EMF 只加假脱机头尾就送去回放。JPEG 长 542297、PNG 长 146923，六次均为 same=1。以下分别摘自底座日志和 PDF 读回。

~~~text
Photo/0_1 direct=0/deadbeef rgb=ffffff record=0/deadbeef type=81 src=7,0,16,16 bytes=542297 image=5100,6600,0,4,542297 same=1 play=1 rgb=ffffff
bad=0 photo file 0,0 rgb=0,0,254 ok
~~~

内存 DC 返回 0，直画和回放都是白色，录制也答 0，但文件里确有完整记录。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验了同进程。[真机原卷](../../tools/nt-answers/print/fresh-windows-2025.tsv)在前面的 setRLE4 后连续报 start failed，不能据此判断两种压缩图的真机结果。录制返回值、内存 DC 和只选底边时扫描范围如何改写，等[真机题](questions-for-windows.md#self-b-095b177)。

## 回归和开发检查

- 双架构原卷各 `checks=5430 errors=0`，scans、zoom、whole、blend、mask、source、rop、rle 各 230、203、102、119、104、118、38、102 项全过。三份新卷两架构输出逐字相同。arm64 加 `-fsanitize=address,undefined -fno-sanitize-recover=all` 后三份输出也相同。离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。
- 根和底座格式、底座双架构全目标 Clippy 禁警告、复测段 ShellCheck 通过。底座两架构分别用 `cargo test --locked -j 3 --target "$a" -p base-host --lib print:: -- --test-threads=1`，再把过滤词换成 review_pdf_memory 和 aside_writes::print::cost，分别加 `--ignored`。每个手动项每种架构均为 `1 passed; 0 failed`。常规项依次是 x86_64、aarch64。

~~~text
test result: ok. 25 passed; 0 failed; 2 ignored; 0 measured; 1748 filtered out; finished in 0.55s
test result: ok. 25 passed; 0 failed; 2 ignored; 0 measured; 1630 filtered out; finished in 0.62s
~~~

## 复测

在带 rt 和 wine/src 的干净夜跑树根运行。末两条留给沙盒外验虚拟打印队列、显卡和预览。另用含整页扫描件的真实报表核对预览和另存 PDF。没有接实体打印机。

~~~bash
(
    set -euo pipefail
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p target-cx
    work=$(mktemp -d "$PWD/target-cx/photo.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export CARGO_TARGET_DIR="$work" TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/$a"
        timeout 55 "$work/$a" > "$work/$a.main"
        tail -1 "$work/$a.main"
        for t in photo photo-letter scans zoom whole blend mask source rop rle; do
            timeout 55 "$work/$a" "--$t" > "$work/$a.$t"
            tail -1 "$work/$a.$t"
        done
    done
    bash base/tests/print2d.sh "$PWD/wine/src"
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$work/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$b"/build/base-host/*/out/*.so "$work/"
    for v in x86_64 i686; do
        "$v-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printphoto.c \
            -lgdiplus -lole32 -lgdi32 -o "$work/$v.exe"
        (
            cd "$work"
            timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" \
                "$work/$v.exe" --emit > "$v.bin" 2>"$v.err"
            grep 'same=' "$v.err"
            for a in arm64 x86_64; do timeout 55 "./$a" --photo-files < "$v.bin"; done
        )
    done
    SMALL_COUNT=1 bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" print.c print2d.c
    bash base/tests/print-preview.sh "$work/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
