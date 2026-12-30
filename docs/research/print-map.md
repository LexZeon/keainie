# 普通 EMF 打印的窗口、视口和比例（B177）

微软 [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/) 的 EMR_SCALEVIEWPORTEXTEX、EMR_SCALEWINDOWEXTEX 分别缩放视口和窗口。原[打印转换器](../../base/crates/host/src/cocoa/pdf.m)遇到任一条就放弃整份 PDF。另有两种错图，固定单位下本该忽略的范围被用了，要求等比的圆也可能变成椭圆。[先前的打印研究](print.md)留有映射与裁剪交错的缺口。

## 用哪一份范围

- 据 [SetMapMode](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-setmapmode)、[SetWindowExtEx](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-setwindowextex) 和 [Window/dc_map_1～8](../../tools/nt-answers/window/windows-2025.tsv)，每页从 MM_TEXT 开始。前六种固定模式仍可改原点，设置范围和缩放范围都无效。保存 DC 时连模式一起存，恢复后再缩放也按恢复的模式做。
- 依据 [ScaleViewportExtEx](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-scaleviewportextex)、[ScaleWindowExtEx](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-scalewindowextex) 和[出题顺序](../../tools/nt-answers/w_dcs.h)，先用 64 位乘，再做有符号整数除法。窗口 300×200、视口 100×−150，等比模式先收成 100×−67。窗口乘 3/2 和 5/4，视口乘 2/3 和 7/2，最终窗口 450×250。等比视口为 66×−37，自由比例为 66×−525。两组都直接来自真机的 scaled 一栏。
- 等比模式从低精度公制开始，自由比例沿用先前的范围。只改一端的图需要设备实际范围。沿用 [Page::cap](../../base/crates/host/src/print/device.rs) 的设备宽高，两侧边界分别取整后相减。按本页 DPI 算初始逻辑单位。等比修正和[三角渐变](../../base/crates/host/src/cocoa/pdf-triangle.inc)共用 [xform](../../base/crates/nt/src/xform.rs) 的取整规则。原有的世界变换、剪区、局部异或重画仍走同一个记录入口。
- 局部限制沿用现有矩阵检查。可变模式的零范围、零分子或分母、算完不足一格或超出有符号 32 位的先不交页。后两项与 Rust 直接画时保底取一或钳位的处理不同，等[真机题](questions-for-windows.md#self-b-076b177)。未核实有虚拟设备尺寸覆盖的打印 DC、极小纸张、等比连续缩放中间的取整时机，也未比真实文档。

## 2026-12-29 离屏实测

[print-emf.m](../../base/tests/print-emf.m) 手写记录，改前取 655adb64b 的 pdf.m 和同目录 pdf*.inc，只改测试的包含路径。原卷 1896 项全过。终卷改前改后分别在 arm64 和 x86_64 上跑，按架构比较标准输出，两次 cmp 都一致。

~~~text
改前
map windows 7/1 bytes=0
first=5,83 want=ffffff got=ff0000 bad=8300 map windows 7/0 100,100 rgb=255,0,0 FAIL
map pages samples=360000 bad=107640
checks=2217 errors=289
首版
map pages samples=360000 bad=2515
改后
bad=0 map windows 7/1 100,100 rgb=255,255,255 ok
bad=0 map restore XOR 100,100 rgb=0,0,0 ok
map pages samples=360000 bad=0
checks=2217 errors=0
~~~

- 新增 294 张有效单页。其中 279 张原来没有输出，7 张位置或大小错，8 张保持通过。按 600 DPI 读回每页 300×300 点，每通道容差 20。256 张交叉测两种模式、四个范围的正负、长短边、乘除哪一端、世界变换和裁剪。另有 26 张拒绝页，其中非法模式 0、9 原来被接受。
- 另一个作业共四页，前三页分别为 300、600、1200 DPI，每边留约 0.47 个设备点。末页回到默认比例。统一按 600 DPI 读回并扣除纸边，RGB 逐点相等。首版直接取整可打印宽高，少了一点，改为两头各自取整。首版此项只跑 arm64。
- arm64 开 ASan 和 UBSan，终卷输出不变，另跑 --mesh-letter 得到 `triangle letter samples=20480 bad=0`。离线 Direct2D 得到 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。根和底座格式、底座两架构全目标 Clippy 禁警告通过。base-nt 的 xform、blend、region 每架构 `31 passed; 0 failed`。
- 旧测试目录已接近 2 GiB。初编宿主后实测 2408176 KiB，自动审批拒绝删除本线旧测试家，已清本轮 Cargo 产物。余量内用临时小工作区单编 print.rs 的 Job、options、finish、render_pdf、blank、converted 和五个 review 测试，连入本树 device.rs、语言模块、print.m、pdf.m。保存文件用报错替身，未走这条路径。每架构 8 项打印通过，含 512 页和 2048 方图。
- 临时工作区另测两种模式各 8192 组、每组 12 步，种子 0x03342026，轮换改窗口、改视口、缩放视口、缩放窗口。逐步与 Rust Page::isotropic、scaled 对照，两架构都得到 `maps=196089 zero=519`，前者全部相符，后者结果为零，跳过比较。这是本树两处计算的一致性检查。连前八项各 `9 passed; 0 failed`。真机补题已用两种位数的 MinGW-w64 编过，未运行。

## 沙盒外复测

在有 rt、night-tools、wine/src 且有足够空间的干净夜跑树根运行。虚拟打印、预览、整套宿主打印测试和显卡卷留待这一步。另用真实比例图核对打印预览。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-map.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" > "$work/$a.log"
        tail -1 "$work/$a.log"
    done
    cmp "$work/arm64.log" "$work/x86_64.log"
    for a in x86_64 aarch64; do
        (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-host --lib print:: -- --include-ignored --test-threads=1)
        (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-nt --lib -- blend:: region:: xform:: --test-threads=1)
    done
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
