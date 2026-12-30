# GDI 把复杂区域裁到矩形里（B139⑨）

依据 [ADR 0289](../adr/0289-regions-and-clipping.md)、[窗口题](../../tools/nt-answers/w_region.h)和
[真 Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)。Window/clip_intersect_simple_after_hole 和
clip_intersect_keeps_hole 先从 16×8 的画面挖去 (2,2) 到 (4,4)，再分别裁到左侧两列、八列。
前者读回一个矩形，后者读回四个。Window/tn_clip_32768 的旋转裁剪有 92680 块，画面只看得到其中一部分。

## 每画一笔都可能重算

[宿主](../../base/crates/host/src/calls/paint/clip.rs)的 effective_region 把能画的地方和程序的裁剪、元区域取交集，
clip_target 还要裁到画布。此前[分带建区](region-bands.md)省掉了建区域时的反复合并，已经建好的区域碰到部分遮挡时，
[Region::combine](../../base/crates/nt/src/region.rs) 仍要收集上下边、排序、在各段分别开数组排左右端点。

RGN_AND 两边有一边是单个矩形时，可以直接取相交的行。若只有一条带，再从排好序的左右边二分找出相交的几块。
窗口整个盖住区域就直接复制，外框只算一次。部分覆盖时每块最多剩下一块，同带内原有的空隙不会被填上。
只有上下相邻两带可能变得完全一样，沿用建区域的接带和收小数组逻辑即可。两边都是复杂区域时仍用原来的逐段算法。

## 同机交替计时

[计时程序](../../base/crates/nt/examples/region_clip.rs)按行造阶梯，每块宽 2 高 1，第 x 列起点为 4x，奇数行右移 1。
在工作树 679dbbe68 上先加计时程序，再改算法。两版分别编 release，x86_64 经 Rosetta，aarch64 原生。
每架构 12 对，先旧后新和先新后旧轮换。每题先在计时外用逐块求交、重建区域的结果核对两个参数次序。
表内为每次纳秒数，每轮取平均再取 12 轮中位数。计入释放结果，未计造题、核对、系统调用、进程间传递和实际绘制。

| 题 | 行×列 | 剩几块 | 每轮次数 | x86_64 改前 → 改后 | aarch64 改前 → 改后 |
|---|---|---:|---:|---:|---:|
| 单块 | 1×1 | 1 | 200000 | 24 → 24.5 | 14 → 14 |
| 小图 | 32×4 | 78 | 2000 | 6874.5 → 688 | 4275.5 → 544 |
| 十行 | 16384×1 | 10 | 10000 | 2363 → 255.5 | 1472.5 → 224.5 |
| 千行 | 16384×1 | 1080 | 100 | 216716.5 → 5000.5 | 123795 → 4936.5 |
| 合带 | 16384×1 | 1 | 10 | 3380220.5 → 84279 | 1966243 → 75029 |
| 半宽 | 256×64 | 8192 | 30 | 726247 → 42344.5 | 517820 → 34924.5 |
| 全盖 | 256×64 | 16384 | 200 | 34733 → 21190 | 12248.5 → 8646.5 |
| 错开 | 256×64 | 0 | 30 | 660621.5 → 13286 | 488115.5 → 3957.5 |
| 单行 | 1×16384 | 6 | 30 | 717417 → 322.5 | 617020.5 → 279 |

除单块外，八题在两种架构各 12 对里每对都更快。单块仍走原逻辑，x86_64 中位数多 0.5 纳秒。
单行只在中间截 24 列，收益来自能跳过几乎所有块。合带最终只剩一块，过程中仍要为相交的各块分配临时空间。
这里没有重测异形窗口画一笔的总耗时，也没有改变跨进程矩形数量上限。

## 核对

- 按真机题逐个核对带孔矩形裁窄和裁宽后的坐标和块数。另把 3×3 的 512 种图形分别裁到 225 个矩形，
  左右、上下端点各从 -1 到 4 中选两个。交换参数再算，共 230400 次和原先逐段扫端点的结果比，连分带次序一起查。
- 用 16384 条阶梯裁到一列，查接成一块后留下的数组容量少于 16 个矩形。用 16384 块横带查恰好落在缝里和左右各留一列。

## 复测

在带 rt、两种 MinGW 和 timeout 的仓库根执行。先留够新建测试家和编底座的空间。
开头两轮分别给出两种架构的题名、原块数、结果块数和每次平均纳秒数。对照改前时，在旧版只加同一份 region_clip.rs，
分别留存新旧程序，每种架构交替跑 12 对。后半在沙盒外用底座跑 [rg_clip](../../tools/nt-answers/w_region.h) 的 48 行，
和真机逐行比。跨进程写回另按[画刷填区](brush-clip.md)复测。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_PROFILE_DEV_CODEGEN_UNITS=16 CARGO_PROFILE_DEV_STRIP=symbols
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -le 1400
work=$(mktemp -d "$CARGO_TARGET_DIR/clip.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
for arch in x86_64 aarch64; do
    (cd base && cargo build --offline --release -j 3 --target "$arch-apple-darwin" -p base-nt --example region_clip)
    "$CARGO_TARGET_DIR/$arch-apple-darwin/release/examples/region_clip"
done
(cd base && cargo build --offline -j 3 -p base-host --target x86_64-apple-darwin --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so | head -1)
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
cat > "$work/clip.c" <<'SRC'
#include <windows.h>
#include <stdio.h>
#include "w_memdc.h"
#include "w_region.h"
#include "w_dibdraw.h"
int main(void) {
    void *bits = NULL;
    rg_dc = CreateCompatibleDC(NULL);
    rg_bitmap = dibdraw_make(RG_W, -RG_H, 32, NULL, NULL, &bits);
    if (!rg_dc || !rg_bitmap || !bits) return 1;
    rg_bits = bits;
    rg_old_bitmap = SelectObject(rg_dc, rg_bitmap);
    rg_clip();
    SelectObject(rg_dc, rg_old_bitmap);
    DeleteObject(rg_bitmap);
    DeleteDC(rg_dc);
    return 0;
}
SRC
range='/^Window\/clip_fresh[[:space:]]/,/^Window\/clip_meta_more[[:space:]]/p'
sed -n "$range" tools/nt-answers/window/windows-2025.tsv > "$work/want"
test "$(wc -l < "$work/want")" -eq 48
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O2 -static -Itools/nt-answers "$work/clip.c" -o "$work/clip-$a.exe" -lgdi32 -luser32
    (
        cd "$work"
        timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/clip-$a.exe" > "$a.txt"
        tr -d '\r' < "$a.txt" | sed -n "$range" > "$a.got"
        diff -u want "$a.got"
        wc -l "$a.got"
    )
done
~~~
