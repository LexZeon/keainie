# WIC 裁剪和位图副本（B154）

微软 [IWICBitmapClipper](https://learn.microsoft.com/windows/win32/api/wincodec/nn-wincodec-iwicbitmapclipper)
把原图的一部分作为新的图像来源。[CopyPixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels)
的矩形相对当前图，空指针表示整图。工厂的 [CreateBitmapFromSourceRect](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicimagingfactory-createbitmapfromsourcerect)
复制指定区域。[wic2 真机卷](../../tools/nt-answers/wic2/windows-2025.tsv) 中 BGRA 转定点灰、定点 RGB 等有 14 行在末行行距不足时答 88982f8c。
沿用转换器的这个要求，直接取整行作复制结果的对照。工厂和裁剪器本身的返回值另问[真机](questions-for-windows.md#self-b-048b154)。

## 从哪一张图算起

17×11 灰度图裁两次，最后一张 7×5，左上角在原图 (6,4)。再取 (-1,0) 起的两点，旧库先挪回前一张图，仅检查右和下，最后从原图 (5,4) 读起。
旧库默认题输出为 `rect=-1,0,2,1 init=00000000 read=00000000 first=73 create=80070057`。工厂的起点是 UINT，和裁剪器的有符号起点不同。

[0756](../../base/wine-patches/0756-wic-crop.patch) 在 windowscodecs 里改四处。

- clipper.c 先在本层验非负起点、正宽高和完整范围，再平移。每层都要求右、下界不超过 INT_MAX，与现有转换器能接的范围一致。每次交给来源的都是局部副本。
  GetSize 和 AddRef 在锁外调用，锁内只交付一次。读取方在锁内确认初始化，持有裁剪器即可在锁外读已确定的来源。
- imgfactory.c 保持原有超出右下时截短的做法。用 UINT 算剩余宽高，截短后再验 WICRect 范围。整图和局部共用，原有的 NoCache 直接返回位图路径不变。
- bitmap.c 和 wincodecs_private.h 增加工厂私用的填图函数。原先通过锁图取得的长度只算到末行有效数据。宽 17 的定点灰图每行用 34 字节，行距 36，九行给 322 字节，转换器要 324。
  现在直接填尚未交付的自有位图，不持锁调用来源，按实际分配给足末行。没有放宽公开锁图接口报告的长度。
- 每次至多取 1 MiB 的完整行。超宽行横切，除最右段外每段像素数为八的倍数，保证 1、2、4 位图从字节边界接上。
  若自定义格式八个像素就超过上限，仍允许一整行。来源失败立即放弃这份副本，不交付部分数据。最终位图仍一次分配，分批只限制单次来源请求。

## 实测

夜跑树 9bed7b65d。先编底座。对树内 wine/src 的四个文件用 patch -F 0 反打与正打，逐个 cmp 核对。改前后都在 wine/build 用 make -j3 编两个 windowscodecs.dll，去调试信息后换进 rt。
[小题](../../tools/nt-answers/wiccrop.c) 两种位数分别用 -Wall -Wextra -Werror 编译，同一版 --check 的退出码均为 1 → 0。同一库两种位数默认卷和 --check 均逐字相同。

| 每个位数 | 旧库 | 0756 |
| --- | ---: | ---: |
| 16 组边界里读到选区外的次数 | 3 | 0 |
| 无效请求传到最底层的次数 | 10 | 0 |
| 错误选区初始化成功 | 6 | 0 |
| 定点灰、RGB、BGR 宽 1～17 复制失败 | 27/51 | 0/51 |
| 两层裁剪，八种位深，核对格式、分辨率、索引表和 329520 点，失败组数 | 0/1824 | 0/1824 |
| 限制单次 1 MiB，含 8388621 点单色行和 360001 点 BGR 行，失败组数 | 10/10 | 0/10 |

旧库奇数宽时直接转色成功，复制失败。新版逐行比对相同。第二批故意报 STG_E_READFAULT 的题，旧库一次取完，没触发失败。新版收到错误后不再取，重试四批读完。
来源在 GetSize 内重入初始化，旧库两次都成功，释放后另一张图还多一个引用。以下是新版输出节选。

~~~text
peak=1048576 large cases=10 errors=0 points=39308132 wrong=0 guard=0
fail=8003001e calls=2 returned=0 retry=4
retry cases=1 errors=0 points=1044849 wrong=0 guard=0
outer=88982f04 inner=00000000 size=7x3 refs=1,1
edges cases=1 errors=0 points=980 wrong=0 guard=0
png bytes=2996541 hr=00000000 wrongrows=0
jpeg bytes=2996541 hr=00000000 wrongrows=0
tiff bytes=2996541 hr=00000000 wrongrows=0
bmp bytes=2996541 hr=00000000 wrongrows=0
~~~

--edges 只跑新版，核对空参数、失败后再初始化、INT_MAX 右下角、UINT_MAX 宽高截短、NoCache 和超范围起点。
--files 把现场生成的 1291×849 图写到内存流，解码后复制其中 1247×801 的区域。释放解码器、帧和流后读副本，和释放前直接读同一帧比较。

--bench 从 4096×3072 BGRA 内存位图的 (11,17) 复制 3841×2160。QueryPerformanceCounter 只量工厂调用，热一次，五次取中位数。
来源调用 1 → 32，单次最大缓冲 33186240 → 1044752 字节。64 位 7.666 → 7.426 毫秒，32 位 7.961 → 7.733 毫秒。
耗时差距小，不能据此判断其他机器会提速。没有量常驻内存、超大压缩照片耗时或来源并发改写。

回归 wicturn、wicsource、wicplanes、wicscale 的 --check 两种位数均通过。wic 349、350，gdipalpha 各 23。
wic2 各 303，仍退出 1，`tested=159 bad=14 skipped=4`。未改第二卷的颜色计算。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。

## 沙盒外复验

在备好 Wine 源码、rt 和工具的干净夜跑树根执行。全套补丁重打和小题脚本的独立环境留给外面验。旧库对照仅跑 --check 和 --bench，前者预期退出 1。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1000
    work=$(mktemp -d "$CARGO_TARGET_DIR/crop.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/wiccrop.c -lwindowscodecs -lole32 -luuid -o "$work/$a-crop.exe"
        run_case "$a-crop" > "$work/$a.txt"
        for mode in --check --edges --files --bench; do run_case "$a-crop" "$mode"; done
        for t in wicturn wicsource wicplanes wicscale; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lole32 -loleaut32 -lwindowscodecs -lgdiplus -lshlwapi -ladvapi32 -lgdi32 -luuid -luser32 -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" wic.c wic2.c gdipalpha.c
)
~~~
