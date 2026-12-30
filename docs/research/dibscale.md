# GDI 把内存里的图放大到画面（B195）

依据微软文档 StretchDIBits、CreateCompatibleBitmap、GetDIBits 和[真 Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)
的 memdc_bitmap、stretch_dibits、stretch_wide、stretch_tall、stretch_up_modes、al_stretchdi_rgb、al_stretchdi_fields 和 clip_exclude。
沿用 ADR 0281、0282、0287、0289 的取样、最高字节和裁剪规则。

## 先核对目标

[B193](gdispeed.md) 的 StretchDIBits_540to1080 前后都在 1.84 毫秒左右。照[旧题](../../tools/base-bench/bench.c)
建图，第一次把 23×17 的彩色图放大读回，每张只有黑、白两色。新建的内存 DC 选着库存单色图，跟它建的兼容位图也是单色。
BitBlt_dib_1080p 是在把彩色 DIB 选进去以前建目标，也走这条路。只订正旧题注释，保留计时方法。

[新题](../../tools/base-bench/dibscale.c) 用 CreateBitmap 明建 32 位目标，用 CreateCompatibleBitmap 建单色目标。
GetObjectW 返回的位深分别为 32、1 才继续。两边的来源都是 32 位，每点的四个字节随下标变化。
计时外把目标从 DC 换下来，GetDIBits 读回整图。第一张小图的彩色版有 236 种不同的像素值，单色版有 2 种。

## 少搬哪两遍

- 标准 32 位来源以前每行先安全拷进字节数组，再经解码器装进来源快照。现在和 DIB section 共用 read_row32，
  每次直接读进快照，没给的行和读失败的行整行清零。仍先读完再画，自拷和重叠不受写入次序影响。
- SRCCOPY 到底座自己存像素的位图或本进程画布，横向不翻、原宽或两倍宽、纵向不缩小时，直接从快照逐行写入。
  两倍宽时每点写两遍，左右裁掉奇数列时各留半对。纵向照原算法取中点，能上下翻。仍由 edit_clipped 留住洞内的点，
  由 draw_in 把单色目标转成黑白。借到画布时再看能否放下整块，和原来的 Surface::blt 一样。
- 1920×1080 时这一路省掉 8294400 字节的放大图及按列索引。这是按数组长度算的，线程先前用过的缓冲不主动释放。
  其他倍率、缩小、横向镜像、其他光栅操作、DIB 目标和跨进程目标仍通过原来的缩放和写回。

## 交替计时

从 c4e87726 和本轮各编 x86_64 release，同一套 rt 和 exe，无头内存 DC。每种位数旧新、新旧交替六对，每次预热一批，
再量五批，每批 24 次含末尾 GdiFlush。来源 960×540，从上往下。末两行另跑旧题，64 位每版各六次。
表中为每次纳秒的中位数、最小到最大和同序配对中新版更快的批数。

| 程序 | 目标宽×高及位深或旧题名 | 旧 ns | 新 ns | 用时变化 | 旧范围 | 新范围 | 更快 |
|---|---|---:|---:|---:|---:|---:|---:|
| x86_64 | 1920x1080-32 | 1458116.6 | 239985.4 | -83.5% | 1415387.5～1497091.7 | 232791.7～247116.7 | 30/30 |
| x86_64 | 1920x1080-1 | 1909856.2 | 686075.0 | -64.1% | 1847479.2～1980758.3 | 662700.0～698179.2 | 30/30 |
| x86_64 | 960x1080-32 | 984683.3 | 177962.5 | -81.9% | 958658.3～996070.8 | 172537.5～194033.3 | 30/30 |
| x86_64 | 1440x810-32 | 1052158.3 | 622518.8 | -40.8% | 1011329.2～1071516.7 | 599300.0～681237.5 | 30/30 |
| i686 | 1920x1080-32 | 1461600.0 | 240073.0 | -83.6% | 1417645.8～1483800.0 | 235050.0～250129.2 | 30/30 |
| i686 | 1920x1080-1 | 1902429.2 | 689600.0 | -63.8% | 1829479.2～1940270.8 | 670358.3～702500.0 | 30/30 |
| i686 | 960x1080-32 | 989187.5 | 178095.9 | -82.0% | 953933.3～1008062.5 | 171533.3～182891.7 | 30/30 |
| i686 | 1440x810-32 | 1052697.9 | 627016.7 | -40.4% | 1013150.0～1067441.7 | 604679.2～657945.8 | 30/30 |
| full | BitBlt_dib_1080p | 1107071.4 | 1104982.1 | -0.2% | 1091725.0～1130321.4 | 1075321.4～1121742.9 | 4/6 |
| full | StretchDIBits_540to1080 | 1906584.4 | 680172.0 | -64.3% | 1901418.8～1932300.0 | 670628.3～687968.2 | 6/6 |

新题计时失败 0/24 次启动，每次四项，旧题失败 0/12。各批校验值按前四行的顺序都是 d024a000、acb55d34、658cb000、79f6cd00。
两倍放大同时省掉逐行解码和整张放大图。1440×810 是横向 1.5 倍，只省第一处。BitBlt_dib_1080p 不走这两处，计时范围交叠，没见稳定变化。

## 画面和旧题

- 新题 dump 按两种行序、四种缩放方式，各画带孔洞的两倍、只放大纵向、上下翻、左右翻、纵向缩小和 SRCINVERT。
  每种目标各 48 张 36×25 小图。两种位数每份 345600 字节，旧新逐字节相同，新版两种位数之间也相同。
  另按中点公式核对前三种情形的彩色目标，奇数起点和夹在中间没画的部分都算上，每份 21600 点一致。
- [B193 的十组窗口题](gdispeed.md#比图)原样复跑。64 位 545 行 87461 字节、32 位 545 行 87446 字节，各自和旧版 cmp 相同。
  两边对同一份 Windows 2025 的 64 位卷，分别对上 509、489 行。用 stretch_dibits、al_stretchdi_、dib_to_device、stretch_wide、
  stretch_up_modes、stretch_tall、clip_exclude 开头的 13 行两边全对。只取 stretch_ 开头的 13 行，各对 10 行。
  旧差异仍是 stretch_mode_bad、stretch_halftone、stretch_shrink。编 32 位整题时未调用的 w_more.h:629 有原有的 LONG 截断警告。
- [取样单测](../../base/crates/nt/src/stretch.rs)横向 7→7、7→14，枚举所有非空连续子段，各配三种纵向取样，共 399 组，
  对比原先先缩放再拷的像素和画过的范围。另测写时尺寸已变和来源太短。
  [宿主单测](../../base/crates/host/src/calls/paint/bitmap/gdilife.rs)核对部分扫描线、高字节、孔洞和同一地址重画。

## 沙盒外复测

运行时报告「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验进程内离屏和模拟画布。
未量真实窗口上屏、跨进程和多线程争用画布时的耗时。直接写时在借用画面的时间里完成放大，锁内工作量可能改变。

在带 rt 的仓库根跑下面一段。优先使用本轮留下的 before、after，没有 after 就现编，缺 before 就只核新版本两种位数之间的像素。
重建旧版可在 c4e87726 的源码根用同样的构建和复制命令把产物另存为 before。重测表格时对两版各调 run_dibscale 六次，
每轮交换先后。旧题用 x86_64-w64-mingw32-gcc -O2 编 tools/base-bench/bench.c，链接 -ladvapi32，传 StretchDIBits_540to1080 BitBlt_dib_1080p。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
d="$CARGO_TARGET_DIR/self-b-002"
work=$(mktemp -d "$CARGO_TARGET_DIR/dibscale.XXXXXX")
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "$work"' EXIT
if [ ! -x "$d/after/keainie-base" ]; then
    (cd base && cargo build --offline -j 3 --release --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
    so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
    mkdir -p "$d/after"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$d/after/"
fi
run_dibscale() (
    v=$1
    shift
    KEAINIE_HOME=$(mktemp -d "$work/drive.XXXXXX")
    export KEAINIE_HOME TMPDIR="$KEAINIE_HOME"
    trap 'rm -rf "$KEAINIE_HOME"' EXIT
    cd "$KEAINIE_HOME"
    timeout --foreground 55 "$d/$v/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@"
)
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static tools/base-bench/dibscale.c -o "$work/$a.exe" -lgdi32
    run_dibscale after "$work/$a.exe" dump > "$work/$a.after"
    test "$(wc -c < "$work/$a.after")" -eq 345600
    if [ -x "$d/before/keainie-base" ]; then
        run_dibscale before "$work/$a.exe" dump > "$work/$a.before"
        cmp "$work/$a.before" "$work/$a.after"
    fi
    run_dibscale after "$work/$a.exe"
done
cmp "$work/i686.after" "$work/x86_64.after"
~~~
