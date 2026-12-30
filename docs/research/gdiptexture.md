# GDI+ 把纹理画刷和笔录进 EMF+（B236）

桩表（用 `tools/wine-checks/stubs.py` 生成）里 GdipFillPath、GdipCreateTextureIA 和 GdipPlayMetafileRecord 都还有缺口。沿画刷的用途查到，内存位图上能画的纹理，录制时走到 METAFILE_PrepareBrushData 就报 NotImplemented。调用方继续封尾能拿到一份有效文件，里面缺了填充和描边。[0742](gdiprecord.md) 处理流、说明和最终画框，没有改写入的画刷种类。

## 依据和改动

- 据微软 [TextureBrush](https://learn.microsoft.com/windows/win32/api/gdiplusbrush/nl-gdiplusbrush-texturebrush)、Pen 和 Bitmap::LockBits，画刷从位图选区按图像属性取色，笔也能带画刷。[0765](../../base/wine-patches/0765-gdiplus-texture.patch) 把直接绘制的转色抽出来，两处共用。直接绘制成功后才留下像素缓存。录制把非预乘 ARGB 直接写进对象，每次留下绘制当时的图案。先解锁再调色，没有新锁和外部回调。
- 据微软 [MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) 的 EmfPlusBrush、EmfPlusTextureBrushData 和 EmfPlusTextureBrushOptionalData，写平铺方式，非单位矩阵另写六个浮点数。后接 EmfPlusImage 和 EmfPlusBitmap，用 BitmapDataTypePixel，行距为宽乘四。笔把同样的画刷接在笔的数据后。宽高先用 64 位相乘，检查图案加头、笔加画刷的长度。写入失败撤掉刚分配的对象记录，成功才给编号。
- 只改位图纹理和 EMF+ 部分。夹取模式又指定非零边界外颜色时，这种画刷记录没有对应字段，仍报未实现。图元文件作纹理、路径渐变画刷录制和双格式文件的普通 GDI 备份没做。每次绘制都写整块未压缩图案，重复大图会占空间。未测超大对象分段、分配失败或真 Windows 读本库文件。

## 两种位数实测

2026-12-29，990f44169 夜跑树，沿用工作目录里打到 0764 的 Wine。只对三个文件做 patch -F 0 反向和正向回放，分别与改前、改后副本 cmp。两次都用 make -j3 重编两种位数的 gdiplus.dll 换进 rt。没有从外部的干净源码重打全部补丁。

[题](../../tools/nt-answers/gdiptexture.c)的 --check 在内存 DC 上分别录 EMF+ Only 和 Dual。每种图形试四种来源（半透明、负行距 24 位、4 位索引、换色表），五种 WrapMode，四个矩阵（单位、平移、旋转后平移、放大后平移）。从 11×9 选出 9×7，索引图从半字节起。释放原件，再从增强图元文件句柄新建对象，枚举并回放。每组比较 36×28 个像素，另查保护行和行尾。

| 每种位数每行 160 组 | 改前录制失败 | 改前错点 | 改后录制失败 | 改后错点 |
| --- | ---: | ---: | ---: | ---: |
| 矩形填充 | 160 | 94776 | 0 | 0 |
| 椭圆填充 | 160 | 73328 | 0 | 0 |
| 路径填充 | 160 | 51120 | 0 | 0 |
| 矩形描边 | 160 | 46552 | 0 | 0 |
| 椭圆描边 | 160 | 35336 | 0 | 0 |
| 路径描边 | 160 | 42480 | 0 | 0 |

直接画和回放共用取样逻辑。为免同一错误抵消，另从输入图案独立算出 63 个 ARGB 值，在枚举回调里直接读对象，核对平铺、矩阵、尺寸、行距、格式和全部颜色。bad 为不符的对象数，empty 为直接画没有落下任何像素的组数。默认卷只打印观察结果，未要求真 Windows 使用同一种编码。

另用一个流连续画 12×14 格，每次改同一支画刷的平移和平铺，逐格填满整幅图。先试上面没做的边界外颜色，返回值是 edge。关画布、释放原件，再用流的字节和 SetEnhMetaFileBits 重建。两种位数的 --check 输出用 cmp 比过，默认卷改后也一样。

~~~text
改前
total cases=960 failed=960 rejected=960 wrong=343592 objects=0 bad=0 empty=0 errors=0 guard=0
sheet type=4 edge=6 rejected=168 bytes=232 count=0 reused=0 play=0 diff=1008
sheet type=5 edge=6 rejected=168 bytes=232 count=0 reused=0 play=0 diff=1008
改后
total cases=960 failed=0 rejected=0 wrong=0 objects=960 bad=0 empty=0 errors=0 guard=0
sheet type=4 edge=6 rejected=0 bytes=791800 count=168 reused=104 play=0 diff=0
sheet type=5 edge=6 rejected=0 bytes=791800 count=168 reused=104 play=0 diff=0
~~~

下列九份旧题两种位数 --check 均退出 0。另有「小题 4 份，一样 188 行，没有退步」。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只测同进程离屏。[真机题和命令](questions-for-windows.md#self-b-057b236)另列。

## 沙盒外复验

在带 night-tools、Wine 构建目录和 rt 的干净夜跑树根重打全套，查无跨进程限制时同一批题的结果。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/texture.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdiptexture.c -lgdiplus -lgdi32 -lole32 -o "$work/$a.exe"
        run_case "$a" > "$work/$a.txt"
        run_case "$a" --check > "$work/$a.check"
        cat "$work/$a.check"
        for t in gdiprecord gdipenum gdipgradient gdipstops gdipadjust gdiplock gdipformat gdipeffect gdipcaps; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    cmp "$work/x86_64.check" "$work/i686.check"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c dcmem.c
)
~~~
