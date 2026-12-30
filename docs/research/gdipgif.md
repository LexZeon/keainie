# GDI+ 播放动画 GIF（B234）

据 GIF89a 第 18、20、21、23 节和微软 [WIC 原生元数据查询表](https://learn.microsoft.com/windows/win32/wic/-wic-native-image-format-metadata-queries)，
逻辑屏幕有自己的宽高。单帧矩形有自己的左上角、宽高和色表。四个坐标量都是无符号数。
[Image::SelectActiveFrame](https://learn.microsoft.com/windows/win32/api/gdiplusheaders/nf-gdiplusheaders-image-selectactiveframe) 选择当前显示的帧。
[0645](bigreview-d.md) 已让 WIC 写出的逻辑屏幕容得下偏移帧，[0740](wicgif.md) 核了写入失败。这次查读端。

用 [gdipgif.c](../../tools/nt-answers/gdipgif.c) 在内存中按 GIF89a 附录 F 直接写码，不依赖底座的 GIF 编码器。
一张 7×5 的动画，首帧只画 (2,1) 起的 3×2 矩形。旧版答 `image=1 load=0 size=3x2 frames=5`，还把首帧画到了原点。
初始屏幕本来就小了，后续的右边、下边也画不进来。另一个例子首帧铺满但要求恢复前图，切到下一帧后仍有首帧的颜色。

## [0752](../../base/wine-patches/0752-gdiplus-gif.patch) 做的事

- 动画从解码器的逻辑屏幕描述符取宽高。沿用原有的分配上限，先裁到画布内再计算 CopyPixels 的字节数。单帧 GIF 仍走原来的索引图解码。
- 初始显示、倒放、跳帧和恢复前图从背景开始合成。中间帧要求保留时才贴上，透明点不盖底图。要求恢复背景时只填它自己的矩形，要求恢复前图时跳过。目标帧先显示，离开时才处置。
- 连续前进且不用恢复前图时，只暂存下一帧矩形。这样通常不用再分配一张全图。先在图像锁外取 WIC 的矩形、调色板展开后的像素和处置值，成功后才在锁内一次更新。
- 按 Bitmap::LockBits、UnlockBits，借出的行还没归还时不换画面。越过末帧的请求也不会改图。ConvertFormat 后每点可能只有两字节，切帧重新合成到四字节的行，避免按旧行距写入。

## 离屏实测

2026-12-29，起点 643b523f0。用本树 wine/src、wine/build，改前改后各用 make -j3 重编 gdiplus 的 image.c 并重链两种位数，换进 rt。
只取影响 image.c 的十份补丁反向撤回再按序正打，patch -F 0，cmp 与实测源码一致。没有用目录外的 Wine 源码重打一整套。
两种位数分别跑，每个版本的两份默认样本原始记录逐字一致。以下数字是单个位数。

第一到三组把前三帧的处置各取 0～3，交替用局部和全局色表，含没有控制块的帧。每组 64 张，每张五帧，顺选、倒选、跳选、重选共 17 次。
期望值按时间顺序逐点算，先画再恢复旧颜色。完全透明时不比隐藏的 RGB。取点失败也算错点，例如旧版在被裁掉的位置答 2。

| 题 | 张数 | 对照点 | 尺寸错误改前 → 改后 | 错点改前 → 改后 |
| --- | ---: | ---: | ---: | ---: |
| 首帧铺满 | 64 | 38080 | 0 → 0 | 1812 → 0 |
| 首帧偏移 | 64 | 38080 | 64 → 0 | 34440 → 0 |
| 偏移且首帧有透明色 | 64 | 38080 | 64 → 0 | 34376 → 0 |
| 越界选帧、锁图、解锁后再选 | 1 | 631 | 0 → 0 | 17 → 0 |
| 左或上偏移 40000 | 2 | 102 | 2 → 0 | 68 → 0 |
| 合计 | 195 | 114973 | 130 → 0 | 70713 → 0 |

锁图组先选不存在的第六帧。两版都答 `past=1`，旧版在失败前已改了 17 点。随后锁图换帧，旧版答成功，新版拒绝，解锁后能正常切换。
下面是新版的输出节选。最后六张只在新版跑，另核单帧以及转成 555、565、24 位、32 位 RGB 和预乘色再换帧。旧代码固定按四字节写点，未在窄行上试写。

~~~text
offset images=64 errors=0 size=0 frames=1088 points=38080 wrong=0
locked=4 held=ffab3020,ffab3020
formats images=6 errors=0 size=0 frames=6 points=210 wrong=0
large images=2 errors=0 size=0 frames=34 points=102 wrong=0
~~~

## 顺播计时

用 QueryPerformanceCounter 计从首帧依次前进四次的时间，不计回到首帧。每轮五遍、五轮取中位数，单位是每次选帧的微秒。
最初每轮五十遍的旧版 32 位计时在 45 秒内没有输出，缩短后两版统一重测。

| 1024×768 首帧铺满，接四个局部帧 | 原版 | 0752 |
| --- | ---: | ---: |
| 64 位 | 215.27 | 198.00 |
| 32 位 | 521.63 | 456.25 |

首帧只有 2×2 时，旧版的画布也只有 2×2，不能直接比。另用这张动画比两份已经修好尺寸的中间版本，每轮五十遍。
逐步复制整屏的版本 64、32 位各 909.10、1187.81 微秒，只暂存下一帧的版本各 147.71、375.02 微秒。
该样本最大的下一帧是 4×4，暂存像素 64 字节，整屏是 3145728 字节。这里不计解码器和其他分配。
倒放、跳帧、恢复前图仍要重放，临时多一张画布和一帧。未量长动画随机跳转和实际播放器的帧率。

## 范围与复测

保留原有的背景选法，首帧有透明索引时用透明底，否则取全局表背景色，取不到沿用白色。
透明底、缺省处置、选帧错误码和转换后格式仍等[真机答卷](questions-for-windows.md#self-b-044b234)。没有改 WIC 写流、单帧偏移解释或动画调度。
未验耗尽内存、并发编辑和真实窗口。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。

两种位数各跑高位深 168 组、格式转换 1944 组、锁图 19602 组、局部绘制 726 组、旋转 4680 组、属性含重入 951 项、调色、枚举、录制和 JPEG 43 项。
WIC 四组画布题均答 5×3，另有 `gif frames=4 metadata=ok`。写流 33 次报满、33 次短写和 7 次定位失败均未误报成功。
small.sh 按行计分，gdipalpha 各 23，wic 349、350，wic2 各 303，均到原下限。两份 wic2 均有 `tested=159 bad=14 skipped=4`，计分不代表程序退出码。

沙盒外在已备好 wine、rt 的干净夜跑树根运行。脚本重打全套补丁，结束时清掉本次测试家。
只对比旧版时，在旧树用这份 C 题加 `--check --original` 跳过改格式后选帧的题。不要在旧版上跑默认样本。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1000
    work=$(mktemp -d "$CARGO_TARGET_DIR/gif.XXXXXXXX")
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
        for t in gdipgif gdipwide gdipformat gdiplock gdipturn gdipprops gdipeffect gdipenum gdiprecord wicjpeg; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
        run_case "$a-gdipgif" > "$work/$a.txt"
        run_case "$a-gdipgif" --time
        run_case "$a-gdipprops" --check --nested
        run_case "$a-gdiplock" --draw --check
        for t in wicleft wmpfail; do
            "$a-w64-mingw32-gcc" -O1 -Wall -static "tools/nt-answers/$t.c" -lole32 -loleaut32 -lwindowscodecs -lshlwapi -luuid -o "$work/$a-$t.exe"
        done
        run_case "$a-wicleft" screen
        run_case "$a-wicleft"
        run_case "$a-wmpfail" --gif --retry --reenter
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c wic2.c
)
~~~
