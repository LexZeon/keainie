# 打印回放的两层裁剪（B177）

[上一轮](printlast.md)验了预览、通知和整页图。这次从 [MS-EMF] Clipping Records 查到，
[回放器](../../base/crates/host/src/cocoa/pdf.m)不认 26（EMR_OFFSETCLIPRGN）和 28（EMR_SETMETARGN）。
只要有一条就不交 PDF。另两种情况能交 PDF，却把本来空白的地方涂了色，或只填了一块。

## 两层区域和纸边

- 微软 SetMetaRgn、ExtSelectClipRgn、SaveDC、RestoreDC，以及[真机答案](../../tools/nt-answers/window/windows-2025.tsv)
  的 Window/clip_meta、clip_meta_more、clip_ext_null_copy。元区域收下两层的交集后，程序裁剪清空。
  后面重新选区或清掉程序裁剪，画面仍受元区域和纸边限制。每层都是设备坐标里的路径，随 DC 保存。换裁剪时另外保住正在录的路径。
- 微软 OffsetClipRgn，Window/clip_offset、clip_offset_none、clip_intersect_beyond 和 clip_ext_fresh_*。
  没选区时平移无效。第一次取交集允许保留纸外部分，之后还可以挪回来。位移用逻辑到设备的线性变换，不加视口原点。
- Window/clip_exclude_all 和 clip_intersect_to_empty。空区域要挡住整页。实测 Quartz 在 PDF 上对空路径 Clip 仍画了整个矩形，
  遇到空路径改用零面积矩形裁剪。
- 微软 ExtFloodFill 和 Apple CGContextGetClipBoundingBox。斜切时，用户坐标外框再变回设备坐标会扩大。
  原来填色和[局部图](../../base/crates/host/src/cocoa/pdf-bitmap.inc)各算一遍，后者还要裁掉纸外部分，种子点就错了位置。
  现在按设备坐标取同一个框，四邻域搜索每步都查两层路径。只在贴图时裁会让颜色越过中间的缝。

## 内存样页

[print-emf.m](../../base/tests/print-emf.m) 手写 EMF 和假脱机记录，原 84 项通过。新增 38 页和一条截短的位移记录。
每页 300×300，600 DPI，由 CGPDFDocument 回画到白底，逐点对照独立的矩形条件和布尔运算，每通道容差 20。
其中 25 页在有孔的元区域内做五种区域组合，平移后再次设元区域，再做五种组合，用 SRCINVERT 查回贴。
另查 XORPEN、两级 SaveDC 后恢复到第一层、路径奇偶填充、区域中间有一条竖缝、斜切和非等比缩放。

用同一份测试分别包含 2d8c6e426 和改后的回放器。arm64 和 x86_64 各有 36 页从失败到出图，另外两页分别错 25600 和 17600 点。
截短记录始终拒绝。改后每架构 342 万点都在容差内，两架构标准输出逐字相同。以下分别是改前、改后节选。

```text
meta restore SRCINVERT bytes=0
first=40,40 want=ffffff got=ff0000 bad=25600 empty XOR 100,100 rgb=255,0,0 FAIL
first=40,40 want=ff0000 got=ffffff bad=17600 sheared flood 100,100 rgb=255,255,255 FAIL
checks=123 errors=38

tile=160x160 SRCINVERT 80,80 rgb=0,0,0 ok
bad=0 meta restore SRCINVERT 100,100 rgb=255,255,255 ok
bad=0 empty XOR 100,100 rgb=255,255,255 ok
bad=0 sheared flood 100,100 rgb=255,255,255 ok
short OffsetClipRgn bytes=0
checks=123 errors=0
```

ASan 跑过全卷，另跑旧的变异集，输出 `seed=03342026 cases=30000 accepted=6285 rejected=23715`。
变异集没有新增两种记录。沙盒拒绝 time -l 取 kern.clockrate，没量到该项峰值。

另跑 [print2d.sh](../../base/tests/print2d.sh) 的离线命令列表、票据和作业题。没有创建设备或调用显卡。
两架构各跑 `cargo test -j 3 --target <架构>-apple-darwin -p base-host --lib print:: -- --test-threads=1 --include-ignored --nocapture`，
用 `CARGO_PROFILE_TEST_OPT_LEVEL=s CARGO_PROFILE_TEST_STRIP=symbols` 控制编译产物大小。各 21 项过，含 512 页空白作业和 2048 方图。

```text
jobs=9 pages=20 empty=80520114 cancel=8007003f callback_cancel=2 bad_ticket=2 short_write=1 second_page_error=1
roundtrip=48 capabilities=5 bad_root=rejected fixed=9,2,3,2,1
pages=20 size=612x792 selectable=1 max_delta=0.000 pt
```

## 复测

在仓库根运行。只用内存，不连接打印机。Windows 程序的 32 位和 64 位还要另验。

~~~bash
set -e
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/print-clip.XXXXXX")
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
trap 'rmdir "$KEAINIE_HOME"' EXIT
for a in arm64 x86_64; do
    clang -arch "$a" -mmacosx-version-min=15 -O1 -fobjc-arc -fblocks -Wall -Werror base/tests/print-emf.m \
        -framework Foundation -framework CoreGraphics -framework PDFKit -framework ImageIO -o "$work/check"
    "$work/check" >"$work/$a"
    tail -1 "$work/$a"
done
cmp "$work/arm64" "$work/x86_64"
~~~

沙盒外用留足编译和临时 C 盘空间的夜跑树，在有显卡的 Mac 上另跑以下命令。核对 print.c 各组门槛和 print2d.c 两份各 163 行，
再核对预览 500 页和大图。此处未跑这些命令，也未接实物打印机。位移含半格时的取整、连续平移如何累积等[真机补题](questions-for-windows.md#self-b-032b177)，未加取整特例。

~~~bash
set -e
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/home-clip.XXXXXX")"
trap 'rmdir "$KEAINIE_HOME"' EXIT
bash night-tools/small.sh print.c print2d.c
bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$PWD/rt"
~~~
