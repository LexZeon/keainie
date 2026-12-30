# 打印单格式 EMF+ 的扇形和圆弧（B177）

据微软 [EmfPlusHeader](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/fa7c00e7-ef14-4070-b12a-cb047d964ebe)，单格式没有完整的 GDI 备份。原先遇到一块饼图或一条弧就放弃整份 PDF。这次 [回放器](../../base/crates/host/src/cocoa/pdf-plus.inc) 接了三种记录，原来出不了图的 244 张内存页在两个架构上都出了图。

## 从角度到路径

- [EmfPlusFillPie](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/59c3a6cc-1ab5-436c-b39a-b341779af88f) 从数据头读颜色或画刷号，[EmfPlusDrawPie](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/bd93aa68-e96f-42f1-8aea-390920f327fd) 和 [EmfPlusDrawArc](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/71cc1d60-c2e9-4554-b26e-4e982004dddb) 从标志低字节选笔。按 C 位区分短整数框和浮点框。起角按 360 度取余，扫角限在正负一圈内，正值顺时针。
- [Graphics.DrawPie](https://learn.microsoft.com/dotnet/api/system.drawing.graphics.drawpie) 用两条射线与椭圆的交点确定弧端。半轴长不等时，直接拿射线角在单位圆上画再拉伸会跑偏。把射线先按两轴逆缩放，叉积和点积一起求夹角，超过半圈取另一段。恰好半圈或整圈则直接用给定方向。
- 据 Apple [CGMutablePath.addRelativeArc](https://developer.apple.com/documentation/coregraphics/cgmutablepath/addrelativearc%28center%3Aradius%3Astartangle%3Adelta%3Atransform%3A%29)，椭圆矩阵只作用于路径。扇形从中心起笔并闭合，整圈填色省掉两条重合的边。笔宽、线帽、渐变、纹理、世界变换、裁剪和 GDI 外层路径沿用已有的处理。
- 只接显式像素页面、正宽高和有限坐标。零扫角、整圈扇形描边、虚线扇形描边仍拒绝。等[真机题](questions-for-windows.md#self-b-071b177)确认重合半径和虚线起点。分段图片的长度字段顺序也一起问了。双格式仍用普通 GDI。

## 2026-12-29 内存页

在本机按[内存页复测第一段](print-plus.md#范围和复测)编 [print-emf.m](../../base/tests/print-emf.m)。改前用 git show 从 9328e736d 取 pdf.m 和同目录 pdf*.inc，测试文件只替换包含路径。改前、改后分别用 cmp 核两架构输出。初稿一次编译因灰度图参数的枚举类型不同未过，显式转成 CGBitmapInfo 后初卷各 1249 项，174 项失败降到零。再加半圈、虚线、极短弧和边界拒绝。终卷节选如下。

~~~text
改前
pie 4010/2/1/3 bytes=0
pie gradient bytes=0
pie XOR bytes=0
checks=1324 errors=244
改后
bad=0 pie 4010/2/1/3 0,0 rgb=255,255,255 ok
bad=0 pie 4011/4/2/4 0,0 rgb=255,255,255 ok
bad=0 pie 4012/4/2/11 0,0 rgb=255,255,255 ok
pie gradient 190,175 rgb=67,0,189 ok
pie texture 250,150 rgb=255,0,0 ok
pie XOR 100,100 rgb=0,127,127 ok
checks=1324 errors=0
~~~

- 原卷 1060 项。新增 204 页按两种坐标、三种变换分别画 12 种填色、10 种扇形描边、12 种弧。含负角、跨零、正反向、非整角、镜像、错切、半透明、灰度和裁剪。用 CGPDFDocument 在 600 DPI 的 300×300 白底回读。参照图每隔至多四分之一度用椭圆方程求射线交点，连成折线。略过灰度蒙版中非纯色或与邻点不同的点，每页略过不超过 9000 点，内侧至少 100 点，各通道容差 20。没有验证边界抗锯齿与 Windows 一致。
- 另 32 页按弧长抽查正反向虚线，2 页查 0.01 度短弧没绕成整圈，6 页抽查渐变、纹理、外层路径和局部异或。以上共 244 页原来都没有输出。另 1 页逐点查双格式备份，19 页查拒绝错长、非数、越界、缺笔、错类型和未接形式，前后结果不变。
- arm64 加 -fsanitize=address,undefined 和 UBSAN_OPTIONS=halt_on_error=1，输出与普通版相同。底座打印单测串行，两架构各 21 passed、0 failed。离线 Direct2D 结果如下。

~~~text
jobs=9 pages=20 empty=80520114 cancel=8007003f callback_cancel=2 bad_ticket=2 short_write=1 second_page_error=1
roundtrip=48 capabilities=5 bad_root=rejected fixed=9,2,3,2,1
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
~~~

## 底座虚拟打印和 GDI+ 题

用本树 x86_64 的 keainie-base、宿主和五个 .so，配 rt。为控制空间，取出后用 cargo clean -p base-host 清编译缓存。用 SMALL_COUNT=1、SMALL_JOBS=1 单跑 print.c，14 份各达原门槛，共 5720 行。依次为默认、reuse、fresh、trace、abort-only、idle-only、rle-first，64/32 位各 268/266、508/506、453/452、461/514、382/380、380/378、387/385。预览的两种位数都核到下面两种页。

~~~text
x86_64 matched=108 status=30
i686 matched=108 status=30
pdf_bytes=325952 pages=500 errors=0
pdf_bytes=13289506 pages=1 errors=0
~~~

[gdipprintpie.c](../../tools/nt-answers/gdipprintpie.c) 只查 GDI+ 录制和回放，不经 PDF。两种位数 cmp 相同。底座画 90 度实线扇形时录的是 4015 路径，直接画有 441 个非零点，回放有 443 个。36 组里共 14 组墨点数不同。另用枚举接口把 4012 换成布局相同的 4011，12 次均答 play=4011 status=0。512×512 大图只记了一条对象记录，未见分段。

~~~text
comment=3 offset=120 type=4015 flags=0001 size=16 words= 00000004 00000000
comment=3 offset=0 type=4008 flags=0500 size=901372 words= 000dc0f0 dbc01002 00000001 00000000
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，预览另报 Failed to set Metal cache path, fallback to system default。只验同进程。没测实际文档、真 Windows、显卡或打印机。在有 rt、wine/src 和足够空间的干净夜跑树根复跑下面一段，仍只用虚拟设备。查 print.c 不低于原门槛、print2d.c 各 163 行。真 Windows 按[问题](questions-for-windows.md#self-b-071b177)另验。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/pie.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    bash night-tools/small.sh print.c print2d.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipprintpie.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        (cd "$work" && timeout --foreground 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe") > "$work/$a.txt"
        cat "$work/$a.txt"
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
)
~~~
