# GDI 游程压缩图直画和大图打印（B177）

据微软 [Bitmap Compression](https://learn.microsoft.com/windows/win32/gdi/bitmap-compression)、[BITMAPINFOHEADER](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-bitmapinfoheader)、[StretchDIBits](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-stretchdibits) 和 [真 Windows 打印卷](../../tools/nt-answers/print/trace-windows-2025.tsv)，RLE4、RLE8 可以随 StretchDIBits 交页。两种位数的原卷都答以下三行。SetDIBitsToDevice 另有差异，本轮没改这个入口。

~~~text
Print/sample_stretchRLE4	8 deadbeef page=1 end=1
Print/sample_stretchRLE8	8 deadbeef page=1 end=1
Print/sample_setRLE4	8 deadbeef page=-1 end=0
~~~

## 一条压缩流的三个去处

- 据 [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/) 的 EMR_STRETCHDIBITS，记录可带整图而只画一个角。改前用内存 DC 录制时，gdi32 已写下 277202 字节，随后底座的直接绘制答 0。逐条回放也只见白底。打印回放器支持小图，但 600 DPI Letter 有 3366 万点，超过 3200 万点就放弃整份 PDF。
- 据 Bitmap Compression，[共用解码器](../../base/crates/host/src/cocoa/pdf-bitmap.inc)从最下一行开始，编码段每段重新从高半字节取色，原样段只把有效点计入行宽，字节数向上补到偶数。短色表连选区外的色号也核对。大图和新接的直画只存选区内每点一个字节的索引，按左上角排。末行写满可以直接接图尾，也可以先结束行。没给齐、越界或跳点都不画。原来的小图 PDF 仍按原先的规则把没写的索引留零。
- 据 [Window/stretch_dibits、stretch_mirror、sc_draw_turned](../../tools/nt-answers/window/windows-2025.tsv)，[宿主](../../base/crates/host/src/calls/paint/bitmap/stretch.rs)照原来的 DIB 坐标从下边量纵向起点。只给共用函数传底座自己的压缩流快照、选区和输出缓冲区，核完再查表。正常和转过的 DC 都走这条路，PlayEnhMetaFileRecord 回到同一个入口。打印端沿用[大图复制](print-whole.md)和[非整倍放大](print-zoom.md)的合点、镜像、分带和纸面回读。
- 本地上限为宽高各 65536、整图 6400 万点，宿主压缩快照最多 256 MiB。打印仍受作业 256 MiB、页内 6400 万点和每带展开 400 万点限制，按原图面积扣额度。未接压缩分段扫描、超大 JPEG 或 PNG、斜放大图和非整倍半色调缩小。[真机题](questions-for-windows.md#self-b-094b177)另核跳点、短行、提前结束、录制是否改写以及返回值。

## 实测

从 c1ba2632e 初编宿主，用夜跑 rt 和 [printrle.c](../../tools/nt-answers/printrle.c) 的 --emit。4 位和 8 位各取上下两端，跨过第 255 点。改前每种位数各四次 direct=0、record=0、bad=64，直画和回放全白。改后两份日志相同，四次各 bad=0 diff=0，取色按输入公式核对。摘录第一行。

~~~text
RLE/4_0 direct=6600/deadbeef/brbrbrbr/rbrbrbrb/brbrbrbr/rbrbrbrb/brbrbrbr/rbrbrbrb/brbrbrbr/rbrbrbrb record=6600/deadbeef src=251,6592,8,8 bytes=277202 image=5100,6600,4,2,277202 play=1/brbrbrbr/rbrbrbrb/brbrbrbr/rbrbrbrb/brbrbrbr/rbrbrbrb/brbrbrbr/rbrbrbrb bad=0 diff=0
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验同进程。未接真实打印机，未验跨进程、显卡、真实报表或真 Windows 新题。

用同一份 [print-emf.m](../../base/tests/print-emf.m) 分别编进原树和改后的 PDF 回放器。arm64、x86_64 各得下表。改后两架构输出逐字相同，arm64 加 ASan、UBSan 跑这三卷也相同。

| 卷 | 改前 | 改后 |
| --- | --- | --- |
| --rle | checks=102 errors=68 | checks=102 errors=0 |
| --rle-letter | checks=4 errors=4 | checks=4 errors=0 |
| --rle-files | checks=4 errors=4 | checks=4 errors=0 |

- 局部卷 64 页各查 300×300 点，每通道容差 20，含两种色表、四种缩放方式、翻转、挖孔、反色、黑白转换和奇数长度原样段。另 38 项查短表、补齐、缺行、图尾、尺寸和额度。四张整页按 RGB 精确比对，每页均为 `samples=33660000 bad=0`。实录卷读上述题的原始 EMF，只包假脱机头尾。32、64 位录制的文件相同。
- 两架构原卷各 `checks=5430 errors=0`，scans、zoom、whole、blend、mask、source、rop 各 230、203、102、119、104、118、38 项全过。离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。

## 单元测试

[取图](../../base/crates/host/src/calls/paint/bitmap/gdilife/dib_rows.rs)检查截在每个字节、短表、负图高、错误位深、跳点和横翻。x86_64 改前 rle_stretch 得 `left: Status(0)`、`right: Status(2)`，改后通过。[转向](../../base/crates/host/src/calls/paint/bitmap/gdilife/skew.rs)把同一张底朝上的图换成 RLE8，与原卷逐点相符。两个架构各跑 base-host 的 print::、calls::paint::bitmap:: 和 base-nt 的 stretch::、dib::、palette::，四项手动题逐个另跑。两工作区格式、底座两架构全目标 Clippy 禁警告和下面一段 ShellCheck 通过。

~~~text
test result: ok. 105 passed; 0 failed; 4 ignored; 0 measured; 1650 filtered out; finished in 1.03s
test result: ok. 23 passed; 0 failed; 0 ignored; 0 measured; 1339 filtered out; finished in 0.35s
test result: ok. 105 passed; 0 failed; 4 ignored; 0 measured; 1532 filtered out; finished in 0.86s
test result: ok. 23 passed; 0 failed; 0 ignored; 0 measured; 1339 filtered out; finished in 0.28s
~~~

## 复测

在带 rt 和 wine/src 的干净夜跑树根执行。末两条留给沙盒外的虚拟队列、显卡和预览。另用含游程压缩图的真实报表复核页边和换页。

~~~bash
(
    set -euo pipefail
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p target-cx
    work=$(mktemp -d "$PWD/target-cx/rle.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export CARGO_TARGET_DIR="$work" TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/$a"
        "$work/$a" > "$work/$a.main"
        tail -1 "$work/$a.main"
        for t in rle rle-letter scans zoom whole blend mask source rop; do
            "$work/$a" "--$t" > "$work/$a.$t"
            tail -1 "$work/$a.$t"
        done
    done
    bash base/tests/print2d.sh "$PWD/wine/src"
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$work/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$b"/build/base-host/*/out/*.so "$work/"
    for v in x86_64 i686; do
        "$v-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printrle.c -lgdi32 -o "$work/$v.exe"
        (
            cd "$work"
            timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" \
                "$work/$v.exe" --emit > "$v.bin" 2>"$v.err"
            grep '^RLE/' "$v.err"
            for a in arm64 x86_64; do "./$a" --rle-files < "$v.bin"; done
        )
    done
    SMALL_COUNT=1 bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" print.c print2d.c
    bash base/tests/print-preview.sh "$work/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
