# 设备相关位图的行距和解码（B196）

依据微软文档「BITMAP」的 bmWidthBytes、「BITMAPINFOHEADER」「CreateBitmap」「GetBitmapBits」「SetBitmapBits」及
[Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)。Window/memdc_create_bitmap 的 4×2 单色图一行两字节，
从高位开始，1 为白。draw_alpha_image 的 32 位图标要保留最高字节。bitmap_bits 给多少字节就写多少。
沿用 [ADR 0281](../adr/0281-memory-dc-bitblt.md) 和 [ADR 0282](../adr/0282-stretch-blt.md)。

## 一行能不能装下最后一个点

[原来](dib-lifetime.md)已把目标、尺寸和位深放在一起查，行距仍有两套算法。
底座允许至多 2²⁸ 个点。遇到很宽的图，[GDI 对象](../../base/crates/nt/src/gdi.rs)先把一行的位数和对齐用的加数截到 i32 上限，
再除成字节。一行的实际字节数本来装得下。按算短的行分配，再按原宽度取像素，可能越过行尾。旧版 f7a60cf7e 加单测的首个差异如下。

~~~text
test gdi::tests::wide_bitmap_rows_cover_every_pixel ... FAILED
assertion `left == right` failed: Bitmap { width: 134217727, height: 1, bpp: 16, bits: 1, top_down: false, masks: [0, 0, 0], pitch: 0 }
  left: 268435452
 right: 268435456
~~~

设备相关位图用 ddb_stride 对齐到两字节，DIB section 用已有的 dib::stride 对齐到四字节。都在 64 位宿主算完再填入结构。
16、24、32 位各取五个宽度，覆盖临界值两侧和底座上限，两种对齐共 30 组，另核 DIBSECTION 的 biSizeImage。
只查尺寸，没分配这些大图，也不推断真 Windows 能否创建这么大的图。

## 建图和改图共用解码

[CreateBitmap](../../base/crates/host/src/calls/paint/bitmap.rs) 原来另写一套逐点解码，拿着位图表的锁填整张图。
现在和 [SetBitmapBits](../../base/crates/host/src/calls/paint/bitmap/stretch.rs) 共用 decode_ddb。
建图时读出程序给的字节，在锁外解码，整张放进表。改图只给一部分时，仍先取出原来的行，覆盖给的字节再解码。
彩色沿用 DIB 解码器，只给它一行里有用的点。单色和反向的 encode_ddb 一样按位取黑白。DIB section 的原样拷贝不经过这个解码器。

[两项单测](../../base/crates/host/src/calls/paint/bitmap/gdilife/ddb.rs) 用九种单色宽度和三种彩色位深各四种宽度，
每张三行，先看初值，再从一个字节试到整张。共 399 次核对画面、读回的有效位和缓冲末尾的哨兵，改前改后都过。
16 位只测 SetBitmapBits。建图时给 16 位初值，底座仍提示「底座还没做 NtGdiCreateBitmap 的 这种位数给的像素（子号 16）」。
[补题](../../tools/nt-answers/ddbrows.c)另看第二行只改一个字节，两种位数各八行与改前一致。
其中 24 位宽 3 的图答 `bpp=24 row=10 size=30`，部分写答 `part=11`。
哪些位会保留和 16 位初值还要[问真机](questions-for-windows.md#self-b-012b196)。

## 离屏对照与计时

同一套 rt，取 w_cursor.h 的画图部分和七组窗口题。64 位 329 行 60134 字节，32 位 329 行 60129 字节。
各自与改前 cmp 一致。去回车后挑图标、掩码、读写字节和单色转换，对同一份 64 位真机卷逐行比，分别 44/44、43/44。
32 位 memdc_create_bitmap 的 BITMAP 大小为 24，64 位为 32，颜色和行距相同。没把 32 位改成 64 位的值来算分。
32 位编入但没调用的 w_more.h:629 仍报 LONG 截断。旧新都有 NtGdiPatBlt 需要来源的光栅操作未做的提示。

x86_64 调试底座，每种位数每版起一次。给 63×64 的初始数据，每批 500 次 CreateBitmap 和 DeleteObject，末尾 GdiFlush。
三种位深轮换先后，预热一批，再量五批。表里是一次建删的微秒中位数和范围。首版单色走通用查表，慢了一倍多，末版直接取黑白。
未量发布版、真实上屏或锁等待。

| 程序 | 位深 | 原版 | 首版 | 末版 |
|---|---:|---:|---:|---:|
| x86_64 | 1 | 82.47（81.85～83.11） | 190.00（188.60～190.45） | 76.62（76.59～77.54） |
| x86_64 | 24 | 71.60（70.91～73.08） | 45.42（45.18～46.95） | 44.98（44.91～46.17） |
| x86_64 | 32 | 209.38（208.79～210.66） | 73.74（72.98～74.51） | 74.11（73.75～75.94） |
| i686 | 1 | 84.40（82.82～85.08） | 193.05（189.05～193.62） | 74.90（74.52～79.07） |
| i686 | 24 | 73.42（71.80～74.11） | 46.10（44.92～46.34） | 44.28（43.93～46.89） |
| i686 | 32 | 214.34（212.41～223.95） | 75.37（73.81～75.70） | 71.82（71.69～78.35） |

## 沙盒外复测

底座报「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。在带 rt 的仓库根无头复测。
最后一项用 [xdraw](../../tools/nt-answers/chromium/xdraw.c) 验跨进程 DIB 贴图，按[原卷](../../tools/nt-answers/chromium/xdraw.windows-2025.txt)看主人读回的三点。
它不验桌面上屏。重测原版时在 f7a60cf7e 上带同一份 ddbrows.c。脚本里的尺寸检查给底座副本、编译临时文件和一份测试家留地方。

~~~bash
set -eu
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/ddb.XXXXXX")
trap 'rm -rf "$work"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(cd base && cargo build -j 3 --offline --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
if test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -gt 1810; then
    echo 'target-cx 余量不足，本次不建测试家。' >&2
    exit 1
fi
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
run_ddb() (
    KEAINIE_HOME=$(mktemp -d "$work/drive.XXXXXX")
    export KEAINIE_HOME TMPDIR="$KEAINIE_HOME"
    trap 'rm -rf "$KEAINIE_HOME"' EXIT
    cd "$KEAINIE_HOME"
    timeout --foreground 55 "$work/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@"
)
{
    echo '#define main window_main'
    echo '#include "window.c"'
    echo '#undef main'
    echo 'int main(void) {'
    sed -n '/static const BYTE mask2\[\]/,/static const BYTE mono4\[\]/p' tools/nt-answers/w_cursor.h
    echo 'HICON made; BOOL ok; int i;'
    sed -n '/^    \/\* 画 \*\//,/^    cu_draw("draw_invalid"/p' tools/nt-answers/w_cursor.h
    echo 'probe_memdc(); probe_stretch(); probe_blend(); probe_dibpal(); probe_alpha(); probe_dibdraw(); probe_rops(); return 0; }'
} > "$work/images.c"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -Itools/nt-answers "$work/images.c" -o "$work/$arch.exe" -luser32 -lgdi32 -ladvapi32 -lcomctl32
    run_ddb "$work/$arch.exe" > "$work/$arch.txt"
    wc -lc "$work/$arch.txt"
    expected=44
    if test "$arch" = i686; then expected=43; fi
    awk -v expected="$expected" '
        { sub(/\r$/, "") }
        NR == FNR { ref[$0] = 1; next }
        /^Window\/(draw_|icon_alpha_info|memdc_create_bitmap|bitmap_bits|dibdraw_bits_|dibdraw_mask_|al_mono_|dibpal_mono_|ro_mono)/ {
            total++
            if ($0 in ref) matched++
            else print substr($0,1,100)
        }
        END { print matched "/" total; exit (matched != expected || total != 44) }
    ' tools/nt-answers/window/windows-2025.tsv "$work/$arch.txt"
done
cat > "$work/measure.c" <<'C'
#include <windows.h>
#include <stdio.h>
int main(void) {
    DWORD bits[63*64];
    LARGE_INTEGER f, a, b;
    const int depth[] = {1,24,32};
    for(int i=0; i<63*64; i++) bits[i]=0xa5123400u+i;
    if (!QueryPerformanceFrequency(&f)) return 1;
    for(int k=0; k<6; k++) for(int j=0; j<3; j++) {
        int d=depth[(k+j)%3], n=500;
        QueryPerformanceCounter(&a);
        for(int i=0;i<n;i++) {
            HBITMAP h=CreateBitmap(63,64,1,d,bits);
            if (!h || !DeleteObject(h)) return 2;
        }
        GdiFlush();
        QueryPerformanceCounter(&b);
        if (k) printf("%d %.2f\n",d,1e6*(b.QuadPart-a.QuadPart)/f.QuadPart/n);
    }
    return 0;
}
C
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -std=c11 -Wall -Wextra -Werror -static tools/nt-answers/ddbrows.c -o "$work/$arch-rows.exe" -lgdi32
    run_ddb "$work/$arch-rows.exe" > "$work/$arch.rows.txt"
    "$arch-w64-mingw32-gcc" -O2 -std=c11 -Wall -Wextra -Werror -static "$work/measure.c" -o "$work/$arch-cost.exe" -lgdi32
    run_ddb "$work/$arch-cost.exe" > "$work/$arch.cost.txt"
    cat "$work/$arch.rows.txt" "$work/$arch.cost.txt"
done
cmp "$work/x86_64.rows.txt" "$work/i686.rows.txt"
x86_64-w64-mingw32-gcc -O2 -static tools/nt-answers/chromium/xdraw.c -o "$work/xdraw.exe" -lgdi32 -luser32
run_ddb "$work/xdraw.exe" > "$work/xdraw.txt"
grep '^XG/blt.*1 .*his=302010,f72010,030201' "$work/xdraw.txt"
~~~
