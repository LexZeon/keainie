# GDI+ 高位深内存图写白变黑（B238）

微软 [Pixel Format Constants](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-constant-image-pixel-format-constants) 规定 PixelFormat64bppPARGB 每个分量 16 位，颜色已乘透明度。
[64 位](../../tools/nt-answers/wic2/windows-2025.tsv)和 [32 位](../../tools/nt-answers/wic2/windows-2025-32.tsv)的真机答卷中，
32bppBGRA 转 64bppPBGRA 时，80804020 存成 20 10 40 20 80 40 80 80。反向的第一个点 03 14 25 36 47 58 69 7a 得 29 71 b8 7a。
这两行能核对相同排列的整数运算。GDI+ 本身能接受哪些格式、转色时是否同样舍入，另有[真机题](questions-for-windows.md#self-b-053b238)。

从桩表（用 `tools/wine-checks/stubs.py` 生成）的 GdipBitmapSetPixel 查到一种写成功却丢颜色的情况。旧代码把八位预乘分量放到 WORD 的低八位，读时只取高八位。
不透明白读回黑色，半透明图另存也只留下透明度。[0751](gdipwide.md)修的是编解码交接时的通道顺序和位深，没覆盖外部提供的预乘内存图。

## [0761](../../base/wine-patches/0761-gdiplus-words.patch) 在 image.c 改的地方

- 写点按 BitmapData::Stride 用指针宽度算行首。颜色乘 257 扩到 16 位，再乘八位透明度、除以 255。用 memcpy 读写四个 WORD，外部缓冲区不要求八字节对齐。
- 读点先在 16 位分量上解除预乘，再取高字节。分量不超过透明度时乘 65535 的积能放进 UINT，超出的按上面的反向答卷截到白。透明度为零沿用原来的黑色。
- 据微软 Bitmap::LockBits、UnlockBits 和 Clone，借出选区、写回、复制都要保留目标格式能表示的颜色。
  48 位 RGB 与 64 位 ARGB 互转只增减透明度。64 位预乘转这两种时保留反算后的整个 WORD，转 32 位预乘直接取四个高字节。
  没有增加整图副本、锁或回调。没有新增转入 64 位预乘图的格式组合，也没有扩展 ConvertFormat。
- [gdiphist.c](../../tools/nt-answers/gdiphist.c) 的 --check 用高低字节相同的预乘样本。原先按八位反算直色，现按真机 WIC 行在原位深反算。未改真机卷或直方图的分桶算法，64 位预乘直方图如何降位仍见[原问题](questions-for-windows.md#self-b-051b238)。

## 离屏实测

2026-12-29，夜跑树 6a140fa11。本地 Wine 已打前序补丁，保留 image.c。旧版 make 报两种位数均为 up to date，改后 make -j3 重编，分别换进 rt。
对保留的文件用 patch -F 0 正反回放并用 cmp 逐字核对。另用 git apply 反查时 Wine 子目录的 .gitattributes 第 1 行报属性宏不允许。
[gdipwords.c](../../tools/nt-answers/gdipwords.c) 默认卷和 --check 各自用 cmp 核对两种位数。以下为每个位数的结果。

~~~text
旧
set=ffffffff words=00ff,00ff,00ff,ffff got=ff000000
set=80804020 words=0010,0020,0040,8080 got=80000000
first=80204080 file=80000000
新
set=ffffffff words=ffff,ffff,ffff,ffff got=ffffffff
set=80804020 words=1020,2040,4080,8080 got=80804020
first=80204080 file=80204080
~~~

| --check 项 | 检查数 | 旧 wrong | 新 wrong |
| --- | ---: | ---: | ---: |
| 两行 WIC 答案和写后读 | 24 | 18 | 0 |
| 写点看原始字节 | 131072 | 130560 | 0 |
| 局部读写后比全缓冲区 | 20 | 20 | 0 |
| 64 位预乘来源 | 37900 | 18820 | 0 |
| 64 位直色来源 | 22740 | 7580 | 0 |
| 48 位来源 | 22740 | 7580 | 0 |
| TIFF | 3598 | 3598 | 0 |
| PNG | 3598 | 3598 | 0 |

- 上表各行均为 errors=0 guard=0，旧版退出 1，新版退出 0。写点枚举 256 种透明度与 256 种颜色分量，正负行距各一遍。
- 十种宽度各试正负行距。局部读写把 48 位图按 64 位 ARGB 锁住，只改中间一点的绿色低字节。另用负行距输出缓冲区，比较直接锁选区与复制后锁整图的结果和独立算出的期望值，检查行尾和原图。
- 另存用 257×7 的半透明图，正负行距各一张。由 WIC 直接解文件，核对 32 位 BGRA。未声称 64 位图另存能保留 16 位精度。默认卷额外问 48 位 RGB、64 位 ARGB 转 64 位 PARGB，锁图和复制都仍答 6。
- 两种位数各过 gdiphist、gdipwide、gdiplock、gdipformat、gdipturn、gdipeffect、gdipgradient 的 --check。沙盒报跨进程放句柄 Operation not permitted，只测同进程。
  自动审批拒绝清理测试家及随后的小题命令，保留 target-cx/home-b053。另在同一测试家直接跑四题，按 small.sh 规则计分。
  wic 349 / 350，gdipalpha 各 23，dcmem 各 71。wic2 两边都对 303 行，上述两行一致，仍退出 1，原输出 tested=159 bad=14 skipped=4。

## 沙盒外复验

在有 night-tools、Wine 构建目录和 rt 的干净夜跑树根重打全部补丁，核对无跨进程限制时的结果。真 Windows 上只跑[默认卷](questions-for-windows.md#self-b-053b238)。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/words.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipwords.c -lgdiplus -lwindowscodecs -lole32 -luuid -o "$work/$a-words.exe"
        run_case "$a-words" > "$work/$a.txt"
        run_case "$a-words" --check
        for t in gdiphist gdipwide gdiplock gdipformat gdipturn gdipeffect gdipgradient; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c wic2.c dcmem.c
)
~~~
