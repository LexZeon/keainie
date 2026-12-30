# 单格式 EMF+ 打印里的无参数图形容器（B177）

按微软 [State Record Types](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/d1c1d94c-767b-4e3a-add0-5fb954070f3b)，4028 开始无参数容器，4029 结束容器。单格式图没有完整的 GDI 备份。旧版即使只在两条记录中间填一个矩形，也交不出 PDF。此次在 arm64、x86_64 上，原先没出图的 228 张手写页都生成了 PDF。

## 内层能改什么

- 据 [Nested Graphics Containers](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-nested-graphics-containers-use)，画点先用内层的世界变换，再用外层的变换。各层裁剪取交集。[回放器](../../base/crates/host/src/cocoa/pdf-plus.inc)在进入时存好父层合成矩阵和纸面裁剪，本层从单位矩阵和无限区域开始。[计算坐标](../../base/crates/host/src/cocoa/pdf-plus-clip.inc)时接上父层。设置、重置和后乘只动本层。画图前把外层和本层裁剪分别交给 Quartz，保住普通 GDI 正在构造的路径。
- 据 [Graphics::Save](https://learn.microsoft.com/windows/win32/api/gdiplusgraphics/nf-gdiplusgraphics-graphics-save) 和 [Graphics::BeginContainer](https://learn.microsoft.com/windows/win32/api/gdiplusgraphics/nf-gdiplusgraphics-graphics-begincontainer-r3)，保存与容器共用一个栈，按类型和编号找回状态，同时丢弃上面的层，保留对象表。单格式四种已接状态记录都核对整条长度和四字节载荷。未关闭的容器不交页。
- 只接已指定像素且页面比例为一的图。世界变换仍可缩放。容器内清屏、改页面比例、带矩形的 4027 暂不接。沿用 128 层上限和每页 65535 次裁剪变化上限，进入容器合并裁剪也计一次。组合后的世界矩阵同样检查大小和行列式。双格式仍取普通 GDI。

## 2026-12-29 内存页实测

用 [print-emf.m](../../base/tests/print-emf.m) 手写 EMR_COMMENT。按[内存页命令](print-plus.md#范围和复测)编译。初卷两架构各 1554 项，213 项失败降到零。终卷增加 15 张图和 3 个拒绝条件。改前用 git show 取 f61899d09 的 pdf.m 和同目录 pdf*.inc，测试只换包含路径。改前、改后的两架构输出分别 cmp 一致。arm64 另加 -fsanitize=address,undefined 和 UBSAN_OPTIONS=halt_on_error=1，输出和改后相同。

~~~text
改前
container clip 0/0/0/0 bytes=0
enlarge container 7/4 bytes=0
container GDI path bytes=0
checks=1572 errors=228
改后
bad=0 container clip 0/0/0/0 100,100 rgb=255,255,255 ok
bad=0 enlarge container 7/4 100,100 rgb=0,0,255 ok
bad=0 container GDI path 100,100 rgb=255,0,0 ok
bad=0 container XOR 100,100 rgb=255,0,255 ok
checks=1572 errors=0
~~~

原卷 1324 项。新增 229 张有效页都用 CGPDFDocument 在 600 DPI 的 300×300 白底上逐点读回，每通道容差 20。按坐标和布尔运算算期望颜色，未与真 Windows 逐像素比较。

| 页数 | 检查内容 |
|---:|---|
| 162 | 父层普通、反选、空，子层普通、反选、重置，孙层六种合并，三种退栈方式。分色带核 Save 和容器的区别 |
| 48 | 平移、旋转、镜像、缩放下重置、替换、前乘和后乘。矩形、多边形、带孔路径及跨层换画刷 |
| 15 | 旋转后裁剪，内层再放大、裁剪。五种目标写法各画 RGB、半透明和 PNG。纸面选区交集为 [70,168) × [80,190) |
| 3 | 外层 GDI 路径、局部异或底图、128 层平移 |
| 1 | 双格式只画备份，改前也通过 |

另 19 页前后均不交付，含错长、错号、错类型、重复弹栈、超过深度、组合矩阵过大及未接的画法。

## 手写记录和底座 GDI+ 回放

[EmfPlusBeginContainer](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/9d8d1b89-349e-42da-aa74-8a68a3401601) 描述的方向和 [Graphics::BeginContainer](https://learn.microsoft.com/windows/win32/api/gdiplusgraphics/nf-gdiplusgraphics-graphics-begincontainer%28constrectf__constrectf__unit%29) 相反。[手写题](../../tools/nt-answers/gdipprintcontainer.c)固定记录内的矩形顺序，不经 GDI+ 录制，分别逐条回放和整图绘制。两种位数输出 cmp 相同。以下测的是现有 GDI+，不经过本次改动的 PDF 回放。

~~~text
kind=0 pass=0 status=0 states=2 play=0 ink=256 box=56,48,72,64
kind=1 pass=0 status=0 states=2 play=0 ink=32 box=46,42,50,50
kind=2 pass=0 status=0 states=2 play=0 ink=12 box=42,38,44,44
kind=3 pass=0 status=0 states=2 play=0 ink=64 box=46,42,54,50
kind=4 pass=0 status=0 states=2 play=0 ink=48 box=48,42,54,50
kind=5 pass=0 status=0 states=2 play=0 ink=128 box=92,84,100,100
~~~

kind=0 底座按第二框映到第一框。kind=2 重置变换后左边从 46 变到 42，3、4 重置或替换裁剪后越过了父层的右边界 50。两种入口的墨点数和外框相同。记在 B236，等[真机答卷](questions-for-windows.md#self-b-072b177)。未改 GDI+ 库。

## 虚拟打印复测

用本树 x86_64 宿主及五个 .so 配 rt。取出产物后用 cargo clean -p base-host 控制空间。底座 print:: 和 quiet_guest_streams 串行，两架构各 22 passed、0 failed。离线 Direct2D 和虚拟预览节选如下。500 页矢量和单页图的结果两种位数相同。

~~~text
jobs=9 pages=20 empty=80520114 cancel=8007003f callback_cancel=2 bad_ticket=2 short_write=1 second_page_error=1
roundtrip=48 capabilities=5 bad_root=rejected fixed=9,2,3,2,1
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
x86_64 matched=108 status=30
i686 matched=108 status=30
pdf_bytes=325952 pages=500 errors=0
pdf_bytes=13289506 pages=1 errors=0
~~~

SMALL_JOBS=1 SMALL_COUNT=1 单跑 print.c，14 份合计 5720 行，各自等于门槛。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，预览另报 Failed to set Metal cache path。未验跨进程、显卡、实际文档或打印机。以下在有 rt、wine/src 的干净夜跑树根复跑，仍用虚拟设备。另查 print2d.c 两卷是否各 163 行。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/container.XXXXXXXX")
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
    bash night-tools/small.sh print.c print2d.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipprintcontainer.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        (cd "$work" && timeout --foreground 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe") > "$work/$a.txt"
        cat "$work/$a.txt"
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
)
~~~
