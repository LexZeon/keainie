# 删图后又用同一块内存（B196）

依据微软文档 CreateDIBSection、GetBitmapBits、SetBitmapBits、D3DKMTCreateDCFromMemory 和
[Windows 2025 窗口卷](../../tools/nt-answers/window/windows-2025.tsv)的 dibsec_delete、dibdraw_bits_*、
dibdraw_race_4、dibpal_*、memdc_fill、draw_alpha_image，以及[借用内存卷](../../tools/nt-answers/dcmem/windows-2025.tsv)
的 format_21、bits_*。沿用 B178 的底座约束，旧画笔不能读写已经归还的页。Windows 的答卷说明像素怎样放、谁能读写，
下面安排的删图顺序用来检查底座自己，没拿它推断 Windows 遇到并发删除时的返回码。

## 哪些检查能合在一起

[画图时](../../base/crates/host/src/calls/paint/bitmap.rs)，原来真彩色、按颜色表画、直接按号码画各有一处写回前的检查。
现在先读原始像素，放开读锁再画，最后一起重新查代数。只有需要按颜色画时才把号码换成颜色，画完只给变色的点找新号码。
算行地址、整行直写、读写颜色表号码、画线和文字都收 LiveDib，里面的图和读锁由同一次代数检查给出。
仍允许程序自己改像素，也不把同时来的两笔画串行化。

[取图时](../../base/crates/host/src/calls/paint/bitmap/stretch.rs)，GetDIBits 先查尺寸再查目标，GetBitmapBits 和 SetBitmapBits
还要单查一次是不是借来的内存。短句柄只给出所在的格子。若在两次查表中间换图，后一次拿到的代数虽是新的，前一次的宽高却仍是旧的。
现在三个入口都从一次查表拿齐这些值。这个间隙是读代码发现的，没在旧版实测出越界。

## 固定先后次序

[宿主测试](../../base/crates/host/src/calls/paint/bitmap/gdilife.rs)不靠延时碰运气。先改测试再改实现，前三种情况在原版
x86_64 上为 `3 passed; 0 failed`，最后一种在合并查表前为 `1 passed; 0 failed`。

- 原来的 delete_while_drawing 只测 32 位。加上 4 位按颜色、8 位按号码。读完后先试能不能拿写锁，再让另一条线程删图，
  在原地址放回一页并写 16 个 55。画笔必须确实动过快照，写回应失败，新页仍是 16 个 55。
- palette_edit_keeps_numbers_and_neighbors 只画 4 位图中间两个点。1、2 号颜色相同，画到一半程序把左右邻点改成 4、5。
  按颜色改第二个点后四字节是 42 35 AB CD，再按号码把 2 换成 1 得 41 35 AB CD。
- direct_writes_after_handle_wrap 在排字时还掉借来的图，让同一格再用 254 次，下一张又借同一行。
  断言完整句柄和地址都相同，底座的代数不同。旧字形、填色、SRCCOPY 都不能改变四个点，旧读失败且清零缓冲。
  再让新图画同样三笔，逐笔查像素，最后四点是 80FF8822、00123456、80FF8822、80FF8822。
- bitmap_bits_after_slot_reuse 用 2×2 的 8 位图，内存行距 4，GetBitmapBits 行距 2。只写三个字节，核对方向、末行和填充。
  再让同一短句柄指向程序借的图，查大小、读、写都答零，两个缓冲都不变。这里在两次调用之间换图。

## 离屏复测

在 54a4d490f 上编前后两份 x86_64 调试版，用同一个 rt。沿用 [B193 的十组图像题和十二张图](gdispeed.md#比图)，
另用 MinGW -O1 -static 编 dcmem.c、gdirace.c，链接 -lgdi32 -luser32。gdirace 传 250，每条线程跑 250 圈，依次用 1、4、8 条线程。
每项都单独用一个新家。两种位数指 Windows 程序位数。各自前后用 cmp，判 Windows 卷时去掉回车，每行最多算一次。

| Windows 程序 | 十组图像题 | 对上 Windows 2025 的 64 位卷 | 原始像素字节 | dcmem | gdirace |
|---|---:|---:|---:|---:|---:|
| x86_64 | 545 行 87461 字节 | 509/545 | 12582912 | 65/71 | 24/24 |
| i686 | 545 行 87446 字节 | 489/545 | 12582912 | 65/71 | 24/24 |

两边 dibdraw_bits_ 都对上 14/14，dibdraw_race_ 都是 3/3，dibsec_delete 都对。
dibpal_ 各对 60/61、57/61，两边都有 dibpal_from_wide_8 的旧差异，32 位还多三行 dibpal_make_ 的结构大小差异。
dcmem、gdirace 各比各的位数。dcmem 的 bits_ 都对上 7/7，after、delete_dc、delete_bitmap、select_other、
mixed_up、ordinary_deleted 仍有差异。

四项输出各自前后逐字节相同。两个版本、两种位数的十二张图合在一起，每份的 SHA-256 都是
`251d4f06578791b65a87502ba16236a5be12948b9fc10adde37c2fd760966d0a`。

改后又跑了 [gdilife.c](../../tools/base-bench/gdilife.c)，两种位数各一次，
两个线程建删、四个线程绘制，8 位图和 32 位图各八秒。两份标准输出都是

```text
位数 8 等 0 建删 1 画 1
位数 32 等 0 建删 1 画 1
还活着
```

这里只能说明这两次运行中两组线程都做过事且按时退出。它不校验每一笔的像素，也不能排除其他先后次序出错。
没有改 gdi32，没重测补丁 0490 的开销。

## 沙盒外复测

底座报「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
只验了进程内的画图和删除，没有验别的进程往窗口上画。带 rt 的仓库根用下列命令重跑固定时序、并发建删，
最后跑跨进程题。xdraw 在两个位数的下限各 24 行。全程无头，不测真实桌面上屏。

~~~bash
(
    set -eu
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/dib-life.XXXXXX")
    trap 'rm -rf "$work"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    (
        cd base
        for arch in x86_64 aarch64; do
            cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- --test-threads=1 gdilife::
        done
        cargo build --offline -j 3 -p base-host --target x86_64-apple-darwin
    )
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
    test -n "$so"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
    for arch in x86_64 i686; do
        "$arch-w64-mingw32-gcc" -O2 -static tools/base-bench/gdilife.c -lgdi32 -luser32 -o "$work/$arch.exe"
        (
            KEAINIE_HOME=$(mktemp -d "$work/drive.XXXXXX")
            export KEAINIE_HOME TMPDIR="$KEAINIE_HOME"
            trap 'rm -rf "$KEAINIE_HOME"' EXIT
            cd "$KEAINIE_HOME"
            timeout --foreground 55 "$work/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe"
        )
    done
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/xdraw" chromium/xdraw.c
)
~~~
