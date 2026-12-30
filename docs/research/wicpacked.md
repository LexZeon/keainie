# WIC 读取每像素 1、2、4 位的隔行 PNG（B154）

据 [PNG 扫描线和 Adam7](https://www.w3.org/TR/PNG/)、微软 [WIC 原生像素格式](https://learn.microsoft.com/windows/win32/wic/-wic-codec-native-pixel-formats)和
[CopyPixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels)，
[0584](../../base/wine-patches/0584-wic-packed-png.patch) 让两种位数都能读超过 128 MiB 的 1、2、4 位隔行图，也能从一个字节中间开始取图。相同测试从 4/11 到 11/11。

## 哪些位属于这个矩形

[0583](wicadam.md) 按每像素的字节数算大图行距。不到 8 位时这个数是零，进不了分行解码，小图在裁剪起点不对齐时也会报错。
每行的位数要先乘宽度再向上取整到字节。先按 64 位核单行预算，过了才用 32 位算行距，展开上限仍是 1 GiB。
只给隔行图放开低位深的分行读取。顺序图低于 8 位时仍受 128 MiB 整图预算限制。

- 从第 0 行起数。前六遍扫偶数行，先清这些行的有效字节，再按子图列号取样本，按整图横坐标减矩形左边界填进目标，从高位排起。
- 第七遍的奇数行、小图和最多 16 MiB 的整行缓存共用一次连续取位。需要拼接相邻字节时，先核下一个字节里是否还有要取的位。末字节的空位在本地清零，未用它判真机对错。
- 跳出缓存需重新读流。65537 和 65538 像素宽的黑白图每行都是 8193 字节，不能只核对行距。底座重开后另核宽度。命中缓存时不重读，没检测同尺寸图内容的变化。沿用原来的锁外读流和失败处理。

## 试法与结果

在本目录用 8855cdbe1 的底座、已有 Wine 11.0 源码和 libpng 1.6.51，无头、单屏，依次跑 64 位和 32 位。没采集机型、系统版本、负载和内存峰值。
先用 [Python](../../tools/nt-answers/wicadam.py) 分七遍造图，滤波取 0。[C 题](../../tools/nt-answers/wicadam.c) 用整图坐标独立排出期望值。
门槛是原四项仍过，新增三种位深各一大一小和截断流都过。每次先少报一字节，要求失败而且整块不动，再只给到末行最后一个字节，逐行核有效位、前导字节和行后七字节。
除原有九次请求，每张低位深图还查末两行最后 37 列的全部 703 个连续区间。三张大图各有 16384 行，每行多出一个像素，按行补齐后刚好超过 128 MiB 共 16 KiB。
整图和窄长条直接拼入目标。另把一张 2 位图的流截半，两次读右下角。

在现有源码上用 patch -F 0 单独退下、打上 0584，两次都用 cmp 对原稿，再 make -j3 重编两份 windowscodecs.dll，换进 rt。改前两边都有以下输出。

```text
adam4 line=44 hr=80004005
adam7 line=123 hr=8007000e
adam8 line=123 hr=8007000e
adam9 line=123 hr=8007000e
passed=4/11
```

第一次两边各过 11 项后加了穷举和换流。读完整图后，把内存流换成多一列的图，再读左上角。单独去掉宽度检查，64 位答
`adam7 resize=00000000 line=92 mismatch`、`passed=10/11`。恢复后两边都报 88982f60，目标未动。换流错误码和截断报错阶段留[真机题](questions-for-windows.md#self-b-017b154)。

最终两边各过 11 项。下表是单次 GetTickCount 差值，含分配、检查、换流，单位毫秒。零表示计时器未走一格。改前低位深图失败，没有完整耗时。

| 图 | 64 位改前 → 改后 | 32 位改前 → 改后 |
|---|---:|---:|
| RGB 37×23 | 16 → 16 | 0 → 0 |
| RGB 8193×5505 | 1390 → 1344 | 1875 → 1906 |
| RGBA 每通道 16 位 4097×4097 | 1250 → 1218 | 1656 → 1656 |
| 1 位索引、2 位灰、4 位索引各 37×23 | 均 0 | 均 0 |
| 黑白 65537×16384 | 2250 | 3110 |
| 2 位索引 32769×16384 | 1579 | 2328 |
| 4 位灰 16385×16384 | 1343 | 1891 |

- 两边各跑 6536 次变异、313 次写流故障。PNG 1000 次中读出 151 帧、89 项属性。坏 JPEG XR 仍报 Unrecognized WMPTag。129 MiB 顺序 PNG 和 JPEG 各五块均答 errors=0。
- 依 wic.py 去掉不稳定的 first，第一卷 349、350（32 位多 END）。第二卷各 303/362，退出 1，矩阵行 `tested=159 bad=14 skipped=4` 与两份真机答案相同。旧题 wic.c 第 242、275 行仍报缩进警告，新题两种位数 -Wall -Werror 过。
- 沙盒拒绝跨进程放句柄。只测进程内，没测实际软件、其他滤波、强制分配失败或真 Windows。下一步可量连续来回跳出缓存的代价，仍需重解七遍。

## 沙盒外复测

在有 rt 和夜跑工具的工作目录重打全套补丁，替换两份 windowscodecs.dll，再跑两种位数的离屏题。给 target-cx 留约 600 MiB，复制产物后清理 base-host 的编译缓存。沙盒内只单独重放 0584 并分步跑题。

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
    (cd base && cargo clean -p base-host --target x86_64-apple-darwin)
    bash tools/nt-answers/wicleft.sh rt "$KEAINIE_HOME/keainie-base"
)
~~~
