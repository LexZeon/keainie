# GDI+ 位图直方图（B238）

据微软 Bitmap::GetHistogram、HistogramFormat 和 [GDI+ 像素格式](https://learn.microsoft.com/en-us/windows/win32/gdiplus/-gdiplus-constant-image-pixel-format-constants)，
HistogramFormatPARGB 统计预乘过透明度的颜色。PixelFormat32bppPARGB 已经存着要统计的四个字节。
导出检查（用 `tools/wine-checks/stubs.py` 生成）中 GdipBitmapGetPixel 只能处理部分格式。原先直方图逐点调它，不查取色是否成功，而且取回的颜色已解除预乘。

以透明度 10、预乘红色 9 为例。旧代码先取 9 × 255 ÷ 10 的整数部分 229，再取 229 × 10 ÷ 255 的整数部分 8。
[四点题](../../tools/nt-answers/gdiphist.c)里另一个点透明度 128、预乘红色 3，同样变成了 2。64 和 32 位都答成功。
下面摘自默认输出，改前改后 27 行中只有这一行不同。

~~~text
旧 mode=1 size=256 status=0 ch0 0=1 10=1 128=1 255=1 ch1 0=1 2=1 8=1 127=1 ch2 0=1 1=1 6=1 63=1 ch3 0=2 2=1 17=1
新 mode=1 size=256 status=0 ch0 0=1 10=1 128=1 255=1 ch1 0=1 3=1 9=1 127=1 ch2 0=1 2=1 6=1 63=1 ch3 0=1 1=1 3=1 17=1
~~~

## 一次读完一行

[0759](../../base/wine-patches/0759-gdiplus-histogram.patch) 按 BitmapData::Stride 定位每行，按指针宽度计算偏移，先核对行宽和末行。
同为 32 位预乘或同为 32 位非预乘时直接计数。RGB 三通道也能直接从 24、32 位非预乘图里取。其他组合沿用取色和灰度公式。
和 GetPixel 共用按行取点的函数，失败就停。统计时和 ConvertFormat 共用图像锁，锁内只读内存、累加计数，没有回调。

据微软 ColorPalette::Count 和 [MS-WMF] BitmapBitCount，1、4、8 位图只统计有效列。先用 256 个 UINT 数出每个索引用了几次，
再按调色板中对应的颜色一次加上次数。两个索引同色也都算。没有整图副本。每次调用重新读表，取点和统计都检查所需表项是否存在。
短表缺项时底座按无效参数保护，不读表外，具体返回值待真机。未验证并发换调色板、改外部缓冲区和超过 UINT 计数范围的图。

## 离屏实测

2026-12-29，夜跑树 7ac0d42f1。原版用 wine/build 已建好的 gdiplus，make 报 up to date，改后 make -j3 重编，均换进 rt。
两种位数各跑一次主卷，修改后另复跑一次。下列每行是单个位数的输出。bins 是逐次核对各通道 256 项时累计的计数不符项数。
主卷用造图时的颜色算预期，14 种格式 × 11 种宽度 × 两个行距方向 × 8 种直方图。遍历卷逐一覆盖 32896 个合法的透明度和预乘通道组合。
另用 SetPixel 写 10537 个点，取调用方缓冲区中的实际字节作对照。灰度系数、非整除时取整和扩展位深降位只查原有行为，未拿到 Windows 答案。

~~~text
旧
matrix cases=2464 errors=0 bins=5454 guard=0 changed=0
sweep pixels=32896 failed=247 bins=5632
painted pixels=10537 failed=1
total cases=2721 errors=0 bins=11771 guard=0 changed=0
新
matrix cases=2464 errors=0 bins=0 guard=0 changed=0
sweep pixels=32896 failed=0 bins=0
painted pixels=10537 failed=0
total cases=2721 errors=0 bins=0 guard=0 changed=0
channels cases=128 bad=0
short set=0 pixel=2 hist=2
retry=0 set=0 pixel=0 hist=0 red48=2 red64=2
retry=1 set=0 pixel=0 hist=0 red48=3 red64=1
edges bad=0
~~~

边界卷只在改后跑。每种直方图验 16 种通道指针组合。索引图的四点依次为 0、1、2、1。先只给两项，再补上第 3 项，先同第 1 项，后同第 2 项。
扩展位深 64 位 PARGB 的预乘直方图仍有两次取整，如何降成 256 桶留给[真机题](questions-for-windows.md#self-b-051b238)。

## 耗时

同一份 1920×1080 内存图，预热一次，QueryPerformanceCounter 量七次取中位，单位毫秒。单进程串行，未控制整机负载。
首版按行读图但在逐点循环里选通道，预乘图统计预乘色为 6.524 / 9.870 毫秒。把常用组合移到行首选后得到下表。

| 来源 → 统计 | x86_64 旧 | x86_64 新 | i686 旧 | i686 新 |
| --- | ---: | ---: | ---: | ---: |
| 32 位 PARGB → PARGB | 17.098 | 2.723 | 32.861 | 4.763 |
| 32 位 ARGB → ARGB | 12.466 | 2.575 | 16.550 | 4.711 |
| 24 位 RGB → RGB | 11.971 | 1.809 | 15.490 | 3.386 |
| 8 位索引 → ARGB | 12.430 | 0.851 | 15.850 | 1.463 |
| 32 位 PARGB → ARGB | 15.071 | 14.049 | 24.533 | 15.597 |

首行通道计数加权和从 663882419 变成 669612139，与同一组字节直接统计的第二行一致。其余四行改前改后加权和不变。
gdipformat、gdiplock、gdipeffect、gdipturn、gdipwide、wicquant 两种位数的 --check 均过。
小题 wic 349 / 350、wic2 各 303、gdipalpha 各 23，仍有原差异。沙盒拒绝别的进程放句柄，只测了同进程。

## 沙盒外复验

在带 night-tools、Wine 源码和 rt 的干净夜跑树根执行。重打全套补丁，确认没有跨进程限制时结果一致。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1000
    work=$(mktemp -d "$CARGO_TARGET_DIR/hist.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    bash night-tools/dll.sh gdiplus
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$work/"
    for f in ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    run_case() {
        (cd "$work" && timeout --foreground 45 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$1.exe" "${@:2}")
    }
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdiphist.c -lgdiplus -lole32 -o "$work/$a-hist.exe"
        run_case "$a-hist" > "$work/$a.txt"
        for mode in --check --edges --bench; do run_case "$a-hist" "$mode"; done
        for t in gdipformat gdiplock gdipeffect gdipturn gdipwide wicquant; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c wic2.c
)
~~~
