# GDI 转过角度的位图（B195）

两种位数各 556 行原题、36 行新题，合并取样前后逐字节一致。和 Windows 2025 比，旋转后原尺寸的两张图对齐，放大两倍的两张图各漏 3 点，斜切再旋转的一张差 12 点。

## 三个角和两种行宽

依据微软文档「PlgBlt」「BitBlt」「StretchBlt」「StretchDIBits」「SetWorldTransform」「Ternary Raster Operations」及
[Windows 2025 的窗口答卷](../../tools/nt-answers/window/windows-2025.tsv)。沿用 [ADR 0281](../adr/0281-memory-dc-bitblt.md)、[0282](../adr/0282-stretch-blt.md) 和 [0289](../adr/0289-regions-and-clipping.md)。
B195 测过横平竖直的放大。目标转过角度时另走一条路，和 PlgBlt 各自算读得到的部分、换单色、按行找点、写回。改前定下两项要求：两种位数的输出分别和原版相同，有真机答案的画面要能独立核对。取整没把握的地方只出题。

- 三个角对应请求的整块来源。举例说，请求 6×4，实际只有中间 4×2 读得到。掩码第二行比第一行晚 6 位，像素第二行只晚 4 点。先把坐标换到快照内，再按快照行宽寻址。
- PlgBlt 的三个角仍按整像素，转过的矩形仍用 1/16 像素，分别交给原来的 `base_nt::blend::skewed`。这两个单位是旧底座的做法。没有从答案推断新规则。
- 直接拷贝时在读到的目标里换掉命中的点。其他光栅操作先算整块，再恢复没有来源的点。否则即使给这些点补黑，做 SRCAND 时仍会把外面擦掉。

[四题](../../base/crates/host/src/calls/paint/bitmap/gdilife/skew.rs)从宿主的系统调用入口画到内存图。第一题逐行查 be_plgblt_skew 的黑条。第二题把 turn、mask、clip_exclude 合用，来源四周各缺一格，掩码起点横移一位，裁掉一个本该画到的点，连底色最高字节一起查。这一组合仅作回归检查。
第三题查 sh_map_turned 的 blt，再做相与和两次异或。第四题查 sc_draw_turned 的 dibits，第一行在内存末尾。旧版四题已过，后来加的相与只在新版测过。

## 哪几处还差

旧版 784077617 和新版均用同一份 rt、同一份 exe，x86_64 调试版底座，无头、单显示器。每次在新家里跑，串行。原题按整行核对 be_plgblt 开头两行、dibdraw_mask_ 七行、sh_map_ 五行、sc_draw_ 六行，去掉回车。两种位数共用同一份真机答卷，各对 12/20。八行未齐的是 sh_map_advanced、sh_map_turned 和 sc_draw_ 全部六行，长行里还有其他操作。

单取其中五张旋转图，按每张 22×18 点比较。放大的 stretch、dibits8 漏的都是从零起算的 (16,8)、(15,9)、(13,12)。plg 差的 12 点中，(9,7) 真机红、底座黑，(11,7) 真机黑、底座白。旧版、新版和两个位数的差异相同。

[补题](../../tools/nt-answers/skewblt.c)让每个点都有自己的编号。六组变换下，底座的 stretch 和 dib 都相同，同一目标改给三个角（box）后依次差 0、12、18、17、18、0 点。两种位数的 36 行相同，等[真机答卷](questions-for-windows.md#self-b-008b195)。原题编 32 位时在未调用的 w_more.h:629 有旧的 LONG 截断警告。原题还报告转过的 AlphaBlend、TransparentBlt 和变换后的 MaskBlt 等未做。

~~~text
556  205582 x86_64.final
556  205575 i686.final
 36   15444 x86_64-skew.final
 36   15444 i686-skew.final
~~~

## 调试版计时

只查重构有没有拖慢，未量发布版和桌面。64 位进程，128×96 到 224×192，同一张图每批贴八次，计入 GdiFlush，预热一批后量五批。机器上没有同时跑本轮别的重活，没查其他进程。每格是各批平均每次的微秒数。中间版逐点展开迭代器，后两项变慢，最后改用逐行遍历。三版每批目标校验值都是 c6bfde85、d0ce8fff、d0ce8fff。

| 接口 | 原版 | 中间版 | 最后 |
|---|---|---|---|
| PlgBlt | 7484.09、7242.56、7276.45、7089.62、7120.75 | 7448.74、6988.79、6934.56、6804.74、6639.45 | 5885.93、5897.24、5920.20、5880.19、5880.44 |
| StretchBlt | 6673.79、6819.62、6829.98、6819.55、6809.96 | 7675.80、7678.76、7695.54、7674.07、7662.70 | 6864.44、6760.44、6780.02、6835.14、6786.70 |
| StretchDIBits | 6640.02、6663.99、6724.99、6868.57、6759.71 | 7596.06、7617.66、7624.45、7624.48、7619.73 | 6869.05、6780.01、6776.65、6788.77、6765.34 |

上表三版用了同一个临时程序。整理成[复测程序](../../tools/base-bench/skewblt.c)时显式清零目标，并检查 StretchDIBits 的行数。各版只跑一轮，不能用来判断不到百分之一的差别。

## 沙盒外复测

沙盒跨进程放句柄报 `Operation not permitted (os error 1)`，只验进程内离屏，未验真实桌面。带 rt 的仓库根可运行下段。最后的 xdraw 只查跨进程 BitBlt。比旧版时用同一份题在 784077617 构建的底座另跑一次，比同位数两份输出。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/skewblt.XXXXXX")
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "$work/home"' EXIT
(
    cd base
    for t in x86_64-apple-darwin aarch64-apple-darwin; do
        cargo test --offline -j 3 --target "$t" -p base-host --lib -- --test-threads=1 gdilife::skew
    done
    cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$so"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
run_skew() (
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
    probe_blend(); probe_shapes(); probe_scale(); probe_dibdraw(); probe_rops();
    probe_memdc(); probe_stretch(); probe_region(); probe_dibsec(); probe_dibpal(); probe_alpha();
    return 0;
}
C
echo "$work"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O2 -Itools/nt-answers "$work/images.c" -o "$work/$a.exe" -luser32 -lgdi32 -ladvapi32 -lcomctl32
    "$a-w64-mingw32-gcc" -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/skewblt.c -o "$work/$a-skew.exe" -lgdi32
    run_skew "$work/$a.exe" > "$work/$a.txt"
    run_skew "$work/$a-skew.exe" > "$work/$a-skew.txt"
    wc -lc "$work/$a.txt" "$work/$a-skew.txt"
done
cmp "$work/x86_64-skew.txt" "$work/i686-skew.txt"
x86_64-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/base-bench/skewblt.c -o "$work/bench.exe" -lgdi32
run_skew "$work/bench.exe"
x86_64-w64-mingw32-gcc -O2 -static tools/nt-answers/chromium/xdraw.c -o "$work/xdraw.exe" -lgdi32 -luser32
run_skew "$work/xdraw.exe"
~~~
