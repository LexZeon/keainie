# WIC 和 GDI+ 从大图生成调色板（B154）

微软 [IWICPalette::InitializeFromBitmap](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicpalette-initializefrombitmap)
从位图生成指定颜色数以内的调色板，可留透明项。
[IWICBitmapSource::CopyPixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels)
允许按矩形读图。[BitmapData](https://learn.microsoft.com/windows/win32/api/gdiplusimaging/nl-gdiplusimaging-bitmapdata)
的行距带方向，[CreateBitmapFromMemory](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicimagingfactory-createbitmapfrommemory)
的行距和总长度都按字节计，用无符号数。

## 白图变黑的原因

[小题](../../tools/nt-answers/wicquant.c)把同一块 8×8 的纯白图铺满不同尺寸。旧库在 4096×4096 时取到 fffcfefc，
4096×4136 时变成 fffc00fc，4096×4320 时只剩 ff090b09。直接取调色板和转成 8 位索引图再取都能复现。

原有分色算法把红、绿、蓝各分成 32、64、32 格。白色所在格的中心分别是 252、254、252。
统计代表色时，虽然总和是 64 位，格心乘频数仍是 32 位。4096×4136 个点的绿色乘积先越过 2³²，另两个通道还没越过。
[0758](../../base/wine-patches/0758-wic-quantize.patch) 在 windowscodecs 的 palette.c 把每格频数、乘法和总点数都改成 64 位。
取图前检查整图点数乘 255 能否表示，给最高格心加半个总数的舍入留够空间。分格、切分次序、舍入和透明项位置沿用原算法。
fffcfefc 是本地小图的结果，微软文档没有规定精确选色，待[真机题](questions-for-windows.md#self-b-050b154)。

- 原来先经工厂复制整图，再锁图取色。现在用 WICConvertBitmapSource 取得 BGR 来源，逐块累计。整行过宽时横切，除末段外每段都是八点的倍数。
  只在全部读完后替换调色板。来源读取、释放时不持有调色板锁。
- 4096×4320 的 BGR 副本原需 53084160 字节。现在取色缓冲最多 256 KiB，频数表由 256 KiB 增至 512 KiB。
  这是按分配长度计算，未量进程实占。小图可能比原来多占内存，转换器、解码器自己的缓冲不在此数内。
- GDI+ 的 GdipInitializePalette 选 PaletteTypeOptimal 时把行距乘了宽度，竖图给得太少，横图分配过多。
  image.c 现在按行距绝对值乘高度，先用宽整数检查。倒序图从最低地址向高地址读，倒过来计数仍得到同一张表。
  GDI+ 从锁图数据创建 WIC 位图的那一份复制仍在。

## 两种位数实测

从 b0d45a6ec 开始。wine/src 的 converter.c 有上轮临时的 RGB 重排改动，未在本轮补丁中。
首轮带着它跑，旧库限量重试四组都过。下表和计时统一用上轮改前的 target-cx/b049/before.c，临时 Makefile 指向其副本，
改前后均重新编译 converter.c、palette.c、image.c，make -j3 换入 rt。0758 的两个文件正反打 patch -F 0 后逐一 cmp 相同。
收尾用原目录 converter.c 重编换回 rt，保留 0758，再跑 --check 和 --files 均过。
默认输出和 --files 各在同版本的两种位数之间 cmp 相同。--check 和 --files 的退出码均为 1 → 0。

| 每个位数 | 改前 | 0758 |
| --- | ---: | ---: |
| WIC 11 组平铺后表项或取图不符 | 7 | 0 |
| GDI+ 280 组取色失败 | 160 | 0 |
| 第二批失败后限制每次 1 MiB 重试，四组失败数 | 2 | 0 |
| 三种图案各写 GIF、PNG、BMP，九份回读错点 | 360/576 | 0/576 |

GDI+ 的 7 种尺寸各用 24 位 BGR、32 位 ARGB，行尾留 12 字节，两种行距方向，分别要 2、3、16、63、256 色，分留和不留透明项。
比较每组全部表项。原来正行距 8×24 的 24 位图返回 1，负行距 8×8 返回 3，新库均返回 0。
故障题在每次 CopyPixels 回调中读旧表，第二次返回 STG_E_READFAULT，检查停止、保留原表和重试后的全部表项。
旧库两次重试失败都在 BGRA 来源。新版一组输出为
`fault b=4 wide=1 hr=8003001e preserved=1 calls=2 retry=00000000 peak=349504 changed=0`。

--files 从 5120×4096 图生成索引和调色板，取右下角 8×8 经 WriteSource 写入内存流，提交后解码成 BGRA。
与直接对原来 8×8 小图取色、展开的结果逐点比。旧库全部答成功，三种容器每种各错纯白 64 点、黑白相间 56 点，64 色对照没有差异。
没有写整幅大图。未验真实相机文件、来源同时改图、物理内存耗尽及超过 2³² 个点的整图。

--bench 现场生成 4096×4320 BGR，QueryPerformanceCounter 包括取像素、生成和读回调色板，预热一次，五次取中位数，单位毫秒。
单次向来源要的最大字节数 1044480 → 258048，调用次数 51 → 206。解码来源的耗时另验。

| 图案 | x86_64 改前 → 改后 | i686 改前 → 改后 |
| --- | ---: | ---: |
| 纯白 | 47.679 → 35.493 | 49.423 → 38.128 |
| 64 色 | 52.743 → 40.632 | 63.435 → 59.956 |

回归 gdipformat、gdiplock、wiccrop、wicsource、wicturn 的 --check 两种位数均通过。小题脚本报「小题 6 份，一样 1351 行，没有退步」。
wic 349、350，gdipalpha 各 23，wic2 各 303，仍有 `tested=159 bad=14 skipped=4`。未改 CMYK 换算。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。

## 沙盒外复验

在有夜跑工具、Wine 源码和 rt 的干净树根执行，重打整套补丁。完整回放和跨进程留给沙盒外。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1000
    work=$(mktemp -d "$CARGO_TARGET_DIR/quant.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home"
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh gdiplus windowscodecs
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/wicquant.c -lwindowscodecs -lgdiplus -lole32 -luuid -o "$work/$a-quant.exe"
        run_case "$a-quant" > "$work/$a.txt"
        for mode in --check --files --bench; do run_case "$a-quant" "$mode"; done
        for t in gdipformat gdiplock wiccrop wicsource wicturn; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c wic2.c
)
~~~
