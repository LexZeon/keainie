# GDI 缩放后混合（B193）

依据微软文档「AlphaBlend」「BLENDFUNCTION」「TransparentBlt」「Clipping Regions」和[真 Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)。
Window/be_alpha_stretch、be_transparent_down 和 sc_draw_half 都取中点，即使少一列也照取。
be_alpha_pixel 和 be_alpha_const 给混色和取整的答案。clip_exclude 要保留被挖掉的点。沿用 ADR 0281、0282、0289。

## 哪一张图能省

[B193](gdispeed.md) 已经省掉同尺寸、整张可见时的缩放。[B199](transparent.md) 在来源上标出透明点。
只要缩放或者有一边画出界，原来还得把中点取样的结果存成整张可见大小的图，再把每行送去混合。

现在先把可见矩形换算到目标图内，横向变了才建列号表。按原来的比例取来源行，宽度不变就借这一行里的一段，
宽度变了才把取出的点存一行，连续几行取到同一行时只采样一次。窗口在取来源时缩小，写回仍按拿到的画布再裁，
第二次裁剪只跳过看不见的行和列。单色换色、左右翻转、半透明取整和异形裁剪没改。

1024×256 横向缩放时，列号表仍为 8192 字节，缩放像素从 1048576 字节降到 4096 字节。只拉高或原宽被裁时这两块都不需要。
这是按元素数算的额外空间。来源快照和读写 DIB 的缓冲仍在，没量进程峰值。目标是窗口或兼容位图时，取样从写入前移到了持锁写入期间，
列号和行缓冲提前备好，没有在里面访问来源 DC。多线程同时画同一目标的等待时间未量。

## 测法

在同一份 rt 上，旧版用 ec05b3d5b，新版用本轮改动，均为 x86_64 release。两种位数的 Windows 程序各自复用同一份 exe。
[新题](../../tools/base-bench/blendscale.c) 使用两张行序相反的 32 位 DIB，来源是预乘色，目标的四通道都有变化。
先挖洞、再去掉洞，九种画法各画一次，计时外逐点验整张图，包括没画的地方。独立按中点公式取样，按通道除以 255，带逐点透明度时分两次取整。
再预热一批、量五批，每批重置目标，含结尾 GdiFlush，批后对整张图算校验值。

| 项目 | 来源 → 目标 | 起点 | 常量 | 逐点透明度 | 每批次数 |
|---|---|---|---:|---|---:|
| icon | 16×16 → 24×24 | 0,0 | 255 | 有 | 2000 |
| same | 1024×256 原尺寸 | 0,0 | 192 | 有 | 16 |
| double | 512×128 → 1024×256 | 0,0 | 192 | 有 | 16 |
| odd | 513×125 → 1024×256 | 0,0 | 255 | 有 | 16 |
| tall | 1024×65 → 1024×256 | 0,0 | 127 | 无 | 16 |
| down | 1024×256 → 313×79 | 0,0 | 193 | 有 | 40 |
| clip | 673×211 → 1089×311 | −19,−7 | 165 | 无 | 16 |
| crop | 1024×256 原尺寸 | −31,−53 | 255 | 有 | 16 |
| one | 1024×256 → 1023×255 | 5,3 | 255 | 无 | 16 |

## 两种取行写法

第一版在每一行上判断是否要缩放，临时行清空再追加。两种位数各四对，tall 中位快 17.9%、19.1%，
但 icon 从 2178.9 到 2259.7 纳秒、2197.2 到 2260.1 纳秒，各慢 3.7%、2.9%。
第二版把普通行和取样行的取法交给编译器分开，临时行按列数定长，按原位置覆盖。两处一起改，没单独量各自的影响。

两版各跑一个进程算一对，旧新、新旧交替共四对。下表按每次调用的纳秒数列 20 批中位和范围，末列是同序配对里新版用时更短的批数。
每个项目在两版各批的整张目标校验值相同。[抠色旧题](../../tools/base-bench/transparent.c)的尺寸和计次见 [B199](transparent.md)。

### AlphaBlend

| 位数 | 项目 | 旧 ns | 新 ns | 用时变化 | 旧范围 | 新范围 | 更快 |
|---|---|---:|---:|---:|---:|---:|---:|
| x86_64 | icon | 2223.1 | 2203.9 | -0.9% | 2177.2～5663.1 | 2164.3～2312.9 | 10/20 |
| x86_64 | same | 821365.7 | 809315.6 | -1.5% | 785181.2～1263487.5 | 779606.2～860375.0 | 12/20 |
| x86_64 | double | 860028.2 | 784250.0 | -8.8% | 830443.8～1087281.2 | 770443.8～807600.0 | 20/20 |
| x86_64 | odd | 596721.8 | 535725.0 | -10.2% | 566143.8～672306.2 | 524750.0～552937.5 | 20/20 |
| x86_64 | tall | 561021.8 | 451540.6 | -19.5% | 537431.2～675956.2 | 433368.8～469018.8 | 20/20 |
| x86_64 | down | 134911.2 | 131833.8 | -2.3% | 127575.0～412832.5 | 125165.0～138252.5 | 15/20 |
| x86_64 | clip | 584081.2 | 534121.8 | -8.6% | 556793.8～921231.2 | 519218.8～603181.2 | 19/20 |
| x86_64 | crop | 507990.7 | 424668.7 | -16.4% | 482431.2～621425.0 | 404412.5～489918.8 | 20/20 |
| x86_64 | one | 617350.0 | 588990.6 | -4.6% | 584850.0～740181.2 | 569500.0～649106.2 | 18/20 |
| i686 | icon | 2232.1 | 2284.1 | +2.3% | 2191.3～2322.8 | 2191.9～2384.6 | 4/20 |
| i686 | same | 791475.0 | 791000.0 | -0.1% | 769200.0～826500.0 | 765031.2～825037.5 | 9/20 |
| i686 | double | 834756.3 | 771293.8 | -7.6% | 804318.8～899506.2 | 752681.2～780256.2 | 20/20 |
| i686 | odd | 579687.5 | 527784.4 | -9.0% | 567300.0～602381.2 | 511581.2～547993.8 | 20/20 |
| i686 | tall | 548178.2 | 445381.2 | -18.8% | 533900.0～568412.5 | 428293.8～468087.5 | 20/20 |
| i686 | down | 129846.2 | 129095.0 | -0.6% | 122902.5～139457.5 | 121970.0～137825.0 | 12/20 |
| i686 | clip | 561643.8 | 527303.2 | -6.1% | 539025.0～583718.8 | 517325.0～540487.5 | 20/20 |
| i686 | crop | 488834.4 | 415006.3 | -15.1% | 473593.8～508506.2 | 404075.0～448375.0 | 20/20 |
| i686 | one | 595012.5 | 572231.2 | -3.8% | 575612.5～631550.0 | 556887.5～600318.8 | 18/20 |

### TransparentBlt

| 位数 | 项目 | 旧 ns | 新 ns | 用时变化 | 旧范围 | 新范围 | 更快 |
|---|---|---:|---:|---:|---:|---:|---:|
| x86_64 | icon | 873.2 | 846.9 | -3.0% | 823.0～924.7 | 817.5～1127.9 | 16/20 |
| x86_64 | tile | 13269.1 | 13069.5 | -1.5% | 12853.5～14379.8 | 12772.0～16821.5 | 11/20 |
| x86_64 | copy | 201070.0 | 203765.0 | +1.3% | 193016.7～276540.0 | 191213.3～233413.3 | 9/20 |
| x86_64 | up | 241698.4 | 182560.0 | -24.5% | 228766.7～268426.7 | 176953.3～201523.3 | 20/20 |
| x86_64 | down | 105793.3 | 104390.0 | -1.3% | 99590.0～117013.3 | 98800.0～118173.3 | 11/20 |
| x86_64 | mono | 15471.4 | 15412.9 | -0.4% | 14989.0～16213.2 | 15058.5～17084.8 | 10/20 |
| i686 | icon | 911.3 | 922.9 | +1.3% | 831.0～951.9 | 883.8～975.8 | 6/20 |
| i686 | tile | 12970.6 | 13005.9 | +0.3% | 12488.8～13559.8 | 12807.5～17387.8 | 8/20 |
| i686 | copy | 197221.6 | 197351.6 | +0.1% | 191353.3～224473.3 | 189320.0～239350.0 | 8/20 |
| i686 | up | 232151.6 | 179338.4 | -22.7% | 226130.0～264603.3 | 175013.3～229270.0 | 20/20 |
| i686 | down | 103866.6 | 102416.6 | -1.4% | 101090.0～118143.3 | 98640.0～111970.0 | 15/20 |
| i686 | mono | 15337.4 | 15425.3 | +0.6% | 14853.5～15815.5 | 15171.5～16886.0 | 4/20 |

大图放大和裁剪的收益最稳定，横向原宽时还能省下整行的采样。原尺寸和缩小的范围重叠较多。
32 位 icon 放大慢 2.3%，20 批里有 16 批更慢。抠色原尺寸的 64 位 copy 中位也高 1.3%。没有给小图再分一条路。
下列是 64 位第一对第一批的部分原始输出，末列是校验值。

~~~text
旧版
double 836581.2 144ff260
tall 560887.5 7421aa88
crop 507087.5 86f358a8
up 244780.0 18e304f0
新版
double 781012.5 144ff260
tall 451656.2 7421aa88
crop 415831.2 86f358a8
up 194773.3 18e304f0
~~~

## 像素对照

[缩窗单测](../../base/crates/host/src/calls/paint/bitmap/gdilife.rs)先把 10×6 裁到 6×3，再变更窗口尺寸。六种来源、三种窗口，各看正常、带洞和全裁掉。
来源覆盖单点、原宽、原尺寸、各缩小一列一行和两向缩放，按原图中点逐点核对。

[旧题](../../tools/base-bench/gdispeed.c)给 dump，64、32 位每份 12582912 字节，分别与旧版 cmp 相同。
另跑 11 组窗口题，64 位 92297 字节、32 位 92282 字节，各 565 行，分别与旧版 cmp 相同。去回车，与同一份 64 位 Windows 2025 卷逐行比，
各对 529、509 行，be_alpha、be_transparent、clip_ 和 ro_mono 开头的都对 68/68。其余不齐的仍留着。
32 位编入的 w_more.h:629 仍报 LONG 截断，没调用那题。两版都提示 NtGdiPatBlt 还没做需要来源的光栅操作。

## 沙盒外复测

底座报「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。本轮只验进程内离屏。
在有 rt 的仓库根运行下面这段。末尾另编一份 [xdraw](../../tools/nt-answers/chromium/xdraw.c)，把其中写远端窗口的 BitBlt
换为 AlphaBlend，左上 10×5 放大到 20×10。按 be_alpha_stretch 和[原题](../../tools/nt-answers/chromium/xdraw.windows-2025.txt)
推算，主人读回的前两点取下标 0、89，右边界外一点不变。这里是推算，未取这道变题的真机答案。真实桌面仍需另验。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/blendscale.XXXXXX")
trap 'rm -rf "$work"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline -j 3 --release --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
run_blend() (
    KEAINIE_HOME=$(mktemp -d "$work/drive.XXXXXX")
    export KEAINIE_HOME TMPDIR="$KEAINIE_HOME"
    trap 'rm -rf "$KEAINIE_HOME"' EXIT
    cd "$KEAINIE_HOME"
    timeout --foreground 55 "$work/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@"
)
cat > "$work/images.c" <<'C'
#define main window_main
#include "window.c"
#undef main
int main(void) {
    probe_memdc(); probe_stretch(); probe_text(); probe_text_more();
    probe_region(); probe_dibsec(); probe_blend(); probe_dibpal(); probe_alpha(); probe_dibdraw(); probe_rops();
    return 0;
}
C
for arch in x86_64 i686; do
    cc="$arch-w64-mingw32-gcc"
    for probe in blendscale transparent gdispeed; do
        "$cc" -O2 -Wall -Wextra -Werror -static "tools/base-bench/$probe.c" -o "$work/$probe.exe" -lgdi32 -lmsimg32
    done
    run_blend "$work/blendscale.exe"
    run_blend "$work/transparent.exe"
    run_blend "$work/gdispeed.exe" dump > "$work/$arch.dib"
    "$cc" -O2 -Itools/nt-answers "$work/images.c" -o "$work/images.exe" -luser32 -lgdi32 -ladvapi32 -lcomctl32
    run_blend "$work/images.exe" > "$work/$arch.txt"
    wc -c "$work/$arch.dib"
    awk '
        { sub(/\r$/, "") }
        NR == FNR { ref[$0] = 1; next }
        /^Window\/(be_alpha|be_transparent|clip_|ro_mono)/ {
            total++
            if ($0 in ref) matched++
            else print $0
        }
        END { print matched "/" total; exit (matched != 68 || total != 68) }
    ' tools/nt-answers/window/windows-2025.tsv "$work/$arch.txt"
done
sed 's/BitBlt(dc, 50, 40, 20, 10, mem, 0, 0, SRCCOPY)/AlphaBlend(dc, 50, 40, 20, 10, mem, 0, 0, 10, 5, (BLENDFUNCTION){AC_SRC_OVER, 0, 255, 0})/' \
    tools/nt-answers/chromium/xdraw.c > "$work/remote.c"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -static "$work/remote.c" -o "$work/remote.exe" -lgdi32 -luser32 -lmsimg32
    run_blend "$work/remote.exe" > "$work/remote.txt"
    grep '^XG/blt.*1 .*his=302010,892010,030201' "$work/remote.txt"
done
~~~
