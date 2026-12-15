# 0282 缩放拷贝、程序内存的像素直接画、读回像素：StretchBlt、StretchDIBits、SetDIBitsToDevice、GetDIBits 照真 Windows

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0281](0281-memory-dc-bitblt.md)（内存 DC、位图、BitBlt）、[0277](0277-paint-into-the-mac-window.md)（画到 Mac 窗口上）

## 背景

ADR 0281 做了「画进内存、一次拷上屏」，可是游戏和播放器更常见的是：一帧画在自己的内存里（一块 DIB），再交给 GDI 放大上屏——
`StretchDIBits`，或者先 `SetDIBitsToDevice`、`StretchBlt`。截图、存图用 `GetDIBits` 把位图读回来。以前底座这几样都答「还没做」：
`NtGdiStretchBlt`、`NtGdiStretchDIBitsInternal`、`NtGdiSetDIBitsToDeviceInternal`（Wine 的 gdi32 的 `SetDIBits` 也走它）、`NtGdiGetDIBitsInternal`、
`NtGdiGetBitmapBits`、`NtGdiSetBitmapBits`、`NtGdiCreateDIBitmapInternal`。Codex 的 T-298（缩放拷贝题稿）没交，照「不等调研」自己出题。

## 先出题

`tools/nt-answers/w_stretch.h`（`window.c` 里 `probe_memdc()` 以后调 `probe_stretch()`）。来源是 8×4 的兼容位图，(x, y) 是第 (x + y) % 8 种颜色，
读回来打颜色的编号（白是 `.`、黑是 `k`，认不得的打 `?` 再在方括号里打十六进制），一眼看出每个目标点取的是来源哪一点。20 行：

- `stretch_mode`、`stretch_mode_bad`：新 DC 的缩放方式、换的时候答什么、不合法的 0 和 5。
- `stretch_wide`、`stretch_pick`、`stretch_tall`：横着竖着放大缩小，十四种缩小比例各挑来源哪一点，目标有一截在外面。
- `stretch_combine_1`、`_2`、`stretch_shrink`、`stretch_halftone`、`stretch_up_modes`：BLACKONWHITE、WHITEONBLACK、HALFTONE 缩小时几个点怎么合，放大时。
- `stretch_mirror`、`stretch_rop`：目标、来源宽给负的，别的光栅操作，宽给 0，来源出界，要来源的不给来源。
- `stretch_dibits`、`dib_to_device`：程序内存里的 DIB 从上往下、从下往上，整块、取一部分、只给几条扫描线，答几。
- `getdibits_query`、`getdibits_read`、`getdibits_24`、`setdibits`、`bitmap_bits`、`create_dibitmap`：读回、写进位图、设备相关位图的字节。

两版，真 Windows 2022、2025 都一字不差。第一版问完不合法的方式（0、5）没换回来，后面几道是在方式 5 下跑的（顺带看出真 Windows 接受 5，缩小时像 WHITEONBLACK 那样按位或）；
第二版问完马上换回来，加了十四种缩小比例、两种合法、HALFTONE 单独的图、SetDIBitsToDevice 只要一行。

## 真 Windows 答的

- 缩放方式：新 DC 是 BLACKONWHITE（1）。0、5 也收、答以前的、不设错误码（Wine 的 gdi32 答 0 和 ERROR_INVALID_PARAMETER）。
- 挑哪一点：目标第 i 点取来源第 ⌊(i + ½) × 来源 ÷ 目标⌋ 点（它盖住的那一段中间那一点），放大时四种方式都这样。缩小时只少一个点的（8→7、3→2、2→1，横竖都是）
  不一样：取 ⌊i × 来源 ÷ 目标⌋，就是去掉最后一点。十四种比例和竖着的四种都对得上这一条。目标有一截在外面不改挑哪一点。
- 合点：COLORONCOLOR 只要挑的那一点；BLACKONWHITE 把「上一个挑的点后面到这一个挑的点」按位与，WHITEONBLACK 按位或，挑的点后面、下一段前面的那几点不要
  （8→3 合的是 {0,1}、{2,3,4}、{5,6}，第 7 点不要；2→1 只有第 0 点）。HALFTONE 整数倍缩成一点是平均、往下取整（4→1、2→1、竖着 2→1），
  4→2、4→3 不是：4→3 的值超出来源的范围（绿 218 比来源最大的 195 还大），是带负瓣的滤波。
- 负的宽高：只有目标是负的，画在 起点 + 宽 + 1 到 起点、翻过来；只有来源是负的，来源是 起点 + 宽 + 1 到 起点、翻过来；两边都负的不翻。
  来源出界：在摆正以后的坐标里裁来源，目标照比例从同一头裁掉（翻过的也是从右边裁）。宽高给 0 答 TRUE、什么都不画；要来源的不给来源答 FALSE。
- StretchDIBits、SetDIBitsToDevice 来源的纵坐标从图的下边往上数，从上往下的图也是（StretchDIBits 从上往下的图要第 0 行、高 1，画的是最下面那行）。
  StretchDIBits 答图有几行（只画一行也答 4）。
- 扫描线：从下往上的图第 0 条是最下面一行，从上往下的是最上面一行；程序给的像素从第 `startscan` 条起。SetDIBitsToDevice 从上往下的答给了几条（裁到图里），
  从下往上的答「数到要的那块的上边」（来源纵坐标 + 高 − startscan，不超过给了的条数）。
- GetDIBits：每像素位数给 0 只问格式，32 位的设备相关位图答 32 位、BI_BITFIELDS（3）、biSizeImage 128，掩码那里不写，答 1；像素给 NULL 只填 biSizeImage，答 1；
  读的答读了几条，32 位不用的那个字节是 0，24 位每行补到 4 个字节、补的是 0，只读几条时 biSizeImage 也是整张图的。
- SetDIBits 答写了几条；GetBitmapBits 不给地方答整张图几个字节（8×4×4 = 128），给 40 就拷 40 个；SetBitmapBits 答写了几个字节。CreateDIBitmap 跟屏幕 DC 建 32 位的，不给像素的是黑的。

## 决定

- 纯算法放在 `base_nt`，带单元测试：`base_nt::stretch`（一个方向怎么摆正、来源出界怎么裁、挑哪一点、合哪几点、按方式缩放一块）、
  `base_nt::dib`（BITMAPINFOHEADER 和更大的头、一行几个字节、1、4、8 位查颜色表、16、32 位 BI_RGB 和 BI_BITFIELDS、24 位，换成底座的像素；写回 16、24、32 位）。
- 底座新调用放在 `paint/bitmap/stretch.rs`，跟 ADR 0281 走同一条画的路（`Target`、`edit`、三元光栅操作、单色彩色换色）：
  - StretchBlt 一样大、不翻的直接走 BitBlt 那条路；别的读来源那块、换色、缩放进每条线程留着的缓冲，再按光栅操作画上去。
  - StretchDIBits、SetDIBitsToDevice 直接从程序内存读要的那几行（经安全拷贝），不先建位图。SetDIBits 也在这里（Wine 的 gdi32 把位图句柄放在最后一个参数）。
  - GetDIBits、Get/SetBitmapBits、CreateDIBitmap 照上面的答法。
- HALFTONE 先做成取平均：整数倍缩成一点的和真 Windows 一样，别的比例对不上（两道），记进困难地图。
- 不合法的缩放方式（`stretch_mode_bad`）是借来的 gdi32 自己拦的，系统调用这层管不到，这一道对不上。

## 排除的

- 每次 StretchDIBits 先建一张位图、再走 StretchBlt：每帧多拷一遍整屏。
- 挑点用 16.16 定点数一步步加：只少一点的那几种比例和中间那一点的规矩都要单独算，用整数直接算 ⌊(2i + 1) × 来源 ÷ (2 × 目标)⌋ 更短，也不会累计误差。
- 照 Wine 的 dibdrv 的缩放写：Wine 的源码只当接口线索（这一轮只看了 `ntgdi.h` 的参数和 gdi32 怎么调），答法全照真 Windows 这两版的答案。

## 量的

`tools/base-bench/bench.c` 加一项 `StretchDIBits_540to1080`：960×540 的 32 位从上往下的 DIB 放大两倍到 1920×1080 的兼容位图（内存 DC，不开窗口，默认缩放方式），一批 20 次。
x86_64 底座（Rosetta），三次：

| | 一次 |
|---|---|
| 以前 | 还没做（答「还没做」，什么都不画） |
| StretchDIBits 540p → 1080p | 1.50～1.58 毫秒 |
| 同一次量的 1080p BitBlt（ADR 0281） | 1.34～1.43 毫秒 |

第一版就在 60 帧一帧 16.6 毫秒的十分之一以内，没有再改。这一轮没动每次系统调用都走的代码，没有跑前后对比。

## 结果

- 窗口 395 / 421 → 412 / 441：新对 17 道，没有新错；对不上的三道是 `stretch_mode_bad`（gdi32 拦的）、`stretch_halftone`、`stretch_shrink`（HALFTONE 非整数倍）。
  窗口题里还没做的调用还是 8 种（这一轮题里新用到的 7 种都做了）。
- 整卷 2046 / 2107、按调用 62 / 72、三角形 12 / 12、小游戏 47 / 47、Mac 输入 62 / 62、管道 20 / 20、真程序 46 / 47、经运行时 ntdll 的测试 7 / 7 不变，棘轮过；
  底座测试、clippy 两种架构都过。

## 没做的

- HALFTONE 非整数倍的滤波（`stretch_halftone` 的 4to2、4to3，`stretch_shrink` 的 4）：真 Windows 有负瓣，要再出题量几种比例的权重。
- 不合法的缩放方式（gdi32 拦的）。真 Windows 方式 5 缩小时按位或。
- DIB_PAL_COLORS（颜色表放调色板序号）、RLE 压缩的 DIB、BITMAPCOREHEADER：说一次、答 0。GetDIBits 写成 1、4、8 位（要造调色板）：说一次、答 0。
- CreateDIBitmap 不给 DC 时建单色的：没实测，下一版题加一行。
- 只给一部分扫描线的 SetDIBits 写到比 DIB 高的位图里从哪一行起：两边一样高时没差别，没实测。
- MaskBlt、PlgBlt、TransparentBlt、AlphaBlend。
