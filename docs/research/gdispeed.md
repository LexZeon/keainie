# GDI 离屏画字、填色、贴图（B193）

依据是微软文档 TextOutW、ExtTextOutW、GetTextExtentPoint32W、PatBlt、BitBlt、StretchBlt、BLENDFUNCTION、CreateDIBSection，
以及[真 Windows 答卷](../../tools/nt-answers/window/windows-2025.tsv)的 memdc_fill、memdc_dib、draw_alpha_image、stretch_wide、
be_alpha_const、be_alpha_pixel、be_alpha_stretch、text_extent_ex 和 dibdraw_text。沿用 ADR 0281、0282、0284、0289 的像素和裁剪规则。

## 三处开销

从 262a7e33 编 x86_64 release，Rosetta 上跑[离屏基准](../../tools/base-bench/gdispeed.c)。64 位首批每次 AlphaBlend 1707555 ns，
StretchBlt 211715 ns，BitBlt 148516 ns，120 字 TextOutW 141240 ns。中间两项共用覆盖写，按代码路径合为一处。

1. AlphaBlend 同尺寸且整块可见时，原来仍然按中点取样并另存一张图。现在直接用来源快照。四个字节各占 16 位一起算，
   乘积和至多 65025，加 128 再加高字节至多 65407，不串位。单测对 0 到 65025 逐个与除法比。带逐点 alpha 时，乘常量和混底色仍各自取整，
   乘完最高字节为零的点保留目标，颜色溢出仍按 be_alpha_pixel 在还原成 32 位后进位。
2. 标准 32 位 DIB 上，SRCCOPY 原来要把旧图读出来，盖掉，再写回。现在把来源快照按行写回，重叠自拷也先读完来源。
   复杂裁剪的拷贝留在原路。实心 PATCOPY 用同一行颜色填已裁好的各块，最高字节归零。仍检查位图代数、按行距和方向安全读写。
3. 抗锯齿文字原来把透明度拆成许多短横条，再分组找每行两端。标准 32 位 DIB 单矩形裁剪时直接用已裁好的字形，
   只读写每行第一个到最后一个非零点之间的像素，仍用原来的混色函数。调色板和多块裁剪照旧。未变换且只问总宽时省去累计宽度表。

## 交替计时

同一份 exe，旧新、新旧交替共六对，每次预热一轮再量五批，共 30 批。每批调用次数见源码 counts，
计入末尾一次 GdiFlush，计时外重设目标并核对整图校验值和文字宽高。文字是 Arial 字高 −16、透明背景，量宽取 120 字。
除 16×16 小块，目标都是 1024×256 的 32 位 DIB。StretchBlt 从 600×160 放大，COLORONCOLOR。
AlphaBlend 取预乘来源，AC_SRC_ALPHA 加常量 192。表里是每次纳秒，中位数和最小到最大，末栏数同序配对中新版用时更短的批次。

| 位数 | 操作 | 旧 ns | 新 ns | 用时变化 | 旧范围 | 新范围 | 更快 |
|---|---|---:|---:|---:|---:|---:|---:|
| 64 | TextOutW 7 字 | 9891.0 | 4447.0 | -55.0% | 9332.7～10123.8 | 4203.7～4608.2 | 30/30 |
| 64 | TextOutW 120 字 | 138719.0 | 51492.0 | -62.9% | 134177.0～144393.0 | 48674.0～56400.0 | 30/30 |
| 64 | GetTextExtentPoint32W | 3682.2 | 3590.1 | -2.5% | 3552.8～3785.4 | 3412.3～3715.2 | 25/30 |
| 64 | FillRect 小块 | 802.0 | 675.0 | -15.8% | 765.6～829.9 | 635.9～700.8 | 30/30 |
| 64 | FillRect | 86162.0 | 19767.5 | -77.1% | 80728.0～88984.0 | 18554.0～20270.0 | 30/30 |
| 64 | BitBlt | 148598.5 | 47632.0 | -67.9% | 139470.0～151210.0 | 44845.0～50975.0 | 30/30 |
| 64 | StretchBlt | 211883.8 | 125348.8 | -40.8% | 200577.5～215907.5 | 118927.5～131175.0 | 30/30 |
| 64 | AlphaBlend | 1715325.0 | 760270.0 | -55.7% | 1630675.0～1738070.0 | 724990.0～794405.0 | 30/30 |
| 32 | TextOutW 7 字 | 9673.8 | 4326.0 | -55.3% | 9482.9～9954.2 | 4285.0～4397.1 | 30/30 |
| 32 | TextOutW 120 字 | 136303.0 | 48765.0 | -64.2% | 134726.0～139066.0 | 47751.0～53278.0 | 30/30 |
| 32 | GetTextExtentPoint32W | 3740.4 | 3576.8 | -4.4% | 3666.5～3812.3 | 3548.3～3624.4 | 30/30 |
| 32 | FillRect 小块 | 1002.0 | 869.6 | -13.2% | 984.9～1082.6 | 852.5～885.8 | 30/30 |
| 32 | FillRect | 82355.5 | 18904.0 | -77.0% | 81612.0～88680.0 | 18755.0～20180.0 | 30/30 |
| 32 | BitBlt | 141078.0 | 45407.0 | -67.8% | 139298.0～150287.0 | 44953.0～46709.0 | 30/30 |
| 32 | StretchBlt | 201736.2 | 119581.2 | -40.7% | 199660.0～226387.5 | 118770.0～120682.5 | 30/30 |
| 32 | AlphaBlend | 1643712.5 | 725572.5 | -55.9% | 1625020.0～1732440.0 | 721010.0～754055.0 | 30/30 |

计时每种位数每版各 6 次启动，失败 0/24。每次 5 批，逐批核对校验值和量宽的 981×18。量宽的变化最小，64 位两边范围有交叠。
这些数只代表无头内存 DC，没量真实窗口上屏、显卡或跨进程。

## 和原有整屏基准交叉核对

[bench.c](../../tools/base-bench/bench.c) 的 64 位程序，六对交替。BitBlt 的目标是兼容位图，不能套用上面 DIB 到 DIB 的结果。
第一版只省目标读回，整屏 BitBlt 从 1233815.4 到 1244939.2 ns，只有 2/6 对更快。复查来源发现每帧先把缓冲清成空，
再补八百多万字节的零，紧接着全被安全拷贝覆盖。第二版标准 32 位来源只把缓冲调到所需长度，逐行重新读，读失败仍把整行置零。
同一轮第一版的 TextOut 一屏从 6748211.1 到 2498872.0 ns，StretchDIBits 从 1875935.8 到 1879638.9 ns。
第二版重新跑基线。TextOut 每屏 60 行、行宽 120 字。StretchDIBits 从裸像素放大到兼容位图，不走这次改的两端。

| 原基准 | 旧 ns | 新 ns | 用时变化 | 更快 |
|---|---:|---:|---:|---:|
| BitBlt_dib_1080p | 1192648.1 | 1056808.4 | -11.4% | 6/6 |
| StretchDIBits_540to1080 | 1836913.9 | 1835047.2 | -0.1% | 3/6 |
| TextOut_dib_1080p | 6534590.0 | 2336223.1 | -64.2% | 6/6 |

整屏三项每版各 6 次，均正常结束。StretchDIBits 新版只有 3/6 对用时更短，未见稳定收益。

## 比图

每种位数各拿同一个 exe 跑两版，以下两项分别用 cmp，对照的是改动前的底座。

- gdispeed.c 的 dump 逐项单画一次，再附从下往上的位图，覆盖原点偏移、贴边和裁剪文字、重叠自拷、缩放、常量和逐像素混合、挖掉中间一块的裁剪。
  每份 12 × 1024 × 256 × 4 = 12582912 字节，含最高字节、未画区域。64、32 位各自前后相同。
- 从 [window.c](../../tools/nt-answers/window.c) 只调下列十组现成题。64 位 545 行 87461 字节、32 位 545 行 87446 字节，各自原样相同。
  去回车后按整行与 Windows 2025 的 64 位卷对照，分别有 509、489 行相同。旧有字体度量、缩小取样等差异还在，32 位的结构大小也和 64 位卷不同。
  用 i686 编整份头文件时，未调用的 w_more.h 第 629 行有原有的 LONG 截断警告。

## 复测

从仓库根运行。两个版本各用同样的参数编，把 keainie-base、libbase_host.dylib 和对应构建目录中的 .so 放在一起。
本轮的两个目录是 target-cx/gdispeed 下的 before、after。没有原构建时，在各自源码根执行下列命令，给两份产物分别取名。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
(cd base && cargo build --offline --release --target x86_64-apple-darwin -j 3 -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
mkdir -p "$CARGO_TARGET_DIR/gdispeed/after"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$CARGO_TARGET_DIR/gdispeed/after/"
```

下面用 Bash，两版共用同一个 rt。计时一对，重做六对时偶数轮对调顺序。要重跑整屏三项，用 x86_64-w64-mingw32-gcc -O2 编 bench.c，
链接 -ladvapi32，传 TextOut_dib_1080p BitBlt_dib_1080p StretchDIBits_540to1080。

```bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
g="$PWD/target-cx/gdispeed"
work=$(mktemp -d "$g/check.XXXXXX")
export TMPDIR="$work"
trap 'rm -rf "$work"' EXIT
gdi_run() (
    export KEAINIE_HOME
    KEAINIE_HOME=$(mktemp -d "$work/home.XXXXXX")
    trap 'rm -rf "$KEAINIE_HOME"' EXIT
    cd "$KEAINIE_HOME"
    base="$g/$1/keainie-base"
    shift
    timeout --foreground 55 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@"
)
cat > "$work/images.c" <<'C'
#define main window_main
#include "window.c"
#undef main
int main(void) {
    probe_memdc(); probe_stretch(); probe_text(); probe_text_more();
    probe_region(); probe_dibsec(); probe_blend(); probe_dibpal(); probe_alpha(); probe_dibdraw();
    return 0;
}
C
for bits in x86_64 i686; do
    cc="$bits-w64-mingw32-gcc"
    "$cc" -O2 -Wall -Wextra -Werror -static tools/base-bench/gdispeed.c -o "$work/gdi.exe" -lgdi32 -lmsimg32
    "$cc" -O2 -Itools/nt-answers "$work/images.c" -o "$work/images.exe" -luser32 -lgdi32 -ladvapi32 -lcomctl32
    for v in before after; do
        echo "$bits $v"
        gdi_run "$v" "$work/gdi.exe"
        gdi_run "$v" "$work/gdi.exe" dump > "$work/$v.dib"
        gdi_run "$v" "$work/images.exe" > "$work/$v.txt"
    done
    cmp "$work/before.dib" "$work/after.dib"
    cmp "$work/before.txt" "$work/after.txt"
    wc -c "$work/after.dib"
    wc -lc "$work/after.txt"
done
```
