# GDI+ 局部锁图（B238）

微软 Bitmap::LockBits 指定要访问的矩形和像素格式，BitmapData 给出第一行 Scan0、行距 Stride、宽和高。
ImageLockMode 区分读、写和调用方提供缓冲区，Bitmap::UnlockBits 把修改交回图像。
据 [MS-WMF] BitmapBitCount，1 位图一个字节从高位起放八个点，4 位图先放高半字节再放低半字节。
例如在 4 位图的第 1 列起取两个点（列号从 0 起），原字节为 12 34 时应读到 23。写入 AB 以后，原行应为 1A B4。

[上轮](gdipturn.md)只处理了复制和旋转。局部锁图还分三条路，都会答成功。

- 直接借扫描线时，旧版先用位数除以八，再乘列号。1、4 位的结果总是零，连从第 8 列开始取整字节也会拿到第 0 列。
- 调用方给缓冲区时，旧版把起点和行内长度分别向下取整到字节。取七个 1 位点时一个也没搬。写回时还会盖住左边的点。
- 转成 RGB 或 ARGB 时，旧版丢掉起点在字节里的偏移。Graphics::DrawImage 按像素在内存图上画局部来源，也走这条路。

## 0744 怎么处理

[补丁](../../base/wine-patches/0744-gdiplus-lock.patch)改 gdiplus 的 image.c。先按选区左上角和图宽高检查剩余空间，避免用右下角加法判断。
同格式且不带调用方缓冲区时，起点在字节边界、末尾不和右边的像素共用字节，就直接借原行。其余选区用调用方给的内存或复用建图的分配函数，只给选区分配扫描线。
锁图、解锁、裁剪共用一个矩形转换函数。按字节排列的图移到首点，低位图保留源列和目标列。同行能整字节搬的部分直接拷贝，其余逐点清掉原位再填新值。转色时用实际列号读、写调色板索引。按有符号行距换行。

选区像素按文档验。没改不同索引位深间的调色板选择，没推断未用位的值、空矩形的处理、具体返回码、是否总借原行或转色支持表。[另问真机](questions-for-windows.md#self-b-036b238)。未测超大分配、并发改图、真实应用的窗口和跨进程。

## 同进程实测

[gdiplock.c](../../tools/nt-answers/gdiplock.c) 用 43×6 的图。每种组合取 11 个起点、11 种宽度、两种原图行距方向、三种读写模式，再分库给内存和调用方给正、负行距。覆盖单行、四行、最右列和非整字节尾部。4 位同格式题给两个索引相同的颜色，转色写回只用表里唯一的颜色。
写入时填满末字节，解锁后直接查原图，核选区内、选区外、前后保护行、行尾填充和调用方缓冲区。选区外只统计图内有效点。每一项按出错的组数计，一组可有多种差错。

改前、改后分别用 make -j3 重编换进 rt，64 位和 32 位结果相同。每个位数的结果如下。

| 原图 → 锁图格式 | 组数 | 原失败 | 原来改到选区外 | 现失败 |
| --- | ---: | ---: | ---: | ---: |
| 1 → 1 | 2178 | 2011 | 950 | 0 |
| 1 → 24、32 合计 | 4356 | 3534 | 2256 | 0 |
| 4 → 4 | 2178 | 1846 | 838 | 0 |
| 4 → 24、32 合计 | 4356 | 1980 | 1260 | 0 |
| 8 → 8、24、32 合计 | 6534 | 0 | 0 | 0 |

~~~text
cases=19602 errors=0 read=6150 write=6126 outside=5304 guard=0 failed=9371
cases=19602 errors=0 read=0 write=0 outside=0 guard=0 failed=0
cases=726 errors=0 read=303 write=0 outside=0 guard=0 failed=303
cases=726 errors=0 read=0 write=0 outside=0 guard=0 failed=0
~~~

后两行是 --draw，在另一张 ARGB 图上绘制选区，连边框一起比。原先 1 位图有 193 组错、4 位图有 110 组错，8 位图全对。
--reuse 让库分配原图，连续写十个相邻或重叠的区域，每步用 GetPixel 查整图。以下是十次读回的累计错点，同一点可能重复计数。

~~~text
reuse bpp=1 steps=10 status=0 wrong=565
reuse bpp=4 steps=10 status=0 wrong=1113
reuse bpp=8 steps=10 status=0 wrong=0
reuse bpp=1 steps=10 status=0 wrong=0
reuse bpp=4 steps=10 status=0 wrong=0
reuse bpp=8 steps=10 status=0 wrong=0
~~~

两种位数 gdipturn 各 4680 组、gdiprecord 各 150 组、gdipenum 均为零失败。gdipturn 的 --busy --check 和 --stream 也跑了。按 small.sh 计分，gdipalpha 各 23，wic 分别 349、350，wic2 各 303，达到原底，仍有真机差异。
只取涉及 image.c 的 0159、0599、0742、0743、0744 用 patch -F 0 反打、正打，0744 前后均与实测源码逐字相同。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。

## 沙盒外重跑

在空间足够的干净夜跑树根执行，重打完整补丁序列。真 Windows 另按问题单跑。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/lock.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home"
    mkdir "$KEAINIE_HOME"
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
        for t in gdiplock gdipturn gdipenum gdiprecord; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
        run_case "$a-gdiplock" --draw --check
        run_case "$a-gdiplock" --reuse --check
        run_case "$a-gdipturn" --busy --check
        run_case "$a-gdipturn" --stream
    done
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c wic2.c
)
~~~
