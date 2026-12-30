# GDI 贴图途中缩窗（B195）

依据微软文档「BitBlt」「StretchBlt」「StretchDIBits」「Clipping Regions」「Ternary Raster Operations」和
[Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)的 Window/stretch_wide、stretch_tall、
stretch_rop、clip_exclude、memdc_blt、draw_alpha_image、dibdraw_tile_*。裁剪决定哪些目标点能画，取样比例、来源行距和画刷原点仍照原矩形。
沿用 ADR 0281、0282、0289。真机卷给出像素规则，缩窗插在底座哪两步之间由本地测试固定。

## 为什么一块都没画

[上次复查](gdi-shrink.md)修的是混合时按旧行宽写过头。这次复查[逐行放大](dibscale.md)，发现反过来的问题。
拿到 DC 能画的范围后，读取来源和写回之间窗口可能缩小。Enlargement::draw 要求整块放得下，右边少一列也不写。
沿普通倍率追到 Surface::brush 和 blt，也有相同要求。改前 fd823d1f5 的四组新题里，读回画布都是一片 0。

保留这些底层函数对整块和短来源的检查，在借到实际画布时处理。

- [逐行放大](../../base/crates/host/src/calls/paint/bitmap/stretch.rs)取实际交集。交集变小才重算相对原目标起点的那一段，仍按原倍率选点。先裁过奇数列的，首尾各自可能只剩半对。
- [普通光栅写回](../../base/crates/host/src/calls/paint/bitmap/table.rs)仅在本进程窗口整块画不下时补画。不要来源的按原画刷直接画交集。要来源的先核对原图长度，直接拷贝用原行距，其他操作逐行推进画刷纵坐标。仍经 edit_clipped 还原洞内的点。

## 固定次序的复现

[宿主测试](../../base/crates/host/src/calls/paint/bitmap/gdilife.rs)在进程内窗口表建 8×5 画布，取完范围后改窗口和客户区大小，最后贴图。
逐点核对原本落在 (1,1) 的 6×3 块和四周。前四组改前在 x86_64 连同旧六题答 `6 passed; 4 failed`，首改答 `10 passed; 0 failed`。后两项在修后追加。

| 题 | 查什么 |
|---|---|
| 两倍宽、上下翻 | 3×2 放到 6×3，缩到 6×5 时首行留下 4、4、5、5、6。中间一行有洞。另缩到 8×3、4×3、2×2、1×1 |
| 一倍半宽 | 4×3 放到 6×3，缩到 5×5 后三行首点仍是 1、5、9。拷贝和黑底异或各一次 |
| 原宽拷贝 | 缩到 5×3，竖带裁掉右边。剩下两行各两点，第二行仍从 0x87123406 起 |
| 画刷 | 不给来源，2×2 的图案从设备 (1,1) 取，保留两行分别从 4、2 起 |
| 原先就裁过 | 左、上各去掉一格再缩窗，首行 1、2、2、3，后两行都是 5、6、6、7 |
| 全部 256 种光栅操作 | 四种画布大小，逐项和先画完整再裁的像素、脏区对照。需要来源的另给少一个点的快照，不能画 |

逐行补画的第一版按设备坐标逐行减画刷原点。除普通原点外再试纵坐标 −2147483646，第二行开始不同，单测报
`assertion left == right failed: 01 6×6 原点 -2147483646`。第一行坐标 1 减原点已经到 2147483647，再加一会绕回负数。
现在和整块画一样，先在 3 行图案里找到起始行，再往下数。两种原点各查 256×4 组。这是底座内部两种画法的对照，未给极远原点另定 Windows 规则。

## 离屏复测

改前、改后分别编 x86_64 调试版底座，使用同一套 rt 和相同的 Windows 程序。每次新建测试家，结束就清理。
[dibscale.c](../../tools/base-bench/dibscale.c) 给 dump，彩色和单色目标各 48 张，含四种缩放模式、两种行序、孔洞、翻转和异或。
[十组窗口题](gdispeed.md#比图)用同一份 Windows 2025 的 64 位卷核对，去掉行尾回车。32 位编译在未调用的 w_more.h:629 有原有的 LONG 截断警告。

| 程序 | 改前改后小图 cmp 相同 | 窗口题 cmp 相同 | 对上真机整行 | 相关项 |
|---|---:|---:|---:|---:|
| 64 位 | 345600 字节 | 545 行，87461 字节 | 509/545 | 40/40 |
| 32 位 | 345600 字节 | 545 行，87446 字节 | 489/545 | 40/40 |

两种位数的 dump 之间也相同。沿用 [B195 的验点办法](dibscale.md)，独立按中点公式查彩色目标的前 3 种画法，每份 21600 点相同。
相关项按 stretch_dibits、al_stretchdi_、dib_to_device、stretch_wide、stretch_up_modes、stretch_tall、clip_exclude、stretch_rop、memdc_blt、dibdraw_tile_ 开头筛选。
全部 stretch_ 仍是各 10/13，有差异的仍是 stretch_mode_bad、stretch_halftone、stretch_shrink。
这些现成 C 题用来查未缩窗时有没有退步，未触发取来源途中缩窗。

## 调试版计时

为核对常用路径，64 位 dibscale.c 只把每批 24 次减到 4 次，用 x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -static 编译，链接 -lgdi32，不给 dump。
来源 960×540，内存 DC。每次启动预热一批，量五批。第一对旧、新四项中位数都上升了约 7%，再交替跑新旧、旧新、新旧。表里合计每版二十批，列每次微秒中位数和范围。校验值每批相同。

| 目标和位深 | 改前 | 改后 | 校验 |
|---|---|---|---|
| 1920×1080 彩色 | 6374.70（6123～6687） | 6406.82（6181～6749） | d024a000 |
| 1920×1080 单色 | 18822.97（18036～22795） | 18712.28（18197～19544） | acb55d34 |
| 960×1080 彩色 | 288.96（266～352） | 282.76（273～407） | 658cb000 |
| 1440×810 彩色 | 10161.81（9616～11487） | 9850.41（9721～10940） | 79f6cd00 |

四组范围都重叠，未见一致的快慢变化。没量发布版、缩窗补画本身和画布争用。

## 沙盒外复测

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只测了进程内绘制。未验桌面拖动上屏、同时改变子窗口位置或跨进程画图。
在带 rt 的仓库根复跑固定时序和离屏读回，最后一项在允许进程间通信的环境验跨进程 BitBlt。仍用无头模式。

~~~bash
(
    set -eu
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/blt-shrink.XXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    for t in x86_64-apple-darwin aarch64-apple-darwin; do
        (cd base && cargo test --offline -j 3 --target "$t" -p base-host --lib -- --test-threads=1 review_shrink all_rops_after_shrink)
    done
    (cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
    test -n "$so"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
    run_blt() (
        KEAINIE_HOME=$(mktemp -d "$work/drive.XXXXXX")
        export KEAINIE_HOME TMPDIR="$KEAINIE_HOME"
        trap 'rm -rf "${KEAINIE_HOME:?}"' EXIT
        cd "$KEAINIE_HOME"
        timeout --foreground 55 "$work/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@"
    )
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static tools/base-bench/dibscale.c -o "$work/$a.exe" -lgdi32
        run_blt "$work/$a.exe" dump > "$work/$a.dump"
        test "$(wc -c < "$work/$a.dump")" -eq 345600
    done
    cmp "$work/x86_64.dump" "$work/i686.dump"
    x86_64-w64-mingw32-gcc -O2 -static tools/nt-answers/chromium/xdraw.c -o "$work/xdraw.exe" -lgdi32 -luser32
    run_blt "$work/xdraw.exe"
)
~~~
