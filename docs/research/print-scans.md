# 普通 EMF 分段贴图打印（B177）

微软 SetDIBitsToDevice 允许一次只交几行。真 Windows 的 [Window/dib_to_device 和 sc_draw_*](../../tools/nt-answers/window/windows-2025.tsv) 给了两种行序、局部取图和不同变换的结果。[w_scale.h](../../tools/nt-answers/w_scale.h) 从 (2,2) 贴 4×3 图，放大两倍后从 (4,4) 开始，缩小一半从 (1,1) 开始，旋转后从 (9,3) 开始，三次仍各占 4×3 点。原来的打印回放连图也一起缩放、翻转。图头写的是整图高度，600 DPI 的 Letter 整图有 3366 万点，原来哪怕只给两行也会因超过 3200 万点而丢掉整份作业。

## 录制与回放

- 据微软 BITMAPINFOHEADER、[MS-EMF] EMR_SETDIBITSTODEVICE 和 Window/dib_to_device 的 down_lines，[0774](../../base/wine-patches/0774-gdi32-emf-scans.patch) 让 GDI32 录制负高度图时也按实际行数乘行距复制，保留整图高度和首行号。原来只对正高度这么做。压缩图不按行截取。
- 据 Window/sc_draw_* 和 [宿主直画](../../base/crates/host/src/calls/paint/bitmap/stretch.rs)，[PDF 回放](../../base/crates/host/src/cocoa/pdf-bitmap.inc)先映射左上角并取整，再撤销本条的逻辑变换。来源 y 从底边量，行号按存储次序数，交来的行和请求矩形都换算到左上角再求交。偏移只加一次。按 Apple CGImageCreateWithImageInRect 在图里取交集，保留纸面剪区和当前路径。沿用普通贴图的灰度取整和不混合透明度的处理。
- BI_RGB 和 BI_BITFIELDS 先检查整段字节数，再按整行切带，每带最多展开 400 万点。正高度从后向前取带，带内再倒排。两边各限 65536 点。对于原来因整图超过 3200 万点而拒绝的记录，按本次实际交来的点数计入页内 6400 万点额度。写到纸上的带沿用[局部反色缓存](print-rop.md)，后面需要读底图时直接取回。额度是本地限制。压缩图仍限 3200 万点且必须整幅提供。没有扩展 StretchDIBits、越出来源的矩形、从右向左布局或 EMF+ 分段对象。

## 实测

在 0ffe69d8c 和本次修改上串行跑。[内存 DC 题](../../tools/nt-answers/printscans.c)按中、头、尾各交两行，后面放灰色填充，量记录长度。每行 8 个 32 位点。原大、两倍、转九十度交叉正负高度，两种位数各 18 条记录。初稿回放 DC 没开 GM_ADVANCED，旋转和缩放都没生效，错 368 点。给回放 DC 开启高级模式后才量前后。重打补丁、重编两种位数的 gdi32，输出如下。

~~~text
[4,4,8,6,2+2,192] → [4,4,8,6,2+2,64]
records=18 band_mismatch=9 pixel_mismatch=0
records=18 band_mismatch=0 pixel_mismatch=0
~~~

两种位数的负高度 EMF 在原大、两倍和旋转三组分别从 1072、1116、1104 字节减到 688、732、720 字节。正高度各自保持 688、732、720 字节。只量本题文件大小，未量真实打印速度。

[PDF 卷](../../base/tests/print-emf.m)用 CGPDFDocument 按 600 DPI 读回。以下结果 arm64、x86_64 各自相同。旧版原卷各得 checks=5200 errors=0。

| 项目 | 改前 | 改后 |
| --- | --- | --- |
| 新增常规卷 --scans | checks=230 errors=186 | checks=230 errors=0 |
| 0774 录出的六页 --scan-files，两种位数各跑一遍 | checks=6 errors=4 | checks=6 errors=0 |
| 整页 --scan-letter | checks=6 errors=4 | checks=6 errors=0 |
| 四张有效页各自读回 | bytes=0 | samples=33660000 bad=0 |

- 小页查 300×300 点，单通道容差 20。六个映射沿用真机题的输入，另 192 页交叉两种整图大小、两种行序、四种映射、两种剪区和六段行号，取偏心框后再局部反色。还有 12 种格式各彩色、黑白两页，8 张非法记录。终卷 checks=5430 errors=0。补丁前录出的六页两种位数也都能读。
- 大页精确比 RGB。5100×6600 单色索引图，行距 640 字节。两种行序各验整图一条记录、三段错序记录，末尾再反色贯穿全高的 211 列。少一个字节、两幅叠加超额均答 bytes=0。共用读回代码的 --rop-letter 各 checks=7 errors=0。arm64 的 ASan 和 UBSan 另跑 --scans 和 --scan-letter，均通过。
- 沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只测同进程和离线 PDF。没有在真 Windows 录制，记录布局和映射见[补题](questions-for-windows.md#self-b-088b177)。未验真实报表、打印机、跨进程或显卡。

## 复测

在有 rt、wine/src 和 night-tools 的干净夜跑树根运行。末两项留给沙盒外的虚拟打印、显卡卷和预览。另用分段贴图的真实文档核页边及接缝。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-scans.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    bash night-tools/dll.sh gdi32
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$work/"
    for f in ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    for v in x86_64 i686; do
        "$v-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printscans.c -lgdi32 -o "$work/$v.exe"
        for flag in check emit; do
            (cd "$work" && timeout --foreground 45 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$v.exe" "--$flag") > "$work/$v.$flag"
        done
        tail -1 "$work/$v.check"
        awk '/^EMF /{print $4}' "$work/$v.emit" > "$work/$v.hex"
    done
    cmp "$work/x86_64.check" "$work/i686.check"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" > "$work/$a.log"
        tail -1 "$work/$a.log"
        for v in x86_64 i686; do "$work/check" --scan-files < "$work/$v.hex"; done
        "$work/check" --scan-letter
        "$work/check" --rop-letter
    done
    cmp "$work/arm64.log" "$work/x86_64.log"
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
