# 打印单格式 EMF+ 的填色（B177）

微软 [MS-EMFPLUS] 的 EmfPlusHeader 用 D 位标出双格式。[旧回放器](print.md)遇到双格式用普通 GDI 备份；单格式没有这份备份。只要一笔填色引用了画刷，或在填矩形前先平移，整个作业就无法生成 PDF。另有一处打出来才看得见的差异，要求黑白时，普通 GDI 会转灰，EMF+ 的红色仍是红色。

## 画刷、路径和位置

- 据 EmfPlusObject、EmfPlusBrush、EmfPlusPath 和 EmfPlusPathPointType，[单格式回放](../../base/crates/host/src/cocoa/pdf-plus.inc)在同一张图的各条注释间保留 64 个位置，重新定义同一编号时替换旧对象。路径读整数或浮点点列，再读类型表。每段三次曲线收两个控制点和一个终点。只保存世界坐标，绘制时才变换。
- 据 EmfPlusFillRects、EmfPlusFillEllipse、EmfPlusFillPolygon 和 EmfPlusFillPath，S 位区分就地 ARGB 和画刷编号。多边形还可用 EmfPlusPointR 的有符号 Integer7。实色画刷保留透明度，黑白页按原 GDI 的灰度公式换算。单格式 Clear 沿用整页清屏，不乘世界变换。
- 据 Transform Record Types、EmfPlusSave、EmfPlusRestore，先按 A 位决定矩阵相乘的次序，再按显式像素页面比例缩放。按编号恢复时，一并撤销其后的保存，保留新建、替换的对象。双格式只取 GDI 的一份。
- 据 Apple Quartz 2D Programming Guide 的 Paths 和 Graphics States，当前路径不随图形状态保存。若 GDI 正在录路径，画多边形或填路径前先复制出来，恢复坐标后再接回。局部光栅的底图也走这套回放，颜色可以参与后续异或。
- [位图取样](../../base/crates/host/src/cocoa/pdf-bitmap.inc)另修一处同卷实测的问题。按 [MS-EMF] 来源宽高有符号，现有的负宽题触发 UBSan，报 `-2 is outside the range of representable values of type 'unsigned long'`。改成转 size_t 前先判正数和上限，负宽仍拒绝。

## 2026-12-29 只在内存里验

[print-emf.m](../../base/tests/print-emf.m) 手写 EMR_COMMENT 和假脱机记录，由 CGPDFDocument 把生成的 PDF 画回 600 DPI 的 300×300 白底。arm64、x86_64 分别包含 59d9f8622 的 pdf.m 和新版。旧版 123 项保留，新增 34 张正常页和 20 张应拒绝的页。两个架构各自的改前输出、改后输出分别用 cmp 核过。

~~~text
改前
plus rotate bytes=0
plus XOR overlap bytes=0
first=0,0 want=4c4c4c got=ff0000 bad=90000 plus gray 100,100 rgb=255,0,0 FAIL
checks=177 errors=34
改后
bad=0 plus rotate 100,100 rgb=255,255,255 ok
bad=0 plus XOR overlap 100,100 rgb=0,255,255 ok
bad=0 plus gray 100,100 rgb=76,76,76 ok
checks=177 errors=0
~~~

33 张原来没有输出，1 张颜色错。31 张逐点核对，每通道容差 20，各架构共 279 万点；另 3 张取样看椭圆中心和弯曲边界两侧。24 张组合页覆盖三种图形、两种坐标、两种画刷来源和两种乘法次序。另验跨层恢复、旋转后复用、同条注释多笔、相对坐标、外层路径和局部回贴。异常题包括错号、错类型、下一张图引用旧对象、曲线缺点、截短矩阵、非数和分段对象。均不交页。

arm64 加 `-fsanitize=address,undefined` 且 `UBSAN_OPTIONS=halt_on_error=1` 复跑通过，输出与普通版相同。[离线 Direct2D](../../base/tests/print2d.sh) 实测节选如下。

~~~text
jobs=9 pages=20 empty=80520114 cancel=8007003f callback_cancel=2 bad_ticket=2 short_write=1 second_page_error=1
roundtrip=48 capabilities=5 bad_root=rejected fixed=9,2,3,2,1
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
~~~

## 范围和复测

只做像素单位下的实色填充。路径按奇偶填充，另问[缺省单位和非零环绕的真机记录](questions-for-windows.md#self-b-065b177)。本轮未接分段对象、路径类型游程、Integer15、描边、渐变、文字或 EMF+ 专用裁剪。后续已接[实色笔描边](print-stroke.md)和[裁剪与区域填色](print-area.md)。为限制 Quartz 的内存使用，单条路径最多一百万点，图形状态栈最多 128 层。双格式仍依赖 GDI 备份。没接打印机，没用显卡。

在仓库根复测内存页和打印单测。带有 wine/src 的夜跑树还可运行最后一行。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/plus.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home"
    mkdir "$KEAINIE_HOME"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" >"$work/$a"
        tail -1 "$work/$a"
    done
    cmp "$work/arm64" "$work/x86_64"
    for a in aarch64 x86_64; do
        (cd base && cargo test -j 3 -p base-host --lib --target "$a-apple-darwin" -- print:: quiet_guest_streams --include-ignored --test-threads=1 --nocapture)
    done
    bash base/tests/print2d.sh "$PWD/wine/src"
)
~~~

## 底座的虚拟 PDF

编本树的 base-host，配 rt，在新建的临时家里只用测试设备。受目录大小限制，先把本次编出的可执行文件、宿主和五个 .so 取到工作夹，再用 cargo clean -p base-host 清 x86_64 编译缓存。用 SMALL_JOBS=1、SMALL_COUNT=1 跑 tools/nt-answers/small.sh 的 print.c，14 份共 5720 行相符，每份都是原门槛。按 64/32 位列出各组实得行数。

| 默认 | reuse | fresh | trace | abort-only | idle-only | rle-first |
| --- | --- | --- | --- | --- | --- | --- |
| 268/266 | 508/506 | 453/452 | 461/514 | 382/380 | 380/378 | 387/385 |

[预览](../../base/tests/print-preview.sh)还核对通知、矢量页和整页图。最后两行在两个位数下各出现一次。

~~~text
x86_64 matched=108 status=30
i686 matched=108 status=30
pdf_bytes=325952 pages=500 errors=0
pdf_bytes=13289506 pages=1 errors=0
~~~

[路径题](../../tools/nt-answers/gdipprintpath.c)只经过 GDI+ 的内存图，不经过假脱机转换。底座两位数各四组，输出 cmp 一致。没指定单位时 unit=1，没有 4030；显式指定时 unit=2，有 4030。两种环绕模式下的路径记录都相同，均为 `ring=ff0080ff center=00000000`。这是底座现状，尚无真 Windows 答卷。

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，预览通知题另有 `Failed to set Metal cache path, fallback to system default`。只验了同进程。沙盒外在有显卡和 rt 的干净夜跑树复跑下面这段。核 print.c 每项得分不低于第三列、print2d.c 各 163 行，再看预览。全程用虚拟设备。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-plus.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    bash night-tools/small.sh print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$PWD/rt"
)
~~~
