# WIC 大图缩放（B154）

微软 [IWICBitmapScaler](https://learn.microsoft.com/windows/win32/api/wincodec/nn-wincodec-iwicbitmapscaler)
按目标宽高和[插值模式](https://learn.microsoft.com/windows/win32/api/wincodec/ne-wincodec-wicbitmapinterpolationmode)缩放位图。
[CopyPixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels)
允许只要一块，输出有行距和长度限制，且建议按从上到下的次序取行。
最近邻每点取一个来源点。本轮保留旧库的取样原点和取整，具体位置和其他模式留给[真机题](questions-for-windows.md#self-b-047b154)。
[0754](wicturn.md) 改的是旋转，缩放另走 scaler.c。

## 一张长图的右端

把 131072×1 的图缩成 65536×1，取最后六点。按原来的整数比例，从来源第 131060 列起隔一点取一个，列号从零算。
旧库算 65530 × 131072 时只留 32 位，除以 65536 以后从第 65524 列开始取，答成功，六点全错。
另一类是选区两头之间发生回绕，首尾推不出中间要用的范围。初版题两种情况混跑，旧库 64 位报
`wine: Unhandled page fault on read access`，退出 5，没拿到具体题号。32 位跑完，九组里错 1116316 个点。
把其中两块移到新版专跑的 --large，改前改后只用同一版 --check 做下表对照。

[0755](../../base/wine-patches/0755-wic-scale.patch) 只动 windowscodecs/scaler.c。

- 先检查目标区域。有效行长、前面各行的跨度和末行需要的字节数用 64 位算。来源坐标在整幅目标图上按比例映回，乘积也用 64 位。来源范围超过有符号矩形可表达的边界就报参数错。
- 取样从目标位置 x 对应的来源列开始。每走一步加上原宽除以目标宽的商，余数攒够目标宽再进一列。换块后按整图位置重算余数。横向不变时整段复制。
- 临时像素最多 1 MiB。把来源块末端的下一列乘目标宽、除原宽向上取整，得到下一块首个目标点，行方向同理。超宽行横切，两个样点远到放不进同一块时逐点取。纵向缩小到一半及以下只取用得上的行。
- 先锁外问尺寸、格式、取引用或转 BGRA，锁内只交付一次。来源在取格式时重入，保留先完成的一份。取像素前只在锁内确认初始化完成。来源报错立即返回，已交付的块不回滚，下一次从请求的起点重新取。

## 同题两种位数

夜跑树 9cef9fb1d。树内 wine/src 上对唯一涉及的 scaler.c 用 patch -F 0 反打、正打，各用 cmp 核对原稿。
改前后都用 wine/build 的 make -j3 重编两种位数，去调试信息后换入 rt。未在沙盒里从目录外重复制全套 Wine。

[小题](../../tools/nt-answers/wicscale.c)按需生成来源点，独立用 64 位乘除逐点核对。两种位数的 --check 输出逐字相同，退出码 1 → 0。
默认问卷的 25 行在改前改后和两种位数间均相同。每个位数的结果如下。

| 题 | 次数 | 失败，改前 → 改后 | 错点，改前 → 改后 | 改后核对点数 |
| --- | ---: | ---: | ---: | ---: |
| 8 到 144 位九种格式，整图、内框和末点 | 3267 | 0 → 0 | 0 → 0 | 834354 |
| 长度、行距、负起点和越界，要求先拒绝 | 4356 | 0 → 0 | 无改写 | 0 |
| 1、2、4、32 位内存图先裁剪，逐行缩放 | 24 | 0 → 0 | 0 → 0 | 1396372 |
| 大坐标和限制单次读取 1 MiB 的来源 | 9 | 4 → 0 | 115 → 0 | 1643417 |
| 取图失败后重取 | 1 | 0 → 0 | 0 → 0 | 1217958 |
| --large 跨段、超宽行、稀疏取样和接近 INT_MAX 的坐标 | 7 | 只测新版，0 | 只测新版，0 | 6443884 |

旧库九题只读出 193 个点，另四次被限量来源拒绝。横纵各一亿多的图缩到 17×19，只生成了 323 个 18 字节的点。
重试题旧库一次取完，未触发第二次报错。新版第二次按题意收到 STG_E_READFAULT，随即停止，重取 17 批成功。
三行、行距 0x80000000 的题，来源第一次就拒绝，防止旧库真按这个行距写。新版在问来源前拒绝。

~~~text
edges cases=9 errors=0 points=1643417 wrong=0 guard=0
stride hr=80070057 calls=0
fail=8003001e calls=2 retry=17 peak=1044620
retry cases=1 errors=0 points=1217958 wrong=0 guard=0
outer=88982f04 inner=00000000 size=7x3 refs=1,1
large cases=7 errors=0 points=6443884 wrong=0 guard=0
~~~

## 实测与范围

--bench 在真实 4096×3072 BGRA 内存位图外加调用计数。QueryPerformanceCounter 只量 CopyPixels，热一次，五次取中位数。
缓冲是单次交给来源的最大字节数。未量进程常驻内存。缩小后来源调用增加，压缩图片、跨进程、解码器倒读或反复取同一行的耗时另验。

| 目标 | 调用次数 | 最大字节数 | 64 位，毫秒 | 32 位，毫秒 |
| --- | ---: | ---: | ---: | ---: |
| 256×192 | 1 → 192 | 49902468 → 16324 | 12.002 → 0.126 | 11.896 → 0.218 |
| 1920×1080 | 1 → 1080 | 50274320 → 16376 | 22.413 → 2.963 | 25.978 → 6.200 |

同一新家串行跑 wicturn、wicsource 和 wicplanes，两种位数各过 11676、51、1356 组。
按 wic.py --score，wic 349、350，wic2 各 303，后者仍退出 1，矩阵行 tested=159 bad=14 skipped=4。gdipalpha 各 23 行。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。
未验并发改图和真实内存分配失败。其他插值模式仍沿用原来的最近邻回退。

## 沙盒外复验

在备好 wine、rt 和工具的干净夜跑树根执行。旧库对照只用 --check 和 --bench，前者预期退出 1。--large 只在有 0755 的树跑。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1000
    work=$(mktemp -d "$CARGO_TARGET_DIR/scale.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/wicscale.c -lwindowscodecs -lole32 -luuid -o "$work/$a-scale.exe"
        run_case "$a-scale" > "$work/$a.txt"
        run_case "$a-scale" --check
        run_case "$a-scale" --large
        run_case "$a-scale" --bench
        for t in wicturn wicsource wicplanes; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lole32 -loleaut32 -lwindowscodecs -lgdiplus -lshlwapi -ladvapi32 -lgdi32 -luuid -luser32 -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" wic.c wic2.c gdipalpha.c
)
~~~
