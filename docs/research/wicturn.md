# WIC 翻转和旋转（B154）

微软 [IWICBitmapFlipRotator](https://learn.microsoft.com/windows/win32/api/wincodec/nn-wincodec-iwicbitmapfliprotator)
和 [WICBitmapTransformOptions](https://learn.microsoft.com/windows/win32/api/wincodec/ne-wincodec-wicbitmaptransformoptions)
定义左右翻、上下翻和顺时针旋转。[CopyPixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels)
按矩形、行距和缓冲长度交像素，行间填充留给调用者。[原生像素格式](https://learn.microsoft.com/windows/win32/wic/-wic-codec-native-pixel-formats)
里的 1、2、4 位图一字节放好几个点。这里搬原始索引或灰度，不需要换表、调色或插值。
[GDI+ 的 0743](gdipturn.md) 是另一套入口，没改 WIC 的实现。

## 少给一个字节会怎样

9×5 的灰度图，取旋转翻转后从 (1,1) 开始的 3×2 矩形。每行三字节，行距八，实际需要十一字节。
旧库会把六次单点请求分别交给来源，每次都说有一字节可写。外面只许写十字节，它也写到第十一字节。
[小题](../../tools/nt-answers/wicturn.c)实际预留了 512 字节，按声明长度测试。改前、改后分别为

~~~text
invalid=0 bits=8 op=09 hr=00000000 touched=1
invalid=0 bits=8 op=09 hr=80070057 touched=0
~~~

[0754](../../base/wine-patches/0754-wic-turn.patch) 改 windowscodecs 的 fliprotate.c 和 wincodecs_common.h。

- 先验目标矩形与边界。行宽乘位深用 64 位，向上取整到字节。行距乘前面行数再加末行有效字节，整块放得下才开始。沿用共用读图函数的参数错误。
- 不改变方向时直接向来源要矩形，只上下翻时按行倒取。其他情况先把目标选区映回来源，按来源行序读，每批最多 1 MiB，超宽行再横切。来源报错就停，已经写完的批次不回滚。
- 裁剪起点在字节中间时，共用函数拼相邻两字节，末尾没跨界就不读下一字节。转向时逐点放入新行，从高位开始。一个目标字节可能分两批填，每个字节只在写第一个点时清空。只比较有效位，没给空位规定真机答案。
- 初始化从锁外问来源格式、取引用，登记前再查状态。若回调已装好另一来源，锁外释放多取的引用。旧库在取格式时被重入，内外两次都答成功，最后只有外面的来源。现在只留先完成的一份。

## 同题前后

夜跑树 d6bfa1e16，树内 wine/src、wine/build。对两个文件反打再按序打 0190、0575 中的共用头文件部分及 0754，
patch -F 0，前后各用 cmp 对原稿。改前和重放后各 make -j3 重编两种位数的 windowscodecs.dll，去调试信息，换入 rt。
两种位数的默认输出逐字相同，--check 也逐字相同。表中每份按一个位数计，改前 --check 退出 1，改后退出 0。

题用 15 种格式，从 1 到 144 位，12 种宽度从 1 到 65，16 个方向选项。由每个源点正向算落点，核对整图、右下角和内框。
选区外前后各留八字节，行间五字节。组合项单列，按旧库的先翻再转作回归对照，没改原来的方向解析。

| 入口 | 次数 | 失败，改前 → 改后 | 改后逐点检查 |
| --- | ---: | ---: | ---: |
| 低位深 | 1428 | 1208 → 0 | 136458 |
| 低位深先经 Clipper | 1428 | 1344 → 0 | 140490 |
| 8 位及以上 | 2142 | 0 → 0 | 204687 |
| 同时旋转和翻转，含裁剪 | 6426 | 3368 → 0 | 619245 |
| 先转 90° 再转 270° | 252 | 144 → 0 | 40077 |

以上 11676 次，失败 6064 → 0。另有 960 次无效请求，含短缓冲、行距小、负起点和右边越界。
errors 是误报成功的次数，guard 是实际改了输出区的次数，两者可重叠。大行距另测，旧版在重入检查就停了，没有它的对比值。

~~~text
invalid cases=960 errors=252 points=0 wrong=0 guard=360
invalid cases=960 errors=0 points=0 wrong=0 guard=0
outer=88982f04 inner=00000000 size=11x7 refs=1
stride=80070057 calls=0
~~~

4099×525 的 4 位图每行 2050 字节，一批 511 行，转 270° 时第 511 和 512 个点分属两批但挤在同一字节。
262151×3 的 32 位图每行比 1 MiB 多 28 字节。各转 90°、270°、左右翻，六组失败 3 → 0。
另在大图第二次取图时答 STG_E_READFAULT，确认只问两次。用同一对象重取整图，连同上表和六组边界图，改后每个位数共核对 13107091 个点，错点和改到填充处都是 0。

~~~text
boundary cases=6 errors=0 points=8815284 wrong=0 guard=0
op=01 fail=8003001e calls=2 retry=7 peak=1045160 points=1575425 wrong=0 guard=0
op=08 fail=8003001e calls=2 retry=7 peak=1045160 points=1575425 wrong=0 guard=0
~~~

## 取图耗时和范围

--bench 用 1537×1025 的 BGRA 内存位图，在来源外包一层计数。QueryPerformanceCounter 只量 CopyPixels，先热一次，再取五次的中位数。
两种方向每次都从 1575425 次来源调用降到 7 次。交给来源的最大缓冲从 4 到 1045160 字节。没量常驻内存、解码磁盘照片或实际窗口。

| 方向 | 64 位，毫秒 | 32 位，毫秒 |
| --- | --- | --- |
| 顺时针 90° | 22.811 → 2.821 | 38.090 → 3.639 |
| 左右翻 | 21.755 → 2.272 | 36.079 → 3.399 |

同一新家串行跑两种位数。gdipturn 4680、wicplanes 1356、wicsource 51 组各过，wicfuzz 六种格式各 1000 份跑完。
按 wic.py --score，wic 349、350，wic2 各 303，第二卷仍退出 1，矩阵行仍为 tested=159 bad=14 skipped=4。gdipalpha 各 23 行。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，仅测同进程。
未验分配失败、并发改图、非内存来源的随机访问代价。组合次序、短缓冲错误码等见[真机题](questions-for-windows.md#self-b-046b154)。

## 沙盒外复测

备好 wine、rt 和工具，在有空间的干净夜跑树根重打全套补丁。若比旧库，先在旧树用相同的题跑，--check 预期非零。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1000
    work=$(mktemp -d "$CARGO_TARGET_DIR/turn.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home"
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh windowscodecs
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/wicturn.c -lwindowscodecs -lole32 -luuid -o "$work/$a-turn.exe"
        run_case "$a-turn" >"$work/$a.txt"
        run_case "$a-turn" --bench
        run_case "$a-turn" --check
        for t in gdipturn wicplanes wicsource wicfuzz; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lole32 -loleaut32 -lwindowscodecs -lgdiplus -lshlwapi -ladvapi32 -lgdi32 -luuid -luser32 -o "$work/$a-$t.exe"
            opt=--check
            if [ "$t" = wicfuzz ]; then opt=1000; fi
            run_case "$a-$t" "$opt"
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" wic.c wic2.c gdipalpha.c
)
~~~

## 分块的低位深 TIFF（2026-12-29 验收）

旋转按块取来源，常从非整字节的列取起。每点 1、4 位的分块 TIFF 跨块时，原来把落点向上取整到下一字节，点错位，还多写一个字节。
现在下一块接着半个字节往后写。[wicrough.c](../../tools/nt-answers/wicrough.c) 的 tile 对 48×32、块 16×16 的图取遍每个起点和宽度，两种位数各 8232 次。

| 每点位数 | 改前错位 | 改前越界 | 改后 |
|---|---:|---:|---:|
| 1 | 4578 | 2352 | 0 |
| 4 | 2688 | 1344 | 0 |
| 8 | 0 | 0 | 0 |
