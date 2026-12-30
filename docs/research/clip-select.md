# GDI 选裁剪时遇到 DC 换人（B139⑨）

据 [ADR 0289](../adr/0289-regions-and-clipping.md) 和 [Windows 2025 原卷](../../tools/nt-answers/window/windows-2025.tsv)，
[区域题](../../tools/nt-answers/w_region.h) Window/clip_ext_fresh_and 在 16×8 位图上给 (4,4) 到 (12,12)。
GetClipRgn 读回下边是 12，GetClipBox 只到 8。首次取交集时提前裁到图内，换上更大的图就会漏画。
[路径题](../../tools/nt-answers/w_path.h) Window/path_clip_fresh 同样有五种合并方式。
[更新区题](../../tools/nt-answers/w_locked.h) Window/lk_exclude 扣掉客户区里的矩形后，框内外各问一点，答 0、1。

## 先固定删掉旧 DC 的时刻

微软 [DeleteDC](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-deletedc) 规定删除指定的设备上下文，
[SelectClipRgn](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-selectcliprgn) 把区域副本选入指定 DC。
在 ac25c2e8d 上，程序裁剪和元区域写回时只查低 16 位。旧 DC 算完区域、还没写回时，另一条线程可以删掉它，
新 DC 又占了同一格。旧的一笔就能把空区域写进新 DC。

[单测](../../base/crates/host/src/calls/paint/bitmap/gdilife/clip_select.rs)用单线程固定先后，确认两把句柄低位相同、全值不同。
新图四个白点，只许涂黑后三点。迟到的写回之后用 PatBlt 涂全图。改前 x86_64 报：

~~~text
test calls::paint::bitmap::gdilife::clip_select::retired_clip ... FAILED
  left: [16777215, 16777215, 16777215, 16777215]
 right: [16777215, 0, 0, 0]
test result: FAILED. 3 passed; 1 failed; 0 ignored; 0 measured; 1227 filtered out; finished in 0.01s
~~~

现在 [set_clipping](../../base/crates/host/src/calls/paint/clip.rs) 和 push_paint 一样先锁 DC 表。
整只句柄仍然相同才取裁剪表锁，写完才释放。查窗口和合并区域都在这两把锁外。
这题验证底座回收后的隔离。没有量真 Windows 在删除和绘制并发时的返回值，也没有改 SaveDC、RestoreDC 与删除并发的处理。

## 五处选裁剪，共用一次合并规则

ExtSelectClipRgn 先处理空句柄和镜像，[SelectClipPath](../../base/crates/host/src/calls/paint/bitmap/path.rs) 先判断合并方式再取走路径，
IntersectClipRect、ExcludeClipRect 先把逻辑矩形换成设备坐标，[ExcludeUpdateRgn](../../base/crates/host/src/calls/paint/locked.rs) 先换原点。
这五处把设备坐标的区域交给 select_device_clip。替换、首次取交集都直接收下给定区域。其他运算有裁剪沿用原形，没有就拿整个 DC 起算。

| 试题 | 核对项 |
|---|---|
| five_modes | 新 DC 和已有 8×8 裁剪，区域和矩形路径各五种方式。20 组共查 4160 个坐标的裁剪归属、2560 个画后像素。另查有效区域种类和路径消耗。 |
| rejected_selections | 空句柄取交集不设错，错误合并方式报 87。路径给错方式仍有四点，空路径失败后已消耗。清除裁剪后读回无。 |
| rectangles_keep_meta_and_saved_clip | 反向矩形挖孔后转为元区域。扣光答 1，交空答 3，恢复后原裁剪仍高八行，和元区域相交只剩六行。 |
| retired_clip | 同格重用后读回一白三黑。 |
| exclude_update | 改后加测窗口表，客户区原点 (8,31)。无更新答 2，有更新答 3，(230,130) 不可见，(190,130) 可见。 |

## 两种架构的结果

底座两种架构的全目标 Clippy（禁警告）都过，两工作区格式都过。
宿主绘图每种架构 `86 passed; 0 failed; 1 ignored`，含新五题，忽略的是 cropped_cost 计时。
NT 绘图每种架构 `103 passed; 0 failed; 0 ignored`。下方复测命令通过 bash -n 和 ShellCheck，
取真机行数为 54，编出 PE32+ x86-64、PE32 Intel 80386。没运行这两个程序。

## 复测

在 base 里分别设 arch 为 x86_64、aarch64，沿用下方环境变量，另设 CARGO_PROFILE_TEST_OPT_LEVEL=1、CARGO_PROFILE_TEST_CODEGEN_UNITS=16、CARGO_PROFILE_TEST_STRIP=symbols。
宿主跳过字体和耗时测试。单独跑上面五题可把宿主筛选项换为 gdilife::clip_select::。

    cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- --test-threads=1 calls::paint:: calls::family::tests::farchild --skip ::measure --skip ::time --skip bitmap::text::
    cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- --test-threads=1 region::tests:: paint::tests:: gdi::tests:: xform::tests:: shape::tests:: scroll_area::tests:: view::tests:: path::tests:: stretch::tests:: line::tests:: --skip registry::

初编前 target-cx 已约 1.8 GiB，初编完 2376900 KiB，超过 2 GiB。清掉本轮宿主和 NT 编译缓存，逐架构验证。
没有足够空间再建 C 盘。沙盒外在有 rt、两种 MinGW、timeout 的仓库根跑下列命令，两种位数各对照 48 行区域、5 行路径和 1 行更新区。
旧题覆盖普通调用，不能保证撞上删 DC 的时刻。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_PROFILE_DEV_CODEGEN_UNITS=16 CARGO_PROFILE_DEV_STRIP=symbols
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -le 1400
work=$(mktemp -d "$CARGO_TARGET_DIR/clip-select.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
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
#include "w_path.h"
#include "w_locked.h"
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
    probe_path();
    probe_path_more();
    probe_path_left();
    probe_locked();
    return 0;
}
SRC
range='/^Window\/clip_fresh[[:space:]]/,/^Window\/clip_meta_more[[:space:]]/p'
extra='/^Window\/(path_clip|path_clip_line|path_clip_fresh|path_left_bad_mode|path_left_empty|lk_exclude)[[:space:]]/p'
select_rows() { sed -En -e "$range" -e "$extra" | LC_ALL=C sort; }
select_rows < tools/nt-answers/window/windows-2025.tsv > "$work/want"
test "$(wc -l < "$work/want")" -eq 54
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O2 -static -Itools/nt-answers "$work/clip.c" -o "$work/clip-$a.exe" -lgdi32 -luser32
    (
        cd "$work"
        timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/clip-$a.exe" > "$a.txt"
        tr -d '\r' < "$a.txt" | select_rows > "$a.got"
        diff -u want "$a.got"
        wc -l "$a.got"
    )
done
~~~
