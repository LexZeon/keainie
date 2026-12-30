# 普通 EMF 打印的文字路径（B177）

据微软 [BeginPath](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-beginpath)、[ExtTextOutW](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-exttextoutw) 和 [Window/path_text、path_left_text 等实测](../../tools/nt-answers/window/windows-2025.tsv)，在路径里写字可以把标题变成外框，或者用字形裁出一块图案。原来的 [PDF 回放器](../../base/crates/host/src/cocoa/pdf.m) 不管路径开没开，都直接往纸上写字。后续只靠文字裁剪就没有路径可取，整个作业失败。即使还有别的图形让作业成功，字也可能是黑的，放弃路径后还留在纸上。

## 处理

- [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/) 的 ExtTextOutA/W、PolyTextOutA/W、SmallTextOut 共用[原有的排版和字形号入口](print-glyph.md)。依 Apple Core Text Programming Guide 和 CTFontCreatePathForGlyph，按 CTLine 的实际字体段每批取至多 128 个字形和位置。带字距时仍由各组合字符分段定位。传入字形号时直接使用对应字体和位置。只有路径里的字改取矢量轮廓，普通文字仍由 CTLineDraw 保留原文。
- 据 [w_path.h](../../tools/nt-answers/w_path.h) 的 text_opaque、text_opaque_rect、left_both_backs、text_lined，先记显式矩形，再记不透明字格、字形和装饰线。应用后选的画刷、笔和填充规则决定最终效果。字形、字格和装饰线一起转动，显式矩形在原逻辑坐标下。轮廓记录在纸面的设备坐标里，换视口不挪已经记好的字。text_cp 的 I 后一笔从 (13,9) 开始，在用到当前位置时才另起一段。
- text_clipped、left_text_0/1 的非空串带裁剪矩形时既不入路径也不画，不能让 Quartz 的裁剪清掉已有图形。text_fill 的空串却要即时填矩形。text_raster 和 left_raster_back 明确选 SYSTEM_FONT 后没有字格或轮廓。text_empty、path_empty、path_left_empty 区分空路径和根本没有路径，前者压平、加宽、描边都成功，取作裁剪失败并消费路径。
- 本地限制每页至多一百万个字形轮廓元素，局部重画也累计，见 [pdf-bitmap.inc](../../base/crates/host/src/cocoa/pdf-bitmap.inc)。超限、坐标异常或字形有墨迹却取不到轮廓就不交页。空格仍有推进量。字体替代和形状沿用本机结果，不能据此认定和 Windows 同像素。只有明确选入 SYSTEM_FONT 的点阵例子有答卷，其他点阵字体未逐一识别。错行时仍用原来的一整块字格，带裁剪仍沿用原来的收笔计算。混合矩形和字形时的环绕方向、错行和录制端行为等[真机题](questions-for-windows.md#self-b-081b177)。

## 2026-12-29 离屏实测

[print-emf.m](../../base/tests/print-emf.m) 用手写脱机记录在内存中出 PDF，按 600 DPI 回读 300×300 点。原树 2afc8bf1b 两架构各 3470 项全过。另留原版 pdf.m 及同目录 pdf*.inc，用同一份终卷分别编译原版和工作树。改前和改后各自的 arm64 与 x86_64 日志均经 cmp 相同。每种架构的输出节选如下。

~~~text
改前
outline angle=0 mode=0 align=0 op=1 bytes=0
first=90,90 want=ffffff got=00ff00 bad=14432 outline abort 100,100 rgb=0,255,0 FAIL
outline curve 103,109 rgb=0,0,0 FAIL
checks=3719 errors=208
改后
wrong=0 outline angle=0 mode=0 align=0 op=1 0,0 rgb=255,255,255 ok
bad=0 outline abort 100,100 rgb=255,255,255 ok
outline curve 103,109 rgb=255,0,0 ok
outline moved 200,150 rgb=0,0,255 ok
outline replay 84,110 rgb=0,0,0 ok
checks=3719 errors=0
~~~

- 新增 249 项。245 张有效页里，195 张原来没有输出，8 张放弃路径后仍留墨，5 张带孔文字和图形混画不对。另 36 张普通文字参照页和 1 张空串即时填底页前后都过。4 份异常记录均被拒绝。
- 每张参照页对 4 张轮廓页，分别给原文或字形号、填色或剪区，合计 144 张。四个方向、三种对齐和三种位移表。对每点查有没有提前出现的黑字，红色覆盖程度与参照图周围 3×3 点的范围比较，容差 40。另对放弃路径的 8 页逐点核白底，每通道容差 20，错点合计 66922 → 0。还核了装饰线、追笔、灰度、多串、组合符与中文回退、跨批次取字、局部异或。初测发现空格没有当前路径时取不到副本，已修。装饰线改查整点避开两边半格，加宽后的奇偶填充改查外沿。
- 两种架构另用临时夹具把 records 的初始计数设在边界附近。同一串 HIH 直接填充和随后叠局部异或分别用 31、62 个元素。已有 999938 个元素时重画成功，再多一个就拒绝，两份输出都是 `elements=31 replay=62 exact=1 over=0`。没有生成百万个元素做压测。
- arm64 ASan、UBSan 的输出与普通终卷一致。离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。真机题用 MinGW-w64 两种位数编过，未在 Windows 上运行。没有使用打印机或显卡。

## 沙盒外复测

在有 rt、wine/src 和空 target-cx 的夜跑树根执行。虚拟队列和预览要能跨进程，print2d.c 还要有显卡。另拿用文字作剪区的实际文档核图案、字孔和描边。Windows 命令见[问题](questions-for-windows.md#self-b-081b177)。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/print-outline.XXXXXXXX")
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
        (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-host --lib -- print:: glyphs::tests:: bitmap::text::tests:: --include-ignored --test-threads=1)
    done
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    bash night-tools/small.sh glyphs/gdipic.c print.c print2d.c
    bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$KEAINIE_BASE_RT"
)
~~~

## 原工作目录收尾

开工时 target-cx 已占 2094804 KiB。为给编译腾地方，按本线 b080/libs.sha 临时压缩九份编译副本。初编后实测 2236116 KiB，超过 2 GiB，清掉本次 Cargo 产物后才继续分架构检查。自动审批拒绝了删除本轮 target-cx/b081 的命令，报 approval request failed，未重试。测试家和夹具留 18808 KiB。八份副本已还原在原处。最后一份试过文件系统透明压缩，大小未减，暂放本树 target/b081-restore，原路径用相对链接。九份原路径都通过 SHA-256 核验。

仅在原 b 线工作目录、没有本轮任务运行时执行，先清本轮测试家和夹具，再将这份缓存放回。不要先清 target。

~~~sh
(
    set -eu
    f=target-cx/b061/libbase_host.dylib
    test "$(readlink "$f")" = ../../target/b081-restore/libbase_host.dylib
    shasum -a 256 -c target-cx/b080/libs.sha
    rm -rf target-cx/b081
    mv target/b081-restore/libbase_host.dylib "$f"
    rmdir target/b081-restore
    shasum -a 256 -c target-cx/b080/libs.sha
    du -sk target-cx
)
~~~
