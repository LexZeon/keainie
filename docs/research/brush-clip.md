# GDI 画刷填区时的裁剪（B139⑨）

[微软 Clipping Regions](https://learn.microsoft.com/windows/win32/gdi/clipping-regions) 和
[Windows 2025 原卷](../../tools/nt-answers/window/windows-2025.tsv)的 Window/rgn_draw_fill、rgn_draw_invert、
clip_exclude、dibdraw_tile_0_region 给出填色、反色、挖洞和图案的逐点结果。
[跨进程原卷](../../tools/nt-answers/chromium/xdraw.windows-2025.txt) XG/clipping_fill 中，主人看到新颜色，子窗口仍是原色。
沿用 [ADR 0289](../adr/0289-regions-and-clipping.md)。下面固定的是底座两步之间的时序，真机卷只作画面依据。

## 沿着新建的区域往下查

在 37a036465 上复查[带变换的区域](ext-region.md)。把它交给画刷以后，原来的几块还在，写进画面时却有两处丢了范围。
两处都在原有的[画刷绘制](../../base/crates/host/src/calls/paint/clip.rs)里。此前的[贴图](blt-shrink.md)和[贴扫描线](dib-scans.md)走别的入口。

- 画之前先问 DC 画布和裁剪，分成小块。真正落笔时宿主按窗口新大小调整画布。Surface::brush 和 blt 要求整块放得下，横跨新边缘的块会整块消失。现在在取得画布后，每块再和当前画布取交集。画布从 (0,0) 起，裁右边和下边不会改变图案起点。DIB 仍按原来的块读写。
- 画在别的进程的窗口上，读来整张外框作底，画过的范围也只记一个外框。原来写回时连孔里的旧底色也交了，可能盖掉主人刚画的东西。现在把画刷实际落到的矩形列表交给[写回](../../base/crates/host/src/calls/paint/afar.rs)。每块都要在本次脏矩形内。其他画法原有的裁剪仍与脏矩形取交集，交集空就不写。

## 固定先后，读回整张画布

[测试](../../base/crates/host/src/calls/paint/bitmap/gdilife/ext_region.rs)先把取完位置以后的代码原样拆出。
x86_64 改前 `5 passed; 4 failed`，原五题都过。缩窗从 8×5 开始，画 (1,1) 起的 6×3。两张窗口表通过现成的进程内替身传递图块，读图缺省白底，主人已经涂黑。没有开服务器。

| 用例 | 改前 | 修后核对 |
|---|---|---|
| 缩到 5×5，填色 | 25 点全零 | 12 点为 0x123456，外面 13 点仍为零 |
| 缩到 8×3，反色，排掉中间两列 | 24 点全零 | 8 点四字节全反，含最高字节 |
| 缩到 6×3，3×2 图案，第二行挖洞 | 只留下一个 2 | 第一行 5、6、4、5、6，第二行 2、空、空、2、3 |
| 镜像平移的框，另裁掉两列 | 首处 (5,1) 报 `left: 16777215`、`right: 0` | 12×8 全查，框外、框内的孔和去掉的两列都留黑 |
| 另补局部写回 | 未跑旧版 | 四种裁剪各查 96 点，覆盖全空、只剩两头、完全错开和刚好相接 |

两架构宿主各 `69 passed; 0 failed; 1 ignored`，含上述五题、原区域五题、位图、映射、私有 DC 和 farchild。跳过计时和文字。
在 base 目录，按架构分别设 arch 为 x86_64、aarch64。使用单线程测试，CARGO_PROFILE_TEST_OPT_LEVEL=1、CARGO_PROFILE_TEST_CODEGEN_UNITS=16、CARGO_PROFILE_TEST_STRIP=symbols，调试信息和增量关闭，环境同下。只复测这组用：

    cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- --test-threads=1 calls::paint::bitmap::gdilife:: calls::paint::map:: calls::paint::private:: calls::family::tests::farchild --skip ::measure --skip ::time

## 还没验的

只处理矩形范围。两边同时画同一块仍可能互相覆盖，图案内部的透明点也没有单独列成不能写的区域。窗口同时移动、改变父子遮挡、碎到超过进程间单条消息容量的区域都未验证。没测耗时和真实桌面。

初编前 target-cx 已有 1922480 KiB，编完达 2367464 KiB，超过 2 GiB。清掉构建缓存后逐架构测试，没再建 Windows 测试家。
在带 rt、两种 MinGW 和 timeout 的仓库根，留足空间再跑。下列命令用同一份真机卷核对两种位数各 35 行内存图、4 行跨进程画图。旧题核对常规情况，缩窗和两次落笔的先后由上面的单测固定。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_PROFILE_DEV_CODEGEN_UNITS=16 CARGO_PROFILE_DEV_STRIP=symbols
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -le 1400
work=$(mktemp -d "$CARGO_TARGET_DIR/brush.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline -j 3 -p base-host --target x86_64-apple-darwin --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so | head -1)
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
cat > "$work/brush.c" <<'SRC'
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
    rg_draw();
    rg_clip();
    SelectObject(rg_dc, rg_old_bitmap);
    DeleteObject(rg_bitmap);
    DeleteDC(rg_dc);
    dibdraw_tiles();
    return 0;
}
SRC
keys='^Window/(rgn_draw_|clip_exclude|dibdraw_tile_)'
grep -E "$keys" tools/nt-answers/window/windows-2025.tsv > "$work/want"
far='^XG/(fill|invert|inside_fill|clipping_fill)[[:space:]]'
grep -E "$far" tools/nt-answers/chromium/xdraw.windows-2025.txt > "$work/far-want"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O2 -static -Itools/nt-answers "$work/brush.c" -o "$work/brush-$a.exe" -lgdi32 -luser32
    "$a-w64-mingw32-gcc" -O2 -static tools/nt-answers/chromium/xdraw.c -o "$work/xdraw-$a.exe" -lgdi32 -luser32
    (
        cd "$work"
        run_probe() { timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@"; }
        echo "$a"
        run_probe "$work/brush-$a.exe" > "$a.txt"
        tr -d '\r' < "$a.txt" | grep -E "$keys" > got
        diff -u want got
        run_probe "$work/xdraw-$a.exe" > "xdraw-$a.txt"
        tr -d '\r' < "xdraw-$a.txt" | grep -E "$far" > far-got
        diff -u far-want far-got
        wc -l got far-got
    )
done
~~~
