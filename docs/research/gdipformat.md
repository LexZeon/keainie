# GDI+ 位图格式转换（B238）

据微软 Bitmap::ConvertFormat、DitherType、Pixel Format Constants、ImageFlags 和 BitmapData，
转换要在原来的位图对象上生效。[上轮](gdiplock.md)的 LockBits 能借另一种格式的扫描线，解锁后图本身仍是原格式。
导出桩清单（用 `tools/wine-checks/stubs.py` 生成）里的 GdipBitmapConvertFormat 一律返回 6（NotImplemented），调用者拿不到要求的格式。

## 六种真彩目标

[0747](../../base/wine-patches/0747-gdiplus-format.patch) 接 None、Solid 两种不抖动的请求。目标为 RGB555、RGB565、
24 位 RGB、32 位 RGB、ARGB、PARGB。来源可用索引图，按原调色板取颜色。扩展位深、索引目标、ARGB1555 目标和抖动留待真机。
不在真彩目标上使用选色表或透明阈值。

按有符号行距读每一行，检查行宽和末行偏移。转换时另分一张图，沿用内部图的大小上限。锁图期间不换像素，全部行成功才换。
只释放图自己分的内存和不再使用的调色板，调用方传入的 Scan0 不动。保留解码器、分辨率和照片属性，没有在锁内读流或释放接口。
一次转换需要同时容纳原图和目标图。原图已是目标格式时直接保留。

## 共用取色的两处问题

1. 据 [wic2 的真机行](../../tools/nt-answers/wic2/windows-2025.tsv)，16bppBGR555、16bppBGRA5551 转 BGRA 时绿色的五位补成八位。
   例如[题](../../tools/nt-answers/wic2.c)的第二个点是 25 36，绿为 17，真机给 8c。旧代码从第 6 位起补三位，得到 88。
   现在从第 7 位起取，两个格式共用取色。这里借真机核对相同的位布局，GDI+ 接口本身另问真机。
2. 预乘色的 RGB 已乘过透明度，直接拷四字节再忽略透明度会变暗。比如 80008000 转 RGB 应得 00ff00。
   旧的还原路径也有误差，通道和透明度同为 127 时得到 254。保留原有向下取整，把 255 除以透明度的倒数系数改成向上取整的 16 位小数。
   对于合法通道，额外误差小于 255/65536，比离下一个整数的最小距离 1/255 小。整除时不再少 1。
   非整除的最终舍入请真机裁定。32 位直拷只留同格式和 ARGB 到 RGB，CMYK 也不再按 RGB 直拷。

## 双位数实测

[gdipformat.c](../../tools/nt-answers/gdipformat.c) 用九种来源、六种目标、九种宽度、正负行距和两种不抖动的请求。
先从原始字节和调色板独立算出预期值，再锁住新格式逐点比。另核外部缓冲区、透明标志、DPI 和调色板。
同一新测试家内用 make -j3 分别重编旧、新 gdiplus.dll，替换到 rt。两种位数各自得到下列结果。

~~~text
旧版
cases=1944 unsupported=1944 points=0 changed=0 failed=1944 locks_bad=6 png_bad=1 sweep_bad=8
新版
rollback cases=4 bad=0
cases=1944 unsupported=0 points=151200 changed=0 failed=0 locks_bad=0 png_bad=0 sweep_bad=0
~~~

第一版接通入口后 64 位还错 288 组，180 组来自 RGB555，108 组来自 PARGB。修正上面两处后清零。
另从 LockBits 直接借目标格式，遍历两个 16 位格式的所有位型和透明度 1～255 下全部合法预乘通道，核对共用代码。
每种位数的错误点如下。最后一列是先做 ConvertFormat 再锁同格式。

| 来源 → 目标 | 核对点数 | 旧锁图 | 新锁图 | 新转换 |
|---|---:|---:|---:|---:|
| RGB555 → ARGB | 65536 | 57344 | 0 | 0 |
| ARGB1555 → ARGB | 65536 | 57344 | 0 | 0 |
| PARGB → ARGB，整除 | 1740 | 924 | 0 | 0 |
| PARGB → RGB，整除 | 1740 | 1484 | 0 | 0 |

非整除的 31155 点另报 diff_floor，新版四条路径均为零，不据此判真机。读、写、读写分别借原行和临时行，六次均能解锁再转。
另测复制后独立转换、保存 PNG 再载入、再次转两遍。最后加的四组失败保护只在新版底座跑，含正负短行距、索引目标和误差扩散。
--check、--edges 和无参数的三份输出各自用 cmp 核对两种位数。

相邻题 gdiplock 19602 组、局部画图 726 组、gdipturn 4680 组、gdipprops 950 项、wicjpeg 43 项均过，gdipenum、gdiprecord 零失败。
gdipalpha 各 23，按 wic.py 计第一卷 349、350，第二卷各 303，仍退出 1。两份真机与本机同有 Wic2/matrix 的 tested=159 bad=14 skipped=4。
沙盒拒绝跨进程放句柄，只测同进程。未测分配失败、同一张图并发修改、大图或多帧切换。真机细节见[问题单](questions-for-windows.md#self-b-039b238)。

## 沙盒外复测

本轮只在工作树里对 image.c 反打再正打七份补丁，patch -F 0 后与编译版逐字相同。在有足够空间的干净夜跑树根重打全套。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/format.XXXXXXXX")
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
        for t in gdipformat gdiplock gdipturn gdipprops gdipenum gdiprecord wicjpeg; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
        run_case "$a-gdipformat" --edges
        run_case "$a-gdipformat" > "$work/$a.txt"
        run_case "$a-gdiplock" --draw --check
        run_case "$a-gdiplock" --reuse --check
        run_case "$a-gdipturn" --stream
        run_case "$a-gdipprops" --check --nested
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c wic2.c
)
~~~
