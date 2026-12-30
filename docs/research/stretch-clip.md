# GDI 缩放前裁来源（B195）

依据微软「BitBlt」「StretchBlt」「StretchDIBits」「SetDIBitsToDevice」和
[Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)的 Window/memdc_negative、memdc_blt、stretch_mirror、stretch_rop、stretch_dibits、stretch_tall、sc_draw_half、dib_to_device。
沿用 ADR 0281、0282。上次[宽度减半](half-width.md)测的是取样和合点，这次从系统调用给带符号的坐标，查送到取样器之前的范围。

## 原来哪里会溢出

在 5c0e6ce55 上把 4×3 的图拷到 8×4 的内存图，用 [七项宿主测试和后加的两项](../../base/crates/host/src/calls/paint/bitmap/gdilife/stretch_clip.rs)核对整张目标。
头七项在 x86_64 调试版改前、改后的输出如下。

~~~text
test result: FAILED. 2 passed; 5 failed; 0 ignored; 0 measured; 1189 filtered out; finished in 0.01s
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 1189 filtered out; finished in 0.01s
~~~

| 输入 | 改前在哪一步停下 |
|---|---|
| 来源从 −2147483648 起，宽 2 | 算左边裁多少，减法溢出 |
| 来源从 2147483647 起，宽 2 | 算右端，加法溢出 |
| DIB 来源从 −2147483648 起，高 1 | 从图底换到图顶，减法溢出 |
| 来源从 −2147483648 起，宽 −2 | 反向取图，起点加宽度溢出 |
| 来源从 −2147483647 起，目标从 1 起，都是 2×1 | 走 BitBlt，对两边距离取负时报 `attempt to negate with overflow` |

[宿主](../../base/crates/host/src/calls/paint/bitmap/stretch.rs)共用 BitBlt 和 StretchBlt 的参数读取。
[NT 的 Mapping](../../base/crates/nt/src/stretch.rs)先用 64 位摆正两块，两边异号才翻。来源出界时从同一头按比例裁目标，两端分别舍去小数。
只在来源确实有交集后才乘目标长度，乘积最多 2 的 62 次方。DC 加原点，DIB 的纵坐标从下边数。来源和目标都用原尺寸时，[BitBlt](../../base/crates/host/src/calls/paint/bitmap.rs)和直接贴扫描线共用平移求交。
取样仍分两种。左上角为 1、逐行递增的 4×3 图缩到 3×2，COLORONCOLOR 下 StretchBlt 取 1、2、3 和 5、6、7，StretchDIBits 取 1、3、4 和 9、11、12。

## 核对

- NT 逐点数来源在图外的点，反推四种正负组合的传参。15 个起点 × 7 个来源宽度 × 6 个目标宽度 × 4 种符号 × 2 个入口，共 5040 组。另验同尺寸时两块相距 2147483648，仍能从负坐标读回正确的交集。
- 宿主另查两边同为负尺寸，BitBlt 和 StretchBlt 裁掉画布外的一列后都保留 7、8 和 11、12。不给来源时 BLACKNESS 保留裁剪孔洞，SRCCOPY 失败且不改图。
- 五个图外输入只按几何交集保护目标，沿用原有返回分支。真 Windows 的返回值和最后错误见[补题](questions-for-windows.md#self-b-020b195)。裁后轴长仍超出正 i32 的缩放不交给取样器。没验证极端坐标叠加旋转、从右往左的映射或实际桌面。

两架构各过 NT 46 项（stretch、dib、paint、gdi）、宿主位图 58 项，跳过文字和两项计时。头七项初测写缩放方式时多写了两个字节，后改成只写 COLORONCOLOR 的 16 位，重跑两架构宿主仍全过。
本轮用现有的 keainie-base 壳，加载新编的 x86_64 调试版 libbase_host.dylib 和同次构建的 .so。下面的沙盒外脚本会一并重编壳。

- [新题](../../tools/nt-answers/stretchclip.c)两种位数各 14 行，逐字相同。按输出的像素下标和值核对每张图，含没变的背景，各 448 点。镜像后两入口各改六点。五组图外来源两入口都没改点，其中两行原文如下。
- 单独编 [w_stretch.h](../../tools/nt-answers/w_stretch.h)，两种位数各 20 行，逐字相同。去掉回车后都与同一份 64 位真机卷对上 17 行。差的仍是 stretch_mode_bad、stretch_halftone、stretch_shrink，见 ADR 0282。没有独立 32 位卷。
- [dibscans](../../tools/nt-answers/dibscans.c)两种位数各答 `rows total=420 bad=0`，三组 far 均未改点。[dibscale half](../../tools/base-bench/dibscale.c)逐点检查通过，三种方式各五行校验值依次为 e653f580、63111580、5c0c7e00。未比较性能。
- 沙盒拒绝跨进程放句柄，报 `Operation not permitted (os error 1)`。xdraw 两种位数只编过，未运行。

~~~text
dc same ret=1 error=4660 changed=0
dib same ret=3 error=4660 changed=0
~~~

## 沙盒外复测

在带 rt、两种 MinGW 和 timeout 的仓库根执行。末项用原有的 xdraw 检查跨进程 BitBlt，保留输出与真机比。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_PROFILE_DEV_CODEGEN_UNITS=32 CARGO_PROFILE_DEV_STRIP=symbols
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -le 1400
work=$(mktemp -d "$CARGO_TARGET_DIR/clip.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline -j 3 -p base-host --target x86_64-apple-darwin --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so | head -1)
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
cat > "$work/old.c" <<'EOF'
#include <windows.h>
#include <stdio.h>
#include "w_stretch.h"
int main(void) { probe_stretch(); return 0; }
EOF
for a in x86_64 i686; do
    for f in tools/nt-answers/stretchclip.c tools/nt-answers/dibscans.c "$work/old.c" tools/base-bench/dibscale.c; do
        "$a-w64-mingw32-gcc" -std=c11 -O2 -static -Wall -Wextra -Werror -Itools/nt-answers "$f" -o "$work/${f##*/}.exe" -lgdi32 -luser32
    done
    "$a-w64-mingw32-gcc" -O2 -static tools/nt-answers/chromium/xdraw.c -o "$work/xdraw.exe" -lgdi32 -luser32
    (
        cd "$work"
        run() { timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@"; }
        run "$work/stretchclip.c.exe" > "$a.clip"
        cat "$a.clip"
        run "$work/dibscans.c.exe"
        run "$work/dibscale.c.exe" half
        run "$work/old.c.exe" > "$a.old"
        run "$work/xdraw.exe"
    )
    tr -d '\r' < "$work/$a.old" > "$work/clean.old"
    grep -Fxc -f "$work/clean.old" tools/nt-answers/window/windows-2025.tsv
done
cmp "$work/x86_64.clip" "$work/i686.clip"
~~~
