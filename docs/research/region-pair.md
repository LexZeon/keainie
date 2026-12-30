# 两个复杂区域相交（B139⑨）

据 [ADR 0289](../adr/0289-regions-and-clipping.md)、[区域题](../../tools/nt-answers/w_region.h)和
[真 Windows 答卷](../../tools/nt-answers/window/windows-2025.tsv)，Window/rgn_combine_and 只留两边都有的点。
rgn_stack_same、rgn_stack_wider 规定读回矩形的排法。上下挨着的两排，整排横段完全相同才能接高。
clip_meta、clip_meta_more 和 clip_exclude 给出先设元区域再裁剪、挖洞后的可见范围。

## 每画一笔都要取交集

[宿主](../../base/crates/host/src/calls/paint/clip.rs)的 effective_region 从系统可见区域开始，
依次和程序裁剪、元区域相交。系统区域可能已扣掉遮住窗口的部分，程序也可以指定一个带孔的区域。
前次[直接用矩形裁](region-clip.md)只处理至少一边是单块的情形。两边都有多块时，
原来要收集上下边、排序，在每段高度重新找出双方的横段，再把所有左右端点排一遍。

[Region::combine](../../base/crates/nt/src/region.rs) 对两边都多块的 RGN_AND 直接利用原来的次序。

1. 按首尾两块取重叠行的范围，用二分排掉范围外的矩形。首版只跳过前面的行，
   即使两图上下分开，取下一条带也可能扫完几万块。终版加了下边界和「上下分开」对照。
2. 两边各看一条带。上下有交集才查横段，先到底的先换下一条，同时到底就一起换。
   横段同理，二分跳过另一边左起点之前的整段，再按右端顺序走。每次至少换掉一段。
3. 同一带内各段间的空隙仍在，交集也从左到右排好。和原来的建区共用接带判断，刚写完一条就和上条比。
   一条高带遇到很多矮带时，结果重复的只保留一份，空行两侧仍分开。

交集本身仍可能很大。例如一组竖条穿过多排分开的横条，每个交叉点都得留下一块。
同一条高带跨多行时也会反复查看横段。没改并集、差集、异或、FrameRgn 内部的通用算法和跨进程块数上限。

## 同机交替计时

在 8d1869932 的 base-nt 和改后版本编同一份[计时程序](../../base/crates/nt/examples/region_pair.rs)，
release，x86_64 经 Rosetta，aarch64 原生。每架构 12 对，先旧后新、先新后旧轮换。
每次运行先在计时外核对两个参数次序及预期的全部矩形。表内是每轮平均纳秒数取 12 轮中位数，
计入释放结果。没计造题、检查、系统调用、跨进程传递和画图。

前六题每块宽 3 高 1，横向步长 4，奇数行右移一列。另一张图整体右移一列，每块剩两列。
上下分开把宽图下移一行。局部只取高图中间十行，错开把高图右移三列，合带用两根竖条裁高图，只有一根在图内。
窄条用 128 行的阶梯穿过 4096 段里靠中间的一段。

| 题 | 两边块数 | 结果块数 | 每轮次数 | x86_64 改前 → 改后 | aarch64 改前 → 改后 |
|---|---:|---:|---:|---:|---:|
| 单块 | 1、1 | 1 | 200000 | 24 → 24 | 14 → 14 |
| 两块 | 2、2 | 2 | 40000 | 381.5 → 51 | 218.5 → 37 |
| 小图 | 128、128 | 128 | 1000 | 11033.5 → 1313 | 7521 → 1057.5 |
| 高图 | 16384、16384 | 16384 | 5 | 4544891.5 → 119095.5 | 2671475 → 104979 |
| 宽图 | 16384、16384 | 16384 | 10 | 1721937 → 153633 | 1536645.5 → 111435 |
| 网格 | 16384、16384 | 16384 | 10 | 1517249.5 → 148910 | 1186078.5 → 112475 |
| 上下分开 | 16384、16384 | 0 | 200000 | 9 → 6 | 6 → 4 |
| 局部 | 16384、10 | 10 | 5000 | 2409 → 286.5 | 1519 → 253.5 |
| 错开 | 16384、16384 | 0 | 5 | 3704420.5 → 65658 | 2348416.5 → 55791 |
| 合带 | 16384、2 | 1 | 5 | 3513287 → 132666.5 | 2095416 → 110083 |
| 窄条 | 4096、128 | 128 | 2 | 17935781.5 → 4333 | 15936739.5 → 4072.5 |

单块沿用旧逻辑，中位数不变。其余十题在两架构各 12 对里都更快。窄条一题的差距特别大，
旧算法每一行都要处理 4096 段的端点，新算法在排好的宽带里二分找到窄条的位置。这一题不能代表整笔绘图的提速。

## 核对画面

- 三行三列任意选格子，共 512 种图。每两张按位与取得预期图，核对整个矩形数组，连次序一起比，共 262144 对。
- 一条 1024 段的横带跨过 299 条短带，中间留一行空白。双向和原来的扫端点结果比，
  两组各 512 段，上下没误接。另查返回数组的容量不超过结果块数的四倍。
- [宿主离屏测试](../../base/crates/host/src/calls/paint/bitmap/gdilife/clip_select.rs)先照 clip_meta 挖洞，再选带另一个洞的裁剪。
  两个洞各挡住 6 点，重合 1 点。外框交集 8×6，PatBlt 应写黑 37 点，其余 91 点都应是白色。

两种架构各跑 NT 绘图 105 题、宿主绘图 87 题，全过。另有一题 cropped_cost 默认忽略，没跑字体和计时。
复测单测时，在 base 下用下方环境变量，把 arch 分别设成 x86_64 和 aarch64。宿主另设
CARGO_PROFILE_TEST_OPT_LEVEL=1、CARGO_PROFILE_TEST_CODEGEN_UNITS=16、CARGO_PROFILE_TEST_STRIP=symbols。

    cargo test --offline -j 3 -p base-nt --lib --target "$arch-apple-darwin" -- --test-threads=1 region::tests:: paint::tests:: gdi::tests:: xform::tests:: shape::tests:: scroll_area::tests:: view::tests:: path::tests:: stretch::tests:: line::tests:: --skip registry::
    cargo test --offline -j 3 -p base-host --lib --target "$arch-apple-darwin" -- --test-threads=1 calls::paint:: calls::family::tests::farchild --skip ::measure --skip ::time --skip bitmap::text::

## 复测

在仓库根跑本版的十一题。对照改前时，从 8d1869932 取 base 工作区原版，加入同一份 region_pair.rs，
分别留存两版程序，在每种架构上交替跑 12 对。输出为题名、两边块数、结果块数和平均纳秒数。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/bands.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
for arch in x86_64 aarch64; do
    (cd base && cargo build --offline -j 3 --release -p base-nt --target "$arch-apple-darwin" --example region_pair)
    "$CARGO_TARGET_DIR/$arch-apple-darwin/release/examples/region_pair"
done
~~~

在有 rt、两种 MinGW 和 timeout 的仓库根，留够构建和新建测试家的空间，再用两种位数跑离屏题。
本轮为控制磁盘占用，底座用 dev，优化级别 1、16 个代码生成单元、去符号，保留运行文件后清编译缓存。
PE32 和 PE32+ 都输出 `black=37 errors=0`。下方命令用 release，另留编译缓存。
沙盒里跨进程放句柄报 `Operation not permitted (os error 1)`，这道题只验进程内。
真窗口遮挡、跨进程刷新仍需另测，命令见[画刷填区](brush-clip.md)。

本轮开工时 target-cx 已有 1956 MiB。为分架构编译，用 gzip 无损压缩了十个旧计时库和七个 WIC 测试产物。
在有空间的工作目录里可用下列命令还原。

    gunzip target-cx/{gdispeed,b3,self-b-0{02,07,11}}/*/libbase_host.dylib.gz
    gunzip target-cx/b026/*-adam.exe.gz target-cx/b026/wicadam.o.gz target-cx/self-b-017/{x86_64,i686}.{exe,o}.gz

以下为离屏复测命令。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/pair.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline --release -j 3 -p base-host --target x86_64-apple-darwin --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
so=$(find "$b/build" -name winemac.so | head -1)
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
cat > "$work/pair.c" <<'SRC'
#include <windows.h>
#include <stdio.h>

/* Window/clip_meta、clip_meta_more、clip_exclude，再在后一层裁剪挖一个交错的洞。 */
int main(void) {
    HDC dc = CreateCompatibleDC(NULL);
    BITMAPINFO info = {0};
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = 16;
    info.bmiHeader.biHeight = -8;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    void *bits = NULL;
    HBITMAP bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, NULL, 0);
    if (!dc || !bmp || !bits) return 1;
    HGDIOBJ old = SelectObject(dc, bmp);
    if (!old || !PatBlt(dc, 0, 0, 16, 8, WHITENESS) ||
        !IntersectClipRect(dc, 0, 0, 9, 6) || !ExcludeClipRect(dc, 3, 2, 6, 4) ||
        !SetMetaRgn(dc) || !IntersectClipRect(dc, 1, 0, 16, 8) || !ExcludeClipRect(dc, 5, 3, 8, 5) ||
        !PatBlt(dc, 0, 0, 16, 8, BLACKNESS)) return 2;
    GdiFlush();
    int errors = 0, black = 0;
    for (int y = 0; y < 8; ++y) for (int x = 0; x < 16; ++x) {
        int a = x < 9 && y < 6 && !(x >= 3 && x < 6 && y >= 2 && y < 4);
        int b = x >= 1 && !(x >= 5 && x < 8 && y >= 3 && y < 5);
        DWORD rgb = ((DWORD *)bits)[16*y+x] & 0xffffff;
        errors += rgb != (a && b ? 0 : 0xffffff);
        black += rgb == 0;
    }
    printf("black=%d errors=%d\n", black, errors);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    return errors != 0;
}
SRC
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O2 -Wall -Werror -static "$work/pair.c" -o "$work/pair-$a.exe" -lgdi32
    (
        cd "$work"
        timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/pair-$a.exe"
    )
done
~~~
