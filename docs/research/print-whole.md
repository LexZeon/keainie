# 普通 EMF 的大图复制与缩小（B177）

据微软 [BitBlt](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-bitblt)、[StretchBlt](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-stretchblt)、[StretchDIBits](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-stretchdibits) 和 [MS-EMF](https://learn.microsoft.com/openspecs/windows_protocols/ms-emf/)，一条记录可以带整张来源图，再指定取哪块。600 DPI 的 Letter 整页有 5100×6600＝3366 万点。原回放器先按整图分配，再裁源和缩小，超过单块 3200 万点就放弃整份 PDF，哪怕只取最后八列。前一轮[扫描线](print-scans.md)处理的是程序主动分几次交行的另一种记录。

## 取图

- 据 [MS-WMF] DeviceIndependentBitmap，[回放器](../../base/crates/host/src/cocoa/pdf-bitmap.inc)先核头、位域、色表和含补齐的整段行距。BI_RGB、BI_BITFIELDS 超过单块上限时，SRCCOPY 借用本条记录的行，只解开合点需要的像素。和小图共用取色，逻辑调色板按本条记录选入的表换算。缺行就拒绝，索引越界在取到该点时拒绝，不另扫未取的点。
- 据 [Window/stretch_dibits、stretch_mirror、stretch_pick、stretch_combine_1 和 _2、stretch_halftone](../../tools/nt-answers/window/windows-2025.tsv) 及 [SetStretchBltMode](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-setstretchbltmode)，沿用[镜像和缩小](print-stretch.md)的裁源和取样规则。DIB 从底边量 y，存储行序单独算。先按完整目的框求各行的来源组，翻转时翻来源位置，按位与、按位或、选点和整倍平均不在带缝处重新起算。转灰在合点以后。
- 据 Apple Quartz 2D 的 Transforms，撤掉逻辑映射后在设备格贴回，原剪区继续生效。每带最多 400 万点，输出图随[局部运算缓存](print-rop.md)留到页尾，后续反色可取各带。按来源整图一次扣页内 6400 万点限额，空交集不扣。每带的限制只管展开缓冲，所有带的总内存还包括缓存和 PDF。宿主的 256 MiB 作业上限不变。
- 新增范围限两边各不超过 65536、目标轴对齐、正向映射且边界落在设备格。BitBlt 只接正宽高原大，两个 DC 来源入口只接单位来源变换。两种缩放记录支持负长度镜像、缩小和整倍放大。非整倍半色调、压缩图、其他光栅操作和掩码仍未扩展。原有小图和分段图不受新增范围约束。

## 离屏实测

在 52bdf9747 和修改后的 [print-emf.m](../../base/tests/print-emf.m) 用同一份终卷。arm64、x86_64 分别串行编译和运行，下表每格是每种架构的结果。新版本五卷输出逐字相同。arm64 加 `-fsanitize=address,undefined -fno-sanitize-recover=all` 跑三份新增卷，和普通版逐字相同。

| 卷 | 改前 | 改后 |
| --- | --- | --- |
| --whole | checks=102 errors=89 | checks=102 errors=0 |
| --whole-letter | checks=7 errors=7 | checks=7 errors=0 |
| 每张 Letter 页 | bytes=0 | samples=33660000 bad=0 |
| --whole-files，32、64 位各一轮 | checks=9 errors=9 | checks=9 errors=0 |
| 原常规卷 | checks=5430 errors=0 | checks=5430 errors=0 |
| --scan-letter、--rop-letter | 本轮未重测旧版 | checks=6 errors=0、checks=7 errors=0 |

- 48 页取 5101×6600 末八列的 8×7。三种记录，两种行序，1、4、8、16、24、32 位及另两种位域。40 页用逻辑色表、各向异性映射、剪区和反色，查 8→3、8→16、部分越界和空交集。每页在 300×300 点白纸上核对，单通道容差 20，放大时关闭阅读端平滑。另 14 页查 6400 万点恰好用完、超额、截断、色表过短、索引越界、无效长度和未接的形式。13 页应拒绝，均为零字节。
- 首版扩展卷错 12 页。8 页空交集没有贴图缓存，后面反色读底时再次遇到它，被当成重复分配。现先求交。另 4 页测试把 8→3 的结果倒排成 6、4、1。按 [Axis::pick](../../base/crates/nt/src/stretch.rs) 先取 1、4、6 再翻来源，改按 6、3、1 核对。两种操作组合和录制是否裁小来源另有[真机题](questions-for-windows.md#self-b-089b177)。
- 七张整页精确比 RGB。原大复制三张含双轴镜像，再按四种模式各缩一半。用跨带挖孔和贯穿全高的后续反色检查重放。离线 Direct2D 得 `pages=20 size=612x792 selectable=1 max_delta=0.000 pt`。未测真实应用、打印机或显卡。

## 现场录制

[printwhole.c](../../tools/nt-answers/printwhole.c) 在底座内存 DC 上从左上角取 8×8，原大一次、两种缩放入口各四个方向缩到 3×3。两种位数各 9 行，直画和逐条回放的红蓝点阵 9/9 相同，两个程序输出用 cmp 比较一致。每条都是 `bytes=4224000`，可见只取一角也会把全图写进记录。节选如下。

~~~text
copy=0,0>1,1,8,8 bytes=4224000
stretch=0,0,8,8>3,1,-3,3 bytes=4224000
dib=0,6592,8,8>1,1,3,3 bytes=4224000
~~~

带 --emit 再跑，标准输出为九份带长度的 EMF，共 38018580 字节，点阵改写到标准错误。两架构各把两份二进制输入包进 EMFSPOOL 转为 PDF，回读按原图和取样位置核对。改前四组各错 9 页，改后全过。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，这里只验证了同进程录制。真 Windows 未跑。

## 复测

在带 rt 和 wine/src 的干净夜跑树根运行。最后两项在沙盒外验虚拟队列、显卡卷和预览。另选含整页扫描图及缩略图的真实报表核对导出的 PDF。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt" SMALL_JOBS=1
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/whole.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
    for a in arm64 x86_64; do
        clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
            -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check-$a"
        "$work/check-$a" > "$work/$a.log"
        tail -1 "$work/$a.log"
        for f in whole whole-letter scan-letter rop-letter; do
            "$work/check-$a" "--$f" > "$work/$a.$f"
            tail -1 "$work/$a.$f"
        done
    done
    for f in log whole whole-letter scan-letter rop-letter; do cmp "$work/arm64.$f" "$work/x86_64.$f"; done
    CARGO_TARGET_DIR="$work" bash base/tests/print2d.sh "$PWD/wine/src"
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$work/"
    for f in ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    for v in x86_64 i686; do
        "$v-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printwhole.c -lgdi32 -o "$work/$v.exe"
        (cd "$work" && timeout --foreground 55 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$v.exe" --emit) > "$work/$v.bin" 2> "$work/$v.err"
        grep '^Whole/' "$work/$v.err" > "$work/$v.txt"
        for a in arm64 x86_64; do "$work/check-$a" --whole-files < "$work/$v.bin"; done
        cat "$work/$v.txt"
    done
    cmp "$work/x86_64.txt" "$work/i686.txt"
    SMALL_COUNT=1 bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" print.c print2d.c
    bash base/tests/print-preview.sh "$work/keainie-base" "$KEAINIE_BASE_RT"
)
~~~
