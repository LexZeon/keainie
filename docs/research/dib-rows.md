# GDI 从 DIB 里读几列（B196）

据微软「BITMAPINFOHEADER」「CreateDIBSection」「StretchDIBits」「SetDIBitsToDevice」和
[Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)，像素放在 DIB section 里或直接给扫描线，
都要按整张图的行距找行，再从裁剪后那一列开始读。正高度先存底行，负高度先存顶行。
Window/dm_bitfields_565 里 0x1234 要展开成 0x1045A5，dm_bitfields_swapped 里 0x112233 要变成 0x332211。
al_stretchdi_fields 和 al_stretchdi_v4_noalpha 都保留标准 32 位的最高字节。
沿用 [ADR 0282](../adr/0282-stretch-blt.md) 和 [设备相关位图的解码](ddb-rows.md)。

## 共用哪几步

[内存 DC](../../base/crates/host/src/calls/paint/bitmap.rs)和[直接给扫描线](../../base/crates/host/src/calls/paint/bitmap/stretch.rs)
原先各写了一套 16、24、32 位解码。现在都用 [decode_colors](../../base/crates/nt/src/dib.rs)，按掩码解出的通道也只算一处。
标准 32 位仍直接把整段读进像素缓冲。DIB section 仍按原来的代数核对，借来的内存仍用自己的行距。

直接给 1、4 位扫描线时，以前哪怕只要中间一个点也要分配、复制一整行。
现在和带调色板的 DIB section 共用 bytes_of，算出从哪个字节开始、几个字节、首字节跳过几个点。
读取前检查行地址加横向偏移有没有溢出。没给的行和读不全的片段仍按原约定整段清零，即使调色板第 0 项有颜色也如此。
本轮没有判定真 Windows 怎么处理无效地址或图外未提供的字节。

## 先验颜色

[两项测试](../../base/crates/host/src/calls/paint/bitmap/gdilife/dib_rows.rs)在 ae7c52a19 上先跑过。
1、4、8 位索引色，16 位 5-5-5 和 5-6-5，24 位 BGR，32 位 BI_RGB、标准和交换红蓝的 BI_BITFIELDS，共九种。
每张 19×4，行尾填 0x5a，正反各一张。每行连续取一段，穷举 190 种起点和长度。
每块分别读 DIB section、整张原始图、只给中间两行的原始图，和手工指定的颜色或空行对照。
两架构各核对 10260 块、287280 个点。NT 另验每行占用的字节数，剪贴板转换也跑了，因为会调用同一个解码器。

## 再量耗时

x86_64 调试版，直接调 read_source。32768×64 的图，从横坐标 16381 起读 64 行。
索引色取 9 列，其他取 128 列。复用输出，计入每次取图用的临时行。预热一次，11 批，每批 20 次，取批均值的中位数，单位纳秒。
改前只把本轮的测试模块和登记行加到 ae7c52a19。首版 24 位每点都用四字节数组转数，复测后改回移位拼颜色。

| 位数 | 每行读的字节，改前 → 改后 | 改前 | 首版 | 末版 |
|---|---:|---:|---:|---:|
| 1 | 4096 → 2 | 50029 | 34822 | 33454 |
| 4 | 16384 → 5 | 97845 | 34875 | 33510 |
| 16 | 256 | 480379 | 260450 | 258260 |
| 24 | 384 | 77250 | 140235 | 75825 |
| 32 | 512 | 7135 | 7514 | 6927 |

24、32 位改前改后的范围重叠。未量发布版、整帧上屏和跨进程耗时。末版原始输出节选如下。

~~~text
4 位 每次纳秒 [33443, 33475, 33485, 33497, 33500, 33510, 33516, 33533, 33556, 33585, 33618]
~~~

## Windows 小题和复测

取 w_stretch.h、w_dibpal.h、w_alpha.h 里的离屏题和 w_monitor.h 里的五次 dm_bitfields，按下方列出的键选 22 行。
去掉行末回车后和同一份 64 位真机卷逐行比。32 位有三行 GetObject 的 DIBSECTION 大小为 84，64 位为 104。
仅把这三行的大小单列出来复核，像素、掩码和 GetPixel 都一样。未拿到独立的 32 位答案。

~~~text
x86_64 22/22 按结构大小核对 22/22
Window/dm_bitfields_565	made=1 object=84 comp=3 fields=0000F800,000007E0,0000001F pixel=001045A5 getpixel=00A54510
i686 19/22 按结构大小核对 22/22
~~~

32 位编入但未调用的 w_more.h:629 有 LONG 截断警告。沙盒放跨进程句柄报 Operation not permitted (os error 1)。
在带 rt、两种 MinGW 和 timeout 的仓库根复测。下段末尾的 xdraw 只在沙盒外跑，核对跨进程贴图。
本机为给临时盘留空间，在链接好程序后另清了本轮底座调试编译缓存。下段保留已有缓存，需预留足够空间。
单跑计时可在下段建好临时目录后、编底座前执行
`(cd base && cargo test --offline -j 3 --target x86_64-apple-darwin -p base-host --lib gdilife::dib_rows -- --include-ignored --test-threads=1 --nocapture)`。

~~~bash
set -eu
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/dibrows.XXXXXX")
trap 'rm -rf "$work"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
if test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -gt 1720; then
    echo '本轮余量不足，未建测试盘。' >&2
    exit 1
fi
cat > "$work/check.c" <<'C'
#define main window_main
#include "window.c"
#undef main
int main(void) {
    probe_stretch();
    probe_dibpal();
    probe_alpha();
C
sed -n '/^    dm_bitfields("/p' tools/nt-answers/w_monitor.h >> "$work/check.c"
echo '    return 0; }' >> "$work/check.c"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -Itools/nt-answers "$work/check.c" -o "$work/check.exe" -luser32 -lgdi32 -ladvapi32 -lcomctl32
    (
        cd "$work"
        timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/check.exe"
    ) > "$work/out"
    awk -v arch="$arch" '
        { sub(/\r$/, "") }
        NR == FNR { ref[$0] = 1; next }
        /^Window\/(dm_bitfields_|al_stretchdi_|al_setdi_|al_setdev|dibpal_pixels_|dibpal_stretch_|stretch_dibits|dib_to_device)/ {
            total++
            if ($0 in ref) exact++
            else print $0
            if (arch == "i686" && /^Window\/dm_bitfields_/) sub(/object=84 /, "object=104 ")
            if ($0 in ref) matched++
        }
        END { print arch, exact "/" total, "按结构大小核对", matched "/" total; exit (matched != 22 || total != 22) }
    ' tools/nt-answers/window/windows-2025.tsv "$work/out"
done
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -static tools/nt-answers/chromium/xdraw.c -o "$work/remote.exe" -lgdi32 -luser32
    (
        cd "$work"
        timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/remote.exe"
    ) > "$work/remote.txt"
    grep '^XG/blt.*1 .*his=302010,f72010,030201' "$work/remote.txt"
done
~~~
