# WIC 回读大幅 PNG 时颜色表变了（B154）

据 [PNG 规范](https://www.w3.org/TR/PNG/)，索引指向 PLTE 里的颜色，tRNS 可另给透明度，没给的项不透明。
微软 [CopyPixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels) 取像素，
[CopyPalette](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypalette) 取这张图的颜色表。
把同一张图的颜色表倒过来，索引也倒过来，原来绿色的点仍应是绿色。

## 复现

[0583](wicadam.md)～[0585](wicrows.md) 对大图按行解。顺序图往回读、隔行图跳出缓存时从流头再开一次。
新图的宽高、行距、像素格式和隔行方式都可以和原图一样，索引却换了含义。
CopyPalette 拿的是建帧时的副本。原来 CopyPixels 接受了新索引，两个接口都答成功，在反排题的同一个坐标上，却拼出与两张图都不同的颜色。

[造图](../../tools/nt-answers/wicadam.py)沿用第 8、12 张，32769×16384，2 位索引，每行 8193 字节。
[C 题](../../tools/nt-answers/wicadam.c)先独立解替换图，记下左上角的索引和 ARGB。再开原图，隔行图取末行，顺序图只取首行。
保留原帧，改写同一个内存流，从左上角再取一个点。隔行图再取同一点，顺序图换表后再取下一行。每次同时读颜色表。
最后换回原图取左上角。失败时核对一个目标字节和前后两个哨兵，成功时只查高两位和两侧哨兵。

| 题 | 改动 | 0585 首次回读 | 0586 两次回读 |
|---|---|---|---|
| 15 隔行、16 顺序 | 索引和颜色表都倒过来 | 正确索引 3，颜色却从 ff00ff00 变成 ff03fc27 | 均拒绝 |
| 17 顺序 | 首色从不透明变成全透明 | 0000ff00 读成 ff00ff00 | 均拒绝 |
| 18 顺序 | 显式给首色写 255，颜色不变 | 成功 | 两次取首点均成功 |
| 19 顺序 | 只留前三色，原第四色改用首色 | 只看首点无差异，却接受了短表 | 均拒绝 |

## 失败后再读下一行

初版只比表。64 位从 17/21 到 18/21，隔行图过了，顺序图第一次拒绝、下一次却又成功。第二行正好在旧读头上。

~~~text
palette16 fresh=3/ff00ff00 read=88982f60 read=00000000 pixel=3/ff03fc27 line=157 mismatch
~~~

[0586](../../base/wine-patches/0586-wic-png-palette.patch)沿用原有的回读布局检查和报错。核颜色数和有效项的 ARGB，等价的表仍可读。
PNG 的 Up 滤波要用同一张图的上一行。重开前先把行号标到图尾，核对通过再从零起算。这样失败后任何未缓存的请求都得重新开流，
不能拿旧的解压状态接着读。旧缓存命中仍取原图。没有加锁，也不在逐行复制时比较颜色表。

这是本地一致性检查。没有假定 Windows 在流被改写后一定报错，具体行为见[真机补问](questions-for-windows.md#self-b-026b154)。
没有检查首次顺读途中改流、同表换像素或换 ICC 配置。没有量逆读速度。

## 本机结果

在 3db46c220 的工作目录，原 14 张图重造后 cmp 相同。用已有 wine/src 反打、重打 0586（patch -F 0），各自与原稿 cmp 相同。
先后用 make -j3 编两种位数的 windowscodecs.dll，去调试信息后换入 rt。题用 MinGW -O1 -Wall -Werror -static，
走普通 IWICImagingFactory::CreateDecoderFromStream，未指定解码器。64、32 位旧库均退出 1，新库均退出 0。两边相同的输出节选如下。

~~~text
palette15 fresh=3/ff00ff00 read=00000000 pixel=3/ff03fc27 line=157 mismatch
palette17 fresh=0/0000ff00 read=00000000 pixel=0/ff00ff00 line=157 mismatch
passed=17/21

palette15 fresh=3/ff00ff00 read=88982f60 read=88982f60 restore=ok
palette16 fresh=3/ff00ff00 read=88982f60 read=88982f60 restore=ok
palette17 fresh=0/0000ff00 read=88982f60 read=88982f60 restore=ok
palette18 fresh=0/ff00ff00 read=00000000 pixel=0/ff00ff00 read=00000000 pixel=0/ff00ff00 restore=ok
palette19 fresh=0/ff00ff00 read=88982f60 read=88982f60 restore=ok
passed=21/21
~~~

两种位数原 16 题都过，含 0585 的四张顺序图各 712 块和截断流。另跑 wicleft large fuzz，129 MiB PNG 和 JPEG 各五块、各 12 次变异，均答 errors=0。
wicfuzz 1000 png 均答 `png done=1000 frames=151 items=89`。沙盒跨进程放句柄报 Operation not permitted，只测进程内。

## 沙盒外复测

在有 rt 和夜跑工具的仓库根，给 target-cx 留 340 MiB。以下重打全套补丁、换入两种位数的库，跑完整 wicleft.sh。核对各答 passed=21/21。

~~~bash
(
    set -eu
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -le 1708
    bash night-tools/dll.sh windowscodecs
    bash tools/nt-answers/wicleft.sh rt
)
~~~
