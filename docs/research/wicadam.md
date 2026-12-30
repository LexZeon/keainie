# WIC 读取大幅隔行 PNG（B154）

## 为什么顺序图能看，隔行图打不开

据 [PNG 规范的 Adam7 扫描顺序](https://www.w3.org/TR/PNG/)和微软
[IWICBitmapSource::CopyPixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels)，
一行像素可能来自好几遍扫描。调用者可以只要一个矩形，给定行距，也可以传空矩形指针取整图。
[第三轮](wicleft.md)的 0574 能按行解顺序图。隔行图一直要存下全部像素，超过本地 128 MiB 预算时，连右下角一个点也读不到。

[0583](../../base/wine-patches/0583-wic-adam7.patch) 沿用 0574 的锁外读流、回读和解码预算。
每像素至少 8 位、展开超过 128 MiB 且不超过 1 GiB 的 Adam7 图，交给 libpng 分遍解滤波和转换颜色。
按公开的 PNG_PASS_* 宏把每遍的小图还原到整图坐标。不相交的行仍要解码，只省下输出。
横向连续的最后一遍整段复制。七遍全读完才把连续整行留给下一次请求，最多 16 MiB。
超过这段能放下的行数或分配不成，就用一行临时空间直接拼进目标。回读重查行距、高度、像素格式和隔行方式。
遇到截断，不能把只填了一部分的结果当成完整的缓存。直接写入中途失败时，调用者的缓冲区可能已有部分像素。

## 独立造图，逐字节核对

[造图脚本](../../tools/nt-answers/wicadam.py)按七张子图的原点和步长写 IDAT，用标准库压缩，滤波取 0。
[读图题](../../tools/nt-answers/wicadam.c)从资源建内存流，按整图坐标、通道和字节序独立算期望值。
每张图取九次，含连续行、跨缓存边界、右下角、逆序、窄长条、整行、去掉两侧的宽条和整图。
每次先把缓冲区少报一字节，要求失败且整块没动。再只给到末行最后一个有效字节，核对每个像素、开头和每行末尾七字节。
另把大 RGB 图的流截去一半，两次请求右下角，检查失败后目标前后各一字节。失败阶段只描述本地表现。

用本目录已有的 Wine 源码，单独以 patch -F 0 退下、打上 0583，两次都 cmp 核对源码，再用 make -j3 重编、换入两种位数的 windowscodecs.dll。
同一份九次读图题，改前两边都只过小图。下面是改前两边相同的行和改后 64 位的输出。

```text
adam2 line=76 hr=8007000e
adam3 line=76 hr=8007000e
adam2-cut line=76 hr=8007000e
passed=1/4

adam1 37x23 rects=9 ms=0
adam2 8193x5505 rects=9 ms=1297
adam3 4097x4097 rects=9 ms=1156
adam2-cut failed=2 guards=ok
passed=4/4
```

32 位也答 `passed=4/4`。每张一次，从开流到逐字节核完含分配和短缓冲检查，单位毫秒。计时器分辨率有限。

| 图 | 64 位 | 32 位 |
|---|---:|---:|
| 37×23，RGB 每通道 8 位 | 0 | 15 |
| 8193×5505，RGB 每通道 8 位 | 1297 | 1797 |
| 4097×4097，RGBA 每通道 16 位 | 1156 | 1641 |

## 回归和范围

- 顺序 PNG、JPEG 各 129 MiB、各五个矩形，两位数均答 `errors=0`。两边各跑 6536 次变异，PNG 1000 次中读出 151 帧和 89 项属性。坏 JPEG XR 仍有 Unrecognized WMPTag 提示。313 次流故障均无误报成功。
- 依 [wic.py](../../tools/nt-answers/wic.py) 忽略新位图的 first，第一卷 349、350（32 位含 END），第二卷各 303/362。第二卷退出 1，`Wic2/matrix tested=159 bad=14 skipped=4` 和两份 Windows 答案相同。
- 未验每像素 1、2、4 位的大图、其他滤波和色型、受限内存下的回退或真实软件。整行缓存之外还得重解七遍，频繁跳读会慢。没量内存峰值，没跑真 Windows。
- 沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。本轮只测进程内。逐项运行了脚本里的题，未在沙盒内从头重建整套补丁。

带 rt 和夜跑工具的仓库根目录可重打整套补丁并复测。命令会替换两份 windowscodecs.dll，测试家用完即收。先给 target-cx 留出约 260 MiB。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
    mkdir -p "$CARGO_TARGET_DIR"
    KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/adam.XXXXXX")
    trap 'rm -rf "${KEAINIE_HOME:?}"' EXIT
    export KEAINIE_HOME TMPDIR="$KEAINIE_HOME"
    bash night-tools/dll.sh windowscodecs
    (cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
    test -n "$so"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$KEAINIE_HOME/"
    bash tools/nt-answers/wicleft.sh rt "$KEAINIE_HOME/keainie-base"
)
~~~
