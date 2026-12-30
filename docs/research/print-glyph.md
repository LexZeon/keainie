# 普通 EMF 打印里的字形号（B177）

程序已经排好一行字时，可以把字形号直接交给 [ExtTextOutW](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-exttextoutw)。[打印回放器](../../base/crates/host/src/cocoa/pdf.m)原先要求每个字形都附带位移，没有就放弃整页。给了位移又一律从参考点沿基线画，漏了对齐、字格底色、下划线、删除线和收笔。一个右对齐的金额可以整串跑到指定栏右边。

## 依据和处理

- 据微软 [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/) 的 EmrText、EMR_EXTTEXTOUTW 和 EMR_POLYTEXTOUTW，字形号是一列 WORD，表的偏移相对整条记录。原有检查先核对计数、两张表的下界和剩余字节。ETO_PDY 一项由两个有符号位移组成，先放当前字再走向下一个。横向总宽含末项。字形号已经选好，不再按字符塑形或分配空格字距。
- [gdipic_*_glyph_* 真机卷](../../tools/nt-answers/glyphs/gdipic.windows-2025.tsv)有不给字距直接画字形的例子。无表时用 Apple CTFontGetAdvancesForGlyphs 每批取至多 256 个水平推进量，用 CTFontDrawGlyphs 按点画。字形号超过本机所选字体的范围、相对起点累计位移超过十亿或分配失败就不交页。这是防止交出缺字页和异常坐标的本地处理。替代字体同号不一定同形，纯字形号不保证可检索。
- 据微软 [SetTextAlign](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-settextalign)、SetBkMode、LOGFONTW 和 [Window/text_out_align、text_out_ext、text_extra、tn_place_*](../../tools/nt-answers/window/windows-2025.tsv)，原文和字形都按整串宽、基线上下高度摆字格。普通未缩放的水平串居中时，109 点宽从参考点左方 55 点开始。右对齐带 TA_UPDATECP 要沿基线倒退，真机 8 点宽从 60 回到 52。原文原先往前走，字形号原先不动。多段共用当前位置，裁剪只管本段，SaveDC 和 RestoreDC 照旧保存和恢复位置。
- 仍沿用 PDF 原来的字体选择、Core Text 度量、线宽比例和整行底色。没有按 Windows 像素重新标定。居中且更新位置时，原文仍按原来的宽度往前走，字形号仍不动。末项纵移对位置的影响、逐字错行时底色范围和录制器是否补字距表，留给[真机题](questions-for-windows.md#self-b-080b177)。没有据手写记录推断 Windows 会怎样录制。

## 2026-12-29 离屏实测

[print-emf.m](../../base/tests/print-emf.m) 自写假脱机输入，内存中转成 PDF，再用 CGPDFDocument 按 600 DPI 画到 300×300 白纸。原树 bef59fa45 双架构各 3068 项全过。改前用终卷包含留存的原版 pdf.m 与同目录 pdf*.inc，改后直接用工作树。两次都用 cmp 比过 arm64 与 x86_64 的输出。节选如下。

~~~text
改前
glyph align=0 mode=0 style=0 bytes=0
bad=4024 glyph align=2 mode=1 style=0 0,0 rgb=255,255,255 FAIL
glyph cp ids=0 angle=0 right=1 42,175 rgb=255,255,255 FAIL
glyph odd 95,156 rgb=255,255,255 FAIL
glyph replay 160,120 rgb=0,255,255 FAIL
checks=3470 errors=224
改后
bad=0 glyph align=0 mode=0 style=0 0,0 rgb=255,255,255 ok
bad=0 glyph align=2 mode=1 style=0 0,0 rgb=255,255,255 ok
glyph cp ids=0 angle=0 right=1 42,175 rgb=0,0,255 ok
glyph odd 95,156 rgb=255,0,0 ok
glyph replay 160,120 rgb=0,0,0 ok
checks=3470 errors=0
~~~

- 新增 402 项。392 张有效页中，62 张原先没有输出，159 张输出的内容不对。10 张坏输入原先接受 3 张。各架构改后全部通过。
- 162 对原文与字形页，使用同一本机字体，现场从 HIH 查字形号。九种对齐、三种字距表和六种画法，含旋转、剪框、灰度、透明底和装饰线。每通道容差 20。原来能成对比较的 108 对有 292167 个不同点，改后 162 对均为零。另用空格单独核对 36 种方向和字格，落笔后拉线量当前位置，检查奇数宽、两段裁剪、跨批次长串、负横移和异或重画。初版多段题的右侧取样误落在剪框内，已移到框外再测两版。
- arm64 的 ASan、UBSan 终卷与普通卷输出相同。离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。两工作区格式、底座两架构全目标 Clippy 禁警告、复测段 ShellCheck 通过。宿主 print:: 含忽略项两架构各 27 项全过。真机补题两种位数以 -Wall -Wextra -Werror 编过，未运行。未接实际打印队列或显卡。

## 沙盒外复测

在有 rt、wine/src 和空 target-cx 的夜跑树根执行。另拿有字形号的报表核对字形、金额栏和下一行位置。真机内存 DC 和 EMF 对照的命令见[问题](questions-for-windows.md#self-b-080b177)。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-glyph.XXXXXXXX")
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
    done
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh glyphs/gdipic.c print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
