# GDI 透明色贴图（B199）

依据微软文档「TransparentBlt」「BitBlt」和 [Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)。
Window/be_transparent、be_transparent_down 里，缩放取中点，比较透明色只看 RGB。命中的保留目标整点，画上的最高字节清零。
Window/ro_mono 的黑白来源先抠色再换成文字色、背景色。Window/al_to_mono 的彩色转单色与背景色比较时要包括最高字节。
沿用 [0281 的内存位图](../adr/0281-memory-dc-bitblt.md)、[0282 的缩放取样](../adr/0282-stretch-blt.md)和 [0289 的裁剪](../adr/0289-regions-and-clipping.md)。

## 哪里费时

[B193](gdispeed.md) 量过半透明混合，按一种颜色抠掉背景的 TransparentBlt 走另一段。
1d6166d6a 先读来源，另建一张每点一字节的表记哪几个点不画，换色后又把表抄到来源的最高字节，最后才缩放、贴图。
一张 1024×256 的来源光这张表就要 256 KiB，哪怕最终只取其中 313×79 点。

先试过把判断推到写目标那一步。64 位程序各试一次，五批中位纳秒如下。逐点核对都过，但三种写法都拖慢了原尺寸和放大。

| 试法 | 原尺寸 | 放大 | 缩小 |
|---|---:|---:|---:|
| 原版 | 243016.7 | 249120.0 | 152493.3 |
| 取样后逐点判断是否换色 | 302313.3 | 368636.7 | 92700.0 |
| 块外决定是否换色 | 283993.3 | 328366.7 | 85530.0 |
| 按位选来源或目标 | 319443.3 | 380903.3 | 84486.7 |

最后把判断留在来源快照上。最高字节为零的颜色不会和 0xff000000 撞，透明点可以直接记成这个数。
同一趟里先比原色，再按需换色，缩放和写回沿用原路。换色和 BitBlt 等共用，只在两端恰好一端是单色时取 DC 颜色。
少掉的表按元素个数计算，没量进程峰值。来源快照仍保留，缩小时也读整块来源。

## 离屏计时

[基准](../../tools/base-bench/transparent.c) 用同一套 rt 和同一份程序跑 x86_64 release 底座。来源从上往下，目标从下往上，
两张 32 位 DIB 的最高字节都有变化。彩色来源约一半是透明色。另测单色位图，黑白竖条交替，用绿色抠黑，白色画成绿色。
每次启动先预热，再量五批。每批 16×16 图标 4000 次、128×128 图块和单色各 400 次、大图三项各 30 次，计入末尾一次 GdiFlush。
每批计时外重设目标，按中点公式和原色逐点验整张目标，含未画区域。两版交替先后，共四对，表中是每次调用的纳秒数，末列为新版较快的批次。

| 位数 | 项目 | 旧中位 | 新中位 | 用时变化 | 旧范围 | 新范围 | 更快 |
|---|---|---:|---:|---:|---:|---:|---:|
| x86_64 | icon | 892.5 | 814.5 | -8.8% | 877.3～951.4 | 763.1～849.0 | 20/20 |
| x86_64 | tile | 15670.2 | 12574.6 | -19.8% | 15295.5～16124.5 | 12222.2～13176.5 | 20/20 |
| x86_64 | copy | 238020.0 | 187856.6 | -21.1% | 230380.0～279350.0 | 182840.0～207433.3 | 20/20 |
| x86_64 | up | 235086.6 | 222861.6 | -5.2% | 226953.3～247476.7 | 216783.3～240756.7 | 18/20 |
| x86_64 | down | 147553.3 | 100218.4 | -32.1% | 143093.3～163210.0 | 96590.0～109393.3 | 20/20 |
| x86_64 | mono | 18272.5 | 14986.4 | -18.0% | 17807.0～18811.0 | 14582.2～15531.5 | 20/20 |
| i686 | icon | 982.1 | 898.3 | -8.5% | 964.9～1005.6 | 826.9～926.1 | 20/20 |
| i686 | tile | 15786.6 | 12719.4 | -19.4% | 15419.2～16344.5 | 12357.8～13083.8 | 20/20 |
| i686 | copy | 239111.6 | 187545.0 | -21.6% | 229353.3～269650.0 | 183466.7～203763.3 | 20/20 |
| i686 | up | 239636.6 | 225050.0 | -6.1% | 228650.0～267240.0 | 216706.7～258513.3 | 18/20 |
| i686 | down | 149680.0 | 99848.3 | -33.3% | 143900.0～156876.7 | 98006.7～104403.3 | 20/20 |
| i686 | mono | 18425.2 | 15104.5 | -18.0% | 17990.0～18850.2 | 14624.2～15693.8 | 20/20 |

copy 是 1024×256 原尺寸，up 是 513×125 到 1024×256，down 是 1024×256 到 313×79。
放大收益最小，新旧范围有重叠。各位数各版本四次启动都成功，同项的整图校验值各批相同。

## 对照

[离屏单测](../../base/crates/host/src/calls/paint/bitmap/gdilife.rs) 固定了三种情形。彩色图的缩小、原尺寸、放大都挖掉一列，
原来的透明点带不同的最高字节。单色转彩色照 ro_mono，目标背景色恰好是传进来的透明色。
反向再核对两个 RGB 相同、最高字节不同的点。这一题只检查改动前后的结果一致。
[补题](../../tools/nt-answers/transmono.c)用两种相反的底和三种透明色，改前改后两种位数各六行完全相同。
首行是 `TransMono/20_563412 ok=1 error=57005 bits=a0`，后五行的 bits 依次是 00、80、90、c0、80。
原卷的 al_to_mono 用的是 BitBlt，TransparentBlt 转单色仍待[真机核对](questions-for-windows.md#self-b-007b199)。

[B193](gdispeed.md) 的十组窗口题另加 probe_rops，拿相同 exe 比原版和新版，每种位数各 565 行，cmp 相同。
去掉回车，按整行与同一份 64 位 Windows 2025 答卷比。只取 be_transparent、ro_mono、al_to_mono、al_mono_、clip_ 开头的行，两边都对上 62/62。
全卷节选 64 位 92297 字节，对 529 行；32 位 92282 字节，对 509 行。32 位编入未调用的 w_more.h:629 有原有 LONG 截断警告。
两版都报告 NtGdiPatBlt 还没做需要来源的光栅操作。以下是 64 位第一轮第一批的原始输出节选，单位为纳秒，末列是目标全图校验值。

~~~text
旧版
copy 230380.0 38693350
up 226980.0 18e304f0
down 144636.7 e63fedef
新版
copy 186433.3 38693350
up 223310.0 18e304f0
down 98970.0 e63fedef
~~~

## 沙盒外复测

底座报告「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只量了同进程离屏，未量真实上屏和跨进程。
在带 rt 的仓库根执行以下一段。末尾的 xdraw 单独检查跨进程 BitBlt，不覆盖 TransparentBlt 或上屏。旧版可以用 1d6166d6a 的源码和同一份 transparent.c 编；
复测表中数据时把两套底座各放一个目录，两种位数各跑四对，偶数轮先跑新版。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/transparent.XXXXXX")
trap 'rm -rf "$work"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline -j 3 --release --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
run_transparent() (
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
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static tools/base-bench/transparent.c -o "$work/$a.exe" -lgdi32 -lmsimg32
    "$a-w64-mingw32-gcc" -O2 -Itools/nt-answers "$work/images.c" -o "$work/$a-img.exe" -luser32 -lgdi32 -ladvapi32 -lcomctl32
    run_transparent "$work/$a.exe"
    "$a-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static tools/nt-answers/transmono.c -o "$work/$a-mono.exe" -lgdi32 -lmsimg32
    run_transparent "$work/$a-mono.exe"
    run_transparent "$work/$a-img.exe" > "$work/$a.txt"
    wc -lc "$work/$a.txt"
    awk '
        { sub(/\r$/, "") }
        NR == FNR { ref[$0] = 1; next }
        /^Window\/(be_transparent|ro_mono|al_to_mono|al_mono_|clip_)/ {
            total++
            if ($0 in ref) matched++
            else print $0
        }
        END { print matched "/" total; exit (matched != 62 || total != 62) }
    ' tools/nt-answers/window/windows-2025.tsv "$work/$a.txt"
    old="$CARGO_TARGET_DIR/self-b-007/$a.before"
    if test -f "$old"; then cmp "$old" "$work/$a.txt"; fi
done
x86_64-w64-mingw32-gcc -O2 -static tools/nt-answers/chromium/xdraw.c -o "$work/xdraw.exe" -lgdi32 -luser32
run_transparent "$work/xdraw.exe"
~~~
