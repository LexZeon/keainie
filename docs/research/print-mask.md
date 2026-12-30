# 普通 EMF 单色掩码回放和大图打印（B177）

微软 [MaskBlt](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-maskblt)、[PlgBlt](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-plgblt) 和真 Windows [Window/be_maskblt、be_plgblt、dibdraw_mask_*](../../tools/nt-answers/window/windows-2025.tsv) 说明，单色掩码按位选择操作，换色表不应改变选择。MaskBlt 的 1 和 0 分别用前景和背景光栅运算。PlgBlt 的 0 保留原来的纸面。

## 同一份图的两个去处

- 据 [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/) 的 EMR_MASKBLT、EMR_PLGBLT 和 [CreateDIBSection](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-createdibsection)，[0775](../../base/wine-patches/0775-gdi32-emf-mask.patch) 在 PlayEnhMetaFileRecord 中核对掩码头、单色格式、行长度和两个区间，把各行按原方向放进 1 位 DIB。没有掩码时传空句柄。原来 0336 录下的掩码只有 40 字节头，没有色表。取第 2 行（从 0 数）看到 51 a3，与输入相同，但旧回放用 SetDIBits 转色后掩码像是全零。
- 据同两条记录和 Apple Quartz 2D Programming Guide 的 Transforms，[打印回放器](../../base/crates/host/src/cocoa/pdf-bitmap.inc) 在来源或掩码超过 3200 万点时按纸面切带，反推两个选区中对应的点，分别按各自位深、行方向、行距和起点读。掩码可以从某个字节中间开始。画刷跟纸面走，重放前文时复用各带。整幅 600 DPI Letter 共 5100×6600 点，以前即使只取其中 8×8，也会丢整份 PDF。
- 本地限制沿用[大图光栅运算](print-source.md)。临时底图每带最多 400 万点，按来源、掩码和可见纸面外框三者中最大的面积扣 6400 万点页内额度，前文和画刷分界另计。已贴的图保留到页尾。大图限 BI_RGB 或 BI_BITFIELDS，掩码限 1 位 BI_RGB。只接单位来源变换、整数格平移、直角转向和镜像。缩放、斜放、压缩大图未扩展，原有小图仍走原路径。
- 本轮只动这两条记录的回放。未改录制端怎样选择记录类型，未核实前景不取来源、背景却要来源时的录制。未测真 Windows 录制格式、跨进程、显卡、真实报表或打印机。[真机补题](questions-for-windows.md#self-b-092b177)另列。

## 两种位数的内存 DC

用 f7eb130e3 的宿主和夜跑 rt，改后只换重编的 gdi32。[printmask.c](../../tools/nt-answers/printmask.c) 在白底直画、录制、逐条回放，取 8×8 点。两种位数各录六页，0 只放大来源，1 只放大掩码，2～5 两者都大。小图 48 字节，大图 4224000 字节。按改前日志的两份点阵计，每页错点各为 33、33、33、33、29、31。改后每页逐点比 COLORREF，均为 diff=0。另用 --small 交叉换行方向、白黑倒序色表和空掩码，两种位数也各 6/6 通过。以下摘录第 0 页。

~~~text
Mask/0 direct=1/bkkkrbkb/bkkkkrkr/krbrbrrk/krbbkrbr/kbrkbkkk/kbrkkkkr/kbkrbkrk/kbkbkkbr record=1 rop=00cc0020 src=0,1,4224000 mask=3,2,48 play=1/kkkkkkkk/kkkkkkkk/kkkkkkkk/kkkkkkkk/kkkkkkkk/kkkkkkkk/kkkkkkkk/kkkkkkkk
Mask/0 direct=1/bkkkrbkb/bkkkkrkr/krbrbrrk/krbbkrbr/kbrkbkkk/kbrkkkkr/kbkrbkrk/kbkbkkbr record=1 rop=00cc0020 src=0,1,4224000 mask=3,2,48 play=1/bkkkrbkb/bkkkkrkr/krbrbrrk/krbbkrbr/kbrkbkkk/kbrkkkkr/kbkrbkrk/kbkbkkbr diff=0
~~~

底座给出「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只测了同进程，未重试跨进程操作。两份临时替换的 gdi32 已恢复并用 cmp 核过。

## PDF 实测

用改前、改后的回放器分别编 [print-emf.m](../../base/tests/print-emf.m)。arm64 和 x86_64 各得下表。两架构新卷改后输出逐字相同，arm64 开 ASan、UBSan 再跑，新卷输出也相同。

| 参数 | 改前 | 改后 |
| --- | --- | --- |
| --mask | checks=104 errors=90 | checks=104 errors=0 |
| --mask-letter | checks=8 errors=8 | checks=8 errors=0 |
| --mask-files，两种位数每份 | checks=6 errors=6 | checks=6 errors=0 |

- 小页 88 组查不同方向、偏心取图、剪区挖孔、平移、灰度、图案和后续反色。每页 300×300，单通道容差 20。另 16 项核刚好用尽额度、空交集以及 14 次应拒绝的超额、越界、截断、错格式等。拒绝时均为零字节。
- 整页八张，四种 MaskBlt，另有 PlgBlt 原大、右转、横翻、无掩码。黑白底上留跨带的裁剪孔，恢复后反色一条贯穿全高的竖带。逐点按独立公式比 RGB，每张均为 `samples=33660000 bad=0`。两种位数改前、改后录下的文件都送入 PDF 回放。
- 两架构原卷各 `checks=5430 errors=0`。另跑 whole、blend、source、rop、scans 各 102、119、118、38、230 项全过。离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。

## 复测

在带 rt 和 wine/src 的干净夜跑树根执行。会重编并替换这份 rt 的 gdi32。最后两条在沙盒外复测虚拟队列、显卡卷和预览。另取含掩码叠印、镂空图案的实际文档核对预览。

~~~bash
(
    set -euo pipefail
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/mask.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    bash night-tools/dll.sh gdi32
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/$a"
        "$work/$a" > "$work/$a.main"
        tail -1 "$work/$a.main"
        for t in mask mask-letter whole blend source rop scans; do
            "$work/$a" "--$t" > "$work/$a.$t"
            tail -1 "$work/$a.$t"
        done
    done
    for t in mask mask-letter; do cmp "$work/arm64.$t" "$work/x86_64.$t"; done
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$work/"
    for f in ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    for v in x86_64 i686; do
        "$v-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printmask.c -lgdi32 -o "$work/$v.exe"
        (
            cd "$work"
            run_mask() {
                timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$v.exe" "$@"
            }
            run_mask --small > "$v.txt"
            for k in 0 1 2 3 4 5; do
                run_mask --emit "$k" 2>"$v.$k.err" | gzip -1 > "$v.$k.gz"
                grep '^Mask/' "$v.$k.err" >> "$v.txt"
            done
            cat "$v.txt"
            test "$(grep -c ' diff=0' "$v.txt")" = 12
            for a in arm64 x86_64; do gzip -dc "$v".?.gz | "./$a" --mask-files; done
        )
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    SMALL_COUNT=1 bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" print.c print2d.c
    bash base/tests/print-preview.sh "$work/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
