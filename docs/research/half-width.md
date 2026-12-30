# GDI 把位图宽度缩到一半（B195）

依据 [ADR 0282](../adr/0282-stretch-blt.md) 和 [Windows 2022](../../tools/nt-answers/window/windows-2022.tsv)、
[Windows 2025](../../tools/nt-answers/window/windows-2025.tsv) 的 Window/stretch_pick、stretch_combine_1、stretch_combine_2、
stretch_shrink。4 点变 2 点时，COLORONCOLOR 取第 1、3 点（从 0 起），BLACKONWHITE 和 WHITEONBLACK 分别对相邻两点按位与、或。
StretchBlt 的 2 点变 1 点只取第 0 点，StretchDIBits 沿用原来的中点规则。

## 先合相邻两点，再合整行

[原算法](../../base/crates/nt/src/stretch.rs)在横向先列出每个目标点所需的来源区间。要合几行时，每画一个点就重新遍历这几行。
横向不翻、宽度正好减半时，第 i 点恰好用 2i、2i+1。按裁剪后的左右位置取出每行需要的那部分，两个一组。
COLORONCOLOR 只取每组后一个。与、或先把首行合到目标，后面的行合到刚写的那些点上。四个字节一起算，纵向仍用原来的 pick、group。

省去的列区间表按 64 位宿主、目标宽 960 算，与、或各 15360 字节，取单点 7680 字节。保留来源快照和缩放图，写回、裁剪和借画布的时机不变。
StretchBlt 横向 2→1、横向翻转、别的宽度、HALFTONE 和非法方式走原路。原卷里 HALFTONE 的 4→2、4→3 和方式 5 的差异仍在。

## 计时

从 bf3dcda28 和改后源码分别用同一份[计时例](../../base/crates/nt/examples/half_width.rs)编发布版。
同一台 Mac，未限制其他程序，本轮计时期间没有并行编译或跑别的测试。每架构按旧新、新旧交替跑六对。
每项先画一次，核对输出长度和整图校验值，接着量五批，每批八次。只量已有 1920×1080 来源快照、复用输出缓冲的缩放。
不含系统调用、读入来源、写回和上屏。表中是各 30 批每次微秒的中位数，最后一栏是同序配对里新版更快的批数。

| 架构 | 方式 | 目标 | 改前 µs | 改后 µs | 更快 |
|---|---|---|---:|---:|---:|
| x86_64 | 与 | 960×540 | 2178.68 | 152.37 | 30 |
| x86_64 | 或 | 960×540 | 2178.97 | 151.67 | 30 |
| x86_64 | 取单点 | 960×540 | 186.57 | 84.73 | 30 |
| x86_64 | 与 | 960×1080 | 2817.31 | 152.96 | 30 |
| x86_64 | 与 | 800×450 | 2179.40 | 2164.81 | 17 |
| aarch64 | 与 | 960×540 | 2643.83 | 134.36 | 30 |
| aarch64 | 或 | 960×540 | 2638.33 | 134.39 | 30 |
| aarch64 | 取单点 | 960×540 | 187.42 | 75.72 | 30 |
| aarch64 | 与 | 960×1080 | 3107.04 | 125.05 | 30 |
| aarch64 | 与 | 800×450 | 2149.93 | 2151.16 | 10 |

800×450 是另一个倍率，仍查表。两架构前后范围都重叠，未观察到稳定提速。x86_64 首对按位与原文（方式、校验值、纳秒）如下。

~~~text
and 88d13f05 2256369.9
and 88d13f05 151869.8
~~~

复测时在两版的 base 内各放同一份例子，设 CARGO_TARGET_DIR 到本树 target-cx，CARGO_INCREMENTAL、CARGO_PROFILE_DEV_DEBUG、CARGO_PROFILE_TEST_DEBUG 均为 0。
用 `cargo build --offline --release -j 3 -p base-nt --target x86_64-apple-darwin --example half_width`，另一架构换 aarch64-apple-darwin。
每版编完另存对应架构 release/examples/half_width，按上面的顺序串行运行。

## 核对像素

- NT 两架构各对照 9804 块。目标宽 1、2、5，纵向 2→1、4→2、5→3、5→5、3→5、10→2，横纵穷举非空裁剪。
  两种中点规则、上下翻转和三种方式的每个点都与旧的逐列算法一致。另保留真机 4→2、2→1 已知值。
- [宿主单测](../../base/crates/host/src/calls/paint/bitmap/gdilife.rs)按四点独立算。16×10 缩到 8×5，先只留中间 6×3，再缩窗、留洞，连同最高字节核对。
- [dibscale half](../../tools/base-bench/dibscale.c) 用 64、32 位程序分别在调试版底座调用 StretchDIBits，每种方式六批，每批 24 次后换下位图，
  用 GetDIBits 读回 480×270 整图，逐点对来源四点。每种位数 18 张都对，三种校验值依次为 e653f580、63111580、5c0c7e00。
  原有 dump 每种位数各 345600 字节，两边 cmp 相同。这部分只验改后，没量完整调用前后差别。

## 沙盒外复测

沙盒拒绝跨进程放句柄。带 rt、两种 MinGW、timeout 的仓库根执行下段，先给 target-cx 留足空间。
最后一题在临时目录把 xdraw 的一次 BitBlt 换成默认方式的 StretchBlt，20×10 缩到 10×5。
预期另一进程看见的首尾点取自四点按位与，右邻点保留原背景。两种位数只编过这道变题，未运行。未验真实上屏。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -le 1600
work=$(mktemp -d "$CARGO_TARGET_DIR/half.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
(cd base && cargo clean -p base-host --target x86_64-apple-darwin)
sed 's/ok = BitBlt(dc, 50, 40, 20, 10, mem, 0, 0, SRCCOPY);/ok = StretchBlt(dc, 50, 40, 10, 5, mem, 0, 0, 20, 10, SRCCOPY);/;s/69, 49/59, 44/;s/70, 49/60, 44/' tools/nt-answers/chromium/xdraw.c > "$work/remote.c"
grep -q 'ok = StretchBlt' "$work/remote.c"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O2 -static -Wall -Wextra -Werror tools/base-bench/dibscale.c -o "$work/$a.exe" -lgdi32
    "$a-w64-mingw32-gcc" -O2 -static "$work/remote.c" -o "$work/remote.exe" -lgdi32 -luser32
    (
        cd "$work"
        dll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
        timeout --foreground 55 ./keainie-base --ntdll-start "$dll" "$work/$a.exe" half > "$a.txt"
        test "$(wc -l < "$a.txt")" -eq 15
        awk '{print $1, $2, $4}' "$a.txt" > "$a.hash"
        timeout --foreground 55 ./keainie-base --ntdll-start "$dll" "$work/$a.exe" dump > "$a.dump"
        test "$(wc -c < "$a.dump")" -eq 345600
        timeout --foreground 55 ./keainie-base --ntdll-start "$dll" "$work/remote.exe" > "$a.remote"
        grep '^XG/blt.*1 .*his=002010,e22010,030201' "$a.remote"
    )
done
cmp "$work/x86_64.hash" "$work/i686.hash"
cmp "$work/x86_64.dump" "$work/i686.dump"
~~~
