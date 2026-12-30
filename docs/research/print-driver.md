# 单格式 EMF+ 打印逐字定位的文字（B177）

微软 [Graphics::DrawDriverString](https://learn.microsoft.com/windows/win32/api/gdiplusgraphics/nf-gdiplusgraphics-graphics-drawdriverstring) 让排好字的程序直接给每个字形指定位置。此前[整段排版](print-label.md)已能打印，但单格式图元文件里只要有一笔这样的文字，[PDF 转换器](../../base/crates/host/src/cocoa/pdf-plus.inc)就会放弃整份作业。双格式仍用普通 GDI 备份。

## 取字和位置

- 按 [MS-EMFPLUS](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/) 的 EmfPlusDrawDriverString，4036 的低八位是字体号。画刷可用记录里的 ARGB 或实色对象。画刷字段之后依次是选项、是否带矩阵、个数、每个两字节的字形或字符、每个八字节的浮点坐标。奇数个字后立即读坐标，只在末尾补齐。核对完整记录、正文和计数，单条沿用排版文字的 65536 项上限。
- 据微软 [DriverStringOptions](https://learn.microsoft.com/windows/win32/api/gdiplusenums/ne-gdiplusenums-driverstringoptions)，选项 0 直接取字形号，1 用所选字体的字符表。[文字转换](../../base/crates/host/src/cocoa/pdf-plus-text.inc)和 DrawString 共用字体选择。按 Apple Core Text 的 CTFontGetGlyphsForCharacters、CTFontGetGlyphCount 和 CTFontDrawGlyphs，每批最多 256 个，逐个取基线原点，不重排。世界和容器变换在外层统一做，反转字形纵轴时同时反转原点纵坐标。遇到缺映射、越界编号、非数或变换前后超出十亿的坐标，整份都不交。
- 只接显式像素页面、像素字体和横排。查表限一对一映射，拒绝小于 32 的码元和代理码元。替代字体即使有同号字形，形状也可能不同。未接单笔另带矩阵、竖排、自动推进、限制亚像素、渐变和纹理文字。相关记录和直接绘图的差别等[真机题](questions-for-windows.md#self-b-082b177)。

## 2026-12-29 离线实测

[print-emf.m](../../base/tests/print-emf.m) 的原卷 arm64 和 x86_64 各 3719 项通过。把终卷分别配 6495dbe1b 的 pdf.m、pdf*.inc 和工作树同组文件编译。改前两架构日志经 cmp 相同，改后也相同。arm64 加 -fsanitize=address,undefined 和 UBSAN_OPTIONS=halt_on_error=1，输出与改后相同。

~~~text
改前
driver m=3 n=3 t=1 k=4 bytes=0
driver 513 bytes=0
driver replay bytes=0
checks=3955 errors=168
改后
bad=0 driver m=3 n=3 t=1 k=4 0,0 rgb=255,255,255 ok
text=H rows=1 box=66,76,85,100 driver 513 0,0 rgb=255,255,255 ok
driver replay 68,90 rgb=223,64,192 ok
checks=3955 errors=0
~~~

新增 236 项，每种架构原先出不了的 168 页现在都通过。

- 40 张普通 EMF 参照页逐字单独画，每张对应四张 EMF+ 页，交叉使用字形号、字符、内联色和画刷号。三字和四字的原点故意前后交错。测原大、旋转、镜像、错切和非等比缩放，分别在彩色、灰度、有无裁剪下回读 PDF。每页 300×300 点，每通道容差 20，160 对全为 bad=0。
- 另 8 页测容器内四种样式和半透明、跨两个整批后的末字、局部异或重画、换字体号对应的对象和外层路径。双格式备份 1 页原先也过。另拒绝 27 份异常或暂未支持的输入，含第二批才出现的无效字形号。
- 用初编宿主配 rt 跑 [gdipdriver.c](../../tools/nt-answers/gdipdriver.c)，两种位数各 7 行，另用 --emf 取两张内存原页，分别经 cmp 相同。--driver 只加假脱机页头页尾，保留一条注释内的字体、绘制两条记录。两种宿主架构分别读两种位数的输出，原版都答两次 driver file bytes=0，改后如下。PDFKit 能抽出 H。格内点数与直接画到透明图的点数使用的字体和判定条件不同，不作像素相等的结论。

~~~text
Driver/0 opts=1 direct=0 draw=0 ink=548 box=66,61,170,146
Driver/1 opts=1 direct=0 draw=0 ink=640 box=66,61,170,176
ink=236,118,236,0 outside=0 driver file 0,0 rgb=255,255,255 ok
ink=236,118,236,118 outside=0 driver file 0,0 rgb=255,255,255 ok
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
~~~

前两行截到 record 字段前。最后一行是离线 Direct2D 回归。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。本轮只验证同进程。未接打印机或显卡，未运行真 Windows。

## 沙盒外复测

在有 rt、wine/src 和空 target-cx 的夜跑树根运行。预览和虚拟队列要能跨进程，print2d.c 还需要显卡。另用带逐字定位和嵌套剪区的实际报表检查字体和位置。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-driver.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    bash night-tools/small.sh glyphs/gdipic.c print.c print2d.c
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    for b in x86_64 i686; do
        "$b-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -static -O1 tools/nt-answers/gdipdriver.c -lgdiplus -lgdi32 -o "$work/$b.exe"
        (cd "$work" && "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$b.exe" --emf > "$b.hex")
    done
    cmp "$work/x86_64.hex" "$work/i686.hex"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
        "$work/check" > "$work/$a.log"
        tail -1 "$work/$a.log"
        "$work/check" --driver < "$work/i686.hex"
    done
    cmp "$work/arm64.log" "$work/x86_64.log"
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash base/tests/print-preview.sh "$base" "$KEAINIE_BASE_RT"
)
~~~
