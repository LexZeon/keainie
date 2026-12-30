# 普通 EMF 打印的位图镜像和缩小（B177）

微软 [StretchBlt](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-stretchblt) 和 [StretchDIBits](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-stretchdibits) 允许用正负宽高指定镜像。旧打印回放拒绝负源宽高，一处镜像就可能让整份 PDF 失败。只反转目标时有的图错一格，有的没翻。另一个问题是没读缩小方式，黑线或白线可能消失。

## 依据和实现

- 据 [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/) 的 EMR_STRETCHBLT、EMR_STRETCHDIBITS 和 [Window/stretch_mirror、stretch_tall、stretch_dibits、stretch_rop](../../tools/nt-answers/window/windows-2025.tsv)，[位图回放](../../base/crates/host/src/cocoa/pdf-bitmap.inc)把每轴的起点和长度放到 64 位整数里。单边反向包含起点，双边反向都平移到左端。DIB 两种存储顺序都从下边量来源的 y。先按比例裁去来源越界的部分和目标同侧，再翻余下的图。来源全在图外就不画。单边 65536 和总共 3200 万点的本地限制仍在裁前检查。
- 据 [SetStretchBltMode](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-setstretchbltmode)、EMR_SETSTRETCHBLTMODE、Window/stretch_mode 和 dc_fresh，[图形状态](../../base/crates/host/src/cocoa/pdf.m)默认 BLACKONWHITE，随 SaveDC 和 RestoreDC 保存、恢复。只接协议中的 1～4，非法记录整页拒绝。内存 DC 对非法模式的返回值见 stretch_mode_bad，不用来推断损坏文件能否回放。
- 据 Window/stretch_pick、stretch_combine_1、_2、stretch_shrink、stretch_halftone 和 sc_draw_half，按设备上的目标尺寸合点。8 变 3 取第 1、4、6 点，BLACKONWHITE 和 WHITEONBLACK 把上组之后到选中点一起按位与、或。StretchBlt 只少一点时去尾，StretchDIBits 仍取中点。整倍 HALFTONE 按通道累加取平均。先缩小再参与光栅运算。一个方向放大时，临时图在那个方向只留来源大小。
- 预合点只接轴对齐、正比例、起点和大小都在设备整数格上的目标。斜放、非整格、非整倍半色调仍走原贴图取样。未接任意来源变换。没有改透明贴图、带掩码的贴图、分段扫描或 EMF+。[真机补题](questions-for-windows.md#self-b-078b177)待核录制时的改写、反向越界和非整倍半色调。

## 离屏实测（2026-12-29）

[print-emf.m](../../base/tests/print-emf.m) 手写记录，内存生成 PDF，按 600 DPI 画回。旧版用 802b8e1c0 的 pdf.m 和同目录 pdf*.inc。原卷两架构各 2515 项全过。终卷加 242 项，原来拒绝负宽度的一项改查裁后只画右半。前后各自 cmp 两架构的输出，相同。节选如下。

~~~text
改前
first=99,100 want=ffffff got=d3d975 bad=28 mirror 77 up=0 xor=0 sign=1 100,100 rgb=138,198,20 FAIL
mirror 81 up=1 xor=1 sign=12 bytes=0
first=100,100 want=000000 got=333d48 bad=16 shrink 77 mode=1 xor=0 sign=0 100,100 rgb=51,61,72 FAIL
unknown stretch mode bytes=834
checks=2757 errors=228
改后
bad=0 mirror 77 up=0 xor=0 sign=1 100,100 rgb=211,217,117 ok
bad=0 mirror 81 up=1 xor=1 sign=12 100,100 rgb=155,35,159 ok
bad=0 shrink 77 mode=1 xor=0 sign=0 100,100 rgb=0,0,0 ok
unknown stretch mode bytes=0
checks=2757 errors=0
~~~

- 每架构 241 页逐点检查 300×300，每通道容差 20。114 页恢复出图。原本出图的 127 页中 113 页有误，错点 2335 → 0。另两项拒绝题是 INT_MIN 来源宽度和非法模式。arm64 终卷 ASan、UBSan 通过。再单独用种子 0x03342026 改来源和目标各轴起点与长度，含 INT_MIN 和 INT_MAX，输出 `mutated=4096 accepted=3509 rejected=587`。变异只查稳定性。
- 临时 Cargo 工作区引入本树 [stretch.rs](../../base/crates/nt/src/stretch.rs)、paint、gdi、region 等，window 只取 Near 和常量。两架构各 `154 passed; 0 failed`，含一项随机对照。种子 0x03342026，20 万组有符号坐标和长度，排除零长度后用 Mapping 比裁出的两框和翻转。再比 1 万组不放大的图，半色调只比整倍，直接核 RGB 三通道。两架构同为 `spans=200000 visible=108768 groups=10000 pixels=695533`。
- 另单编 print.rs 的 Job、options、finish、render_pdf、blank、converted 和五项 review，连 device.rs、语言模块、print.m、pdf.m。文件保存用报错替身，未调用。临时目录第一次缺 locales，补齐后两架构各 `13 passed; 0 failed`，含打印 8、语言 5。离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。两工作区格式、底座双架构全目标 Clippy 禁警告通过。旧目录占用接近上限，未完整构建宿主、运行预览或显卡卷。

## 沙盒外复测

在有 rt、night-tools、wine/src 和空 target-cx 的夜跑树根执行。另用真实文档核有镜像截图、缩小黑白线稿和局部异或的页面。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-stretch.XXXXXXXX")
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
        (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-nt --lib stretch:: -- --test-threads=1)
    done
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
