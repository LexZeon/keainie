# GDI+ 路径渐变的颜色和混合比例（B238）

微软 [PathGradientBrush](https://learn.microsoft.com/windows/win32/api/gdiplusbrush/nl-gdiplusbrush-pathgradientbrush)
的 SetInterpolationColors 指定从边界到中心的一串颜色。SetBlend 指定各位置上中心色所占的比例。
SetBlendTriangularShape、SetBlendBellShape 则指定比例达到峰值的位置和高度。

从桩表（用 `tools/wine-checks/stubs.py` 生成）里的 GdipGetPathGradientPresetBlend 和[上一轮余项](gdipgradient.md)往下查。
正确长度的颜色表能原样取回，画出来却还是黑白渐变。下面是[题](../../tools/nt-answers/gdipstops.c)的 colors 行。
矩形左边在 x=8，中心在 x=40，每隔四点读一次。预设蓝、绿、黄、红分别在 0、1/4、3/4、1。

~~~text
旧
colors focus=0.50 status=0 n=4 ff000000 ff202020 ff404040 ff606060 ff808080 ff9f9f9f ffbfbfbf ffdfdfdf ffffffff
新
colors focus=0.50 status=0 n=4 ff0000ff ff00807f ff00ff00 ff40ff00 ff80ff00 ffbfff00 ffffff00 ffff7f00 ffff0000
~~~

## [0762](../../base/wine-patches/0762-gdiplus-path-blend.patch) 的做法

- 沿用 graphics.c 把路径和中心变换到设备、展平曲线、逐个三角形扫描的过程。点到外边所在直线的距离除以中心到同一直线的距离，得到从边界 0 到中心 1 的位置。限制在两端之间。
- 每次填充先检查表，位置须严格递增。逐点二分找相邻两项，颜色表直接在这两色之间插值，沿用同库的透明度处理。比例表先插值得到中心色比例，再混合该方向的边界色和中心色。没有增加分配、锁或回调。
- 三角形和钟形用已有设置函数生成的表。没有改表的生成、画刷复制和取回接口。默认单项表仍走普通渐变。两类表共存、位置重复或比例超出范围时仍按旧画法，等[真机题](questions-for-windows.md#self-b-054b238)再定。取回数组长度不对的桩、焦点缩放、伽马校正、图元文件录制都没改。

## 2026-12-29 离屏实测

从 ac4c36254 的夜跑树开始。留出已打前序补丁的 Wine graphics.c，原件和改后各用 make -j3 编两个位数的 gdiplus.dll，分别换入 rt。
用 patch -F 0 正反回放，各和留底逐字相同。原件和改后分别用 cmp 核对两种位数的默认卷和 --check 输出。下表为每个位数的结果。

| --check | 组数 | 比较点次 | 旧不符 | 新不符 |
| --- | ---: | ---: | ---: | ---: |
| 默认黑白 | 32 | 101104 | 0 | 0 |
| 四色 | 32 | 101104 | 101104 | 0 |
| 自定比例 | 32 | 101104 | 91152 | 0 |
| 三角形 | 160 | 505520 | 406652 | 0 |
| 钟形 | 160 | 505520 | 490824 | 0 |
| 同色变透明度 | 32 | 101104 | 101104 | 0 |
| 257 色 | 32 | 101104 | 101104 | 0 |
| 两种边界色 | 32 | 48032 | 43464 | 0 |
| 旋转三角形和曲线 | 64 | 819200 | 285095 | 0 |

~~~text
旧 total cases=576 failed=544 errors=0 guard=0
新 total cases=576 failed=0 errors=0 guard=0
~~~

- 前八项从矩形内部到四条边的相对距离取最小值，用双精度逐段算期望值，各通道容许差 1。两种边界色只验上下两条同色边所对的区域。组合偏心、平移、裁剪、复制后释放原件和分块重画。三角形和钟形各试五个峰位，按读回的比例表验绘制，未独立验证钟形表数值。
- 末项用默认渐变作参照。反转颜色或比例后复制画刷，再把原件改为常量表。先验原件的纯色，再释放原件，核对副本与默认渐变的灰度是否互补。八个角度各试有无裁剪。全部检查行尾、首尾保护行和裁剪区外。
- 两种位数的 gdipgradient、gdipenum、gdiplock、gdipeffect、gdipformat、gdiphist 各自 --check 都退出 0。gdipgradient 各 502 组通过。为控制目录大小，直接在同一测试家跑 gdipalpha 和 dcmem，按 small.sh 规则排序、计重复行，分别各对 23、71 行。
- 沙盒报跨进程放句柄 Operation not permitted，只测同进程。未实测真 Windows、实际窗口或并发修改同一画刷。上述比较只验声明的画法，不代表与真机逐点相同。

## 沙盒外复验

在有 night-tools、Wine 构建目录和 rt 的干净夜跑树根重打全部补丁，核对无跨进程限制时的结果。真 Windows 只跑[默认卷](questions-for-windows.md#self-b-054b238)。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/stops.XXXXXXXX")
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
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipstops.c -lgdiplus -lole32 -o "$work/$a-stops.exe"
        run_case "$a-stops" > "$work/$a.txt"
        run_case "$a-stops" --check > "$work/$a.check"
        cat "$work/$a.check"
        for t in gdipgradient gdipenum gdiplock gdipeffect gdipformat gdiphist; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -luser32 -lole32 -luuid -lwindowscodecs -loleaut32 -lshlwapi -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    cmp "$work/x86_64.check" "$work/i686.check"
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c dcmem.c
)
~~~
