# GDI 建区域时变换矩形（B139⑨）

微软 [ExtCreateRegion](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-extcreateregion)
允许给区域数据指定变换。[XFORM](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-xform)
规定六个数怎样变换坐标，[GetRegionData](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-getregiondata)
能读回结果。原来只要第一个参数非空，连恒等变换都返回 0。
[ADR 0289](../adr/0289-regions-and-clipping.md) 和[分带区域](region-bands.md)已有无变换的读回和合并依据。

## 能直接算清楚的部分

[入口](../../base/crates/host/src/calls/paint/clip.rs)按原来的规则核头和矩形个数。
[真机卷](../../tools/nt-answers/window/windows-2025.tsv)的 Window/rgn_ext_create 所给外框只有 1×1，三块矩形却合成了五块，外框 9×6。
因此按矩形算，保留相互间的空隙。每次最多读 256 块，全部读到并变换成功才合并、建句柄。未传矩阵时也这样分批读。

- 横竖边不变向或只交换方向时，两个对角已能定出新矩形的四条边。照 XFORM 把两点分别变过去，再按大小定左右和上下。沿用原来空块、反向块不参与合并的规则。
- 只接变换后边界能精确表示成整数的。FLOAT 乘本地支持的 28 位坐标，用 f64 存得下。加平移后检查有没有小数，再分别减回去，防非常小的偏移消失。比如 1 和 7 各乘一半再减半格，结果 0 和 3，可以接。
- 变换前后都限在 Window/rgn_rect_limit 测得的 CreateRectRgn 范围。它只是本地保护界限。小数边、斜边、压扁、超范围仍不建区域，不用外框填掉孔。真机如何分带和报错见[问题](questions-for-windows.md#self-b-021b139)。

## 直接调用宿主

在 a46f7f73c 上用调试版单线程跑[五题](../../base/crates/host/src/calls/paint/bitmap/gdilife/ext_region.rs)。
x86_64 先测前三题，改前报 `底座还没做 NtGdiExtCreateRegion 的 带变换的（子号 1）`、`0 passed; 3 failed`，改后 `3 passed; 0 failed`。加后两题后，两架构各过宿主 63、NT 48 项。

1. 恒等和未传变换都按真机原卷三块输入，核头、外框、五块的顺序和原缓冲。
2. 8×6 的框挖掉中间 4×2。横竖各取正负半倍、一倍、一倍半，再选是否互换轴，平移到 (12,12)。选作裁剪、删原区域句柄、整幅涂黑。用目标点中心反推是否在框内，两架构各验 72×24×24＝41472 点，孔里和框外都白。
3. 负平移读回两块。另验少一字节、第二块才碰到半格、斜切、压扁、非数和极大系数时没有交付局部区域。
4. 相接的 513 块横条分三批读，原样、缩半镜像都合成一块。末块少一列时不交付前 512 块。
5. 半格抵消、平移尾数丢失、两端临界坐标。只检查实现边界，没把未支持项的返回值当作真机答案。

`target-cx` 开始 1921836 KiB，初编整个宿主后 2367308 KiB，超过 2 GiB。清理本次构建缓存后分架构跑。
本轮没有起 Windows 进程，未测真实桌面、吞吐和大批交错矩形的内存峰值。[新题](../../tools/nt-answers/extregion.c)和旧题入口均只编过两种位数。

## 沙盒外复测

在带 rt、两种 MinGW 和 timeout 的仓库根运行。只跑内存区域。旧题用同一份真机卷核九行。新题按位数分别保留终端输出，待和真机对照。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_PROFILE_DEV_CODEGEN_UNITS=16 CARGO_PROFILE_DEV_STRIP=symbols
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -le 1400
work=$(mktemp -d "$CARGO_TARGET_DIR/rgn.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline -j 3 -p base-host --target x86_64-apple-darwin --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so | head -1)
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
cat > "$work/old.c" <<'SRC'
#include <windows.h>
#include <stdio.h>
#include "w_memdc.h"
#include "w_region.h"
int main(void) { rg_objects(); return 0; }
SRC
grep '^Window/rgn_ext_' tools/nt-answers/window/windows-2025.tsv > "$work/want"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O2 -static -Itools/nt-answers "$work/old.c" -o "$work/old-$a.exe" -lgdi32 -luser32
    "$a-w64-mingw32-gcc" -std=c11 -O2 -static -Wall -Wextra -Werror tools/nt-answers/extregion.c -o "$work/$a.exe" -lgdi32
    (
        cd "$work"
        run() { timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@"; }
        echo "$a"
        run "$work/$a.exe"
        run "$work/old-$a.exe" > "$a.txt"
        tr -d '\r' < "$a.txt" | grep '^Window/rgn_ext_' > got
        diff -u want got
    )
done
~~~
