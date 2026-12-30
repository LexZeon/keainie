# GDI+ 裁剪和旋转位图（B237）

微软公开的 [RotateFlipType](https://learn.microsoft.com/windows/win32/api/gdiplusimaging/ne-gdiplusimaging-rotatefliptype) 按顺时针旋转、再翻转定义各项。
例如 90° 后左右翻转，源点 (x,y) 先到 (高−1−y,x)，再到 (y,x)。270° 后左右翻转则到 (高−1−y,宽−1−x)。
导出表（用 `tools/wine-checks/stubs.py` 生成） 把 GdipImageRotateFlip 列为部分实现。实测两种位数都不接 1、4 位图，8 到 64 位图也把这两种变换做反了。
旧版 3×5 的 24 位图，正负行距在这两项都错了除中心外的 14 个点，返回成功。

依据 Bitmap::Clone、PixelFormat、[MS-WMF] BitmapBitCount，4 位图一字节先放左点，1 位图从高位数。
裁剪时旧版将横坐标和宽度分别向下取整到字节。例如从第 1 列（从 0 数）取 3 列 4 位图，实际只留下第 0、1 列。
转成 ARGB 时宽度没丢，起点仍偏了。1 位图整图复制时，宽度不到 8 就整行没复制。

## 改动和边界

[0743](../../base/wine-patches/0743-gdiplus-turn.patch) 只改 gdiplus 的 image.c。

- 对齐的同格式裁剪先搬完整字节，尾部和未对齐的选区按原索引搬到新行。需要转色时，从源行的实际列号查表。无需另建整图。没有改 LockBits 的局部非整字节读写或不同索引位深间的调色板转换。
- 八种变换都从目标点找源点。奇数个直角后宽高交换，左右翻转改变源行号。按 BitmapData::Stride 保留行距符号，低位图直接搬索引，其他格式搬整个像素。内部新图用宽整数计算四字节对齐的行距，现有转换器用 INT 算行偏移，因此总长度超过 INT_MAX 时拒绝分配。未实际申请超大内存。
- 据 Bitmap::LockBits、UnlockBits，调用方借着扫描线时，不能把它释放掉。沿用本库再次锁图的 WrongState 保护。锁内换图，锁外释放旧解码器、元数据和编码器。和原来一样，只留下当前帧和调色板，回到内存图格式及设备分辨率。未改变元数据和多帧保留规则。
- 本地依据几何和索引核对。真机是否改格式、保留重复索引、保留或调换原分辨率，借着扫描线时的确切状态，[另问真机](questions-for-windows.md#self-b-035b237)。没有测跨线程同时改图、实际应用窗口和多帧流的提交失败。

## 同进程实测

[gdipturn.c](../../tools/nt-answers/gdipturn.c) 从每个源点正向算落点。10 种宽高含单行、单列、跨字节和跨四字节边界，分别给正负行距和额外填充。
1、4、8、16、24、32（直通和预乘）、48、64 位像素比原始数据，索引图再查表比颜色。4 位图故意让索引 1 和 7 同色。裁剪从第 0 到 7 列开始，源图上下各留一行。每组结束还比调用方的整个缓冲区。
将 0159、0599、0742、0743 涉及 image.c 的部分用 patch -F 0 反打再正打，与实测文件逐字相同。用 make -j3 分别编 0743 前后并换进 rt。三份自验各自在 64、32 位输出相同。

| 每个位数 | 组数 | 原失败 | 现失败 |
| --- | ---: | ---: | ---: |
| 旋转翻转 | 1440 | 572 | 0 |
| 整图克隆 | 40 | 32 | 0 |
| 裁剪 | 320 | 286 | 0 |
| 裁成 ARGB | 320 | 212 | 0 |
| 裁剪再旋转翻转 | 2560 | 2560 | 0 |

~~~text
cases=4680 unsupported=2880 mismatch=782 points=175320 failures=3662
cases=4680 unsupported=0 mismatch=0 points=455832 failures=0
busy 26200a mode=2 lock=0 rotate=0 width=5 unlock=0 retry=0
busy 26200a mode=2 lock=0 rotate=8 width=13 unlock=0 retry=0
stream status=6 nested=0 bad=0 refs=1
stream status=0 nested=1 bad=0 refs=1
~~~

busy 三种格式各读、写、读写，九组解锁后都能再转。stream 给一张 3×2 的 1 位 BMP，释放解码器时从 IStream::Release 重新锁图，读到 2×3 和预期的头两点。
旧题两种位数 gdipenum 各 failed=0，gdiprecord 各 150 组 failures=0，gdipalpha 各 23。按 wic.py 计分，wic 各 349、350，wic2 各 303/362，仍退出 1，Wic2/matrix 与真机同为 tested=159 bad=14 skipped=4。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没有检验跨进程。

## 沙盒外重跑

在空间足够的干净夜跑树根执行，重打完整补丁序列。主卷不带参数另存逐组输出，真 Windows 的命令见问题单。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/turn.XXXXXXXX")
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
        for t in gdipturn gdipenum gdiprecord; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
        run_case "$a-gdipturn" --busy --check
        run_case "$a-gdipturn" --stream
    done
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c wic2.c
)
~~~
