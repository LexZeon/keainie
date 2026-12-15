# 0281 内存 DC、位图、BitBlt：程序先画进内存再一次拷上屏，照真 Windows

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0277](0277-paint-into-the-mac-window.md)（画到 Mac 窗口上）、[0224](0224-gdi-table-and-stock-objects.md)（GDI 对象表、库存对象）

## 背景

游戏、播放器、老程序最常见的画法是「双缓冲」：先画进内存，再一次拷上屏，免得画到一半被看见、闪。文档「Memory Device Contexts」写的就是这样：

1. `CreateCompatibleDC` 建一个内存 DC，`CreateCompatibleBitmap`（或者 `CreateDIBSection`，程序自己写像素）建一张位图，`SelectObject` 选进去；
2. 在内存 DC 上画（`FillRect`、`PatBlt`、`SetPixel`，或者直接写 DIB section 的像素）；
3. `BitBlt` 拷到窗口 DC 上。

软件渲染的游戏每帧都这样拷一整屏。以前底座这几样都没有：`NtGdiCreateCompatibleDC`、`CreateCompatibleBitmap`、`CreateBitmap`、`CreateDIBSection`、
`SelectBitmap`、`GetPixel`、`SetPixel`、`BitBlt` 都答「还没做」，连 `CreateSolidBrush`（新建一个画刷）也没有；位图在 GDI 表里只有一种空壳，没有像素。
Codex 的 T-297（内存 DC 题稿）没交，照「不等调研」的规矩这一轮自己出题。

## 先出题

`tools/nt-answers/w_memdc.h`（接在 `window.c` 里，`probe_fullscreen()` 以后调 `probe_memdc()`），只打对错和固定值、不打句柄，颜色打 COLORREF：

- `memdc_new`、`memdc_bitmap`、`memdc_select`：内存 DC 的类型、设备能力、选着的默认位图；兼容位图跟窗口 DC、跟内存 DC、宽高给 0；选进去答什么、同一张选进第二个 DC。
- `memdc_fill`、`memdc_mono`：新位图里原来是什么、FillRect、PatBlt 四种、SetPixel 答什么、位图外的点；单色位图上 12 种颜色各存成什么。
- `memdc_blt`、`memdc_rop`、`memdc_negative`：内存到内存整块、挪位置、来源出界、宽高给负的；五种要来源的光栅操作、不给来源时。
- `memdc_window`、`memdc_mono_blt`：内存和窗口 DC 互拷再读回；单色和彩色互拷时颜色怎么换。
- `memdc_dib`、`memdc_dib_up`、`memdc_dib_more`、`memdc_create_bitmap`：DIB section 从上往下、从下往上，程序直接写、GDI 画完程序读，GetObject 的 DIBSECTION；24 位的；CreateBitmap 给像素。
- `memdc_delete`、`memdc_delete_dc`：选着的位图 DeleteObject、DeleteDC 以后那张还在不在；DeleteObject 给 DC。

两版，真 Windows 2022、2025 都一字不差。第一版发现一个出题的坑：`printf("%x %x", SetPixel(...), GetPixel(...))` 里 C 不管参数谁先算，
mingw 先算了后面的 GetPixel，读出来的意思是反的（两边跑的是同一个 exe，所以分数照样可比，只是看不懂）。第二版有先后的调用都先存进变量再打，
另外加了单色 12 种颜色、单色彩色互拷、能分清「照镜子、挪过去、不画」的负宽高、24 位 DIB，把 DeleteObject 给 DC 单独成一行。

## 真 Windows 答的

- 内存 DC 的 GetObjectType 是 OBJ_MEMDC（10），设备能力（每像素位数 32、面数 1、显示器、宽）和屏幕一样，不跟选着的位图走。新建的选着 1×1 单色位图（每行 2 个字节），两个内存 DC 选着的是同一张。
- 兼容位图：跟窗口 DC 的是 32 位（16 宽每行 64 字节），跟还选着单色那张的内存 DC 的是单色；宽高给 0 答 1×1 单色。GetObject 不给地方、给 DIBSECTION 那么大都答 32（BITMAP）。
- 一张位图只能选进一个 DC，第二个答 NULL；单色的能选进跟屏幕的内存 DC。再选一次答它自己。
- 新位图是黑的。FillRect、PatBlt（PATCOPY、BLACKNESS、WHITENESS、DSTINVERT）、SetPixel（答画上的颜色）照常；位图外的点 GetPixel、SetPixel 答 CLR_INVALID。
- 单色位图存「黑白里离得近的那个」：(128,128,127) 白、(127,127,127) 黑、纯红纯绿纯蓝黑、黄白。离白的距离平方减离黑的是 195075 − 510 ×（R+G+B），所以就是 R+G+B ≥ 383。
- BitBlt：来源出界的那部分目标不动（两边都裁）；宽高给负的往左、往上算、两边一起挪（`BitBlt(d, 6, 0, -4, 1, s, 2, 0)` 画的是目标 2～6、来源 −2～2，出界的不画）；
  SRCINVERT、SRCAND、SRCPAINT、NOTSRCCOPY 都照位运算；要来源的不给来源 DC 答 FALSE，BLACKNESS、WHITENESS 不给也行。
- 单色到彩色：白的成目标 DC 的背景颜色、黑的成文字颜色；彩色到单色：和来源 DC 背景颜色一样的成白、别的成黑（和文档「BitBlt」写的一样）。
- DIB section：GetObject 给 104 个字节答 DIBSECTION，`dsBm.bmHeight`、`dsBmih.biHeight` 都是正的（给的是 −4），biSizeImage 是每行字节乘高，dsBitfields、dshSection、dsOffset 都是 0；
  新的像素全 0；程序写的 GDI 马上读得到（不用的那个字节不管）；GDI 画的不用的那个字节写 0；从下往上的第一行在内存最前面。24 位的每行对齐到 4 个字节。
- CreateBitmap 给的像素一行对齐到 2 个字节，单色的 1 是白。
- 选着的位图 DeleteObject 答 TRUE 可是不删，DeleteDC 以后那张也还在，再 DeleteObject 才删；删过的再删答 FALSE。
- DeleteObject 给内存 DC 答 TRUE，之后 GetObjectType 答 OBJ_DC（3），DeleteDC 反而答 FALSE。

## 决定

- 内存 DC 是 GDI 表里的一类（Wine 的 `NTGDI_OBJ_MEMDC`，0x41；借来的 gdi32 的 GetObjectType 照它答 OBJ_MEMDC），DC 那一项多一个「内存的」，画在选着的位图上。
- 位图的像素放在哪：设备相关的位图（CreateCompatibleBitmap、CreateBitmap）底座自己存（一个 `base_nt::paint::Surface`，新的全黑，单色的只存黑白）；
  DIB section 的像素放在程序内存里新要的一块（全 0），程序直接写、GDI 画的程序马上读得到，底座画的时候读写那几行。现在做 BI_RGB 的 24、32 位。
- 画在哪抽象成三种（`Target`）：窗口的画面、底座存的位图、程序内存里的 DIB。FillRect、PatBlt、SetPixel、BitBlt 都走同一条路，裁到各自能画的那块里。
- 光栅操作照文档「Ternary Raster Operations」一次做全 256 种（`base_nt::paint::ternary`：rop 第 16～23 位的第 i 位是图案、来源、目标那一位分别是 i 的第 2、1、0 位时的结果，
  每一位单独算，整个像素一起算就行）；要不要来源、要不要图案也从这张表看。PatBlt 也换成这条路，不要来源的哪种都行，以前只认 5 种。最常见的 SRCCOPY、PATCOPY 直接拷、直接涂。
- 单色和彩色之间照文档「BitBlt」换颜色，颜色从 DC 属性里读。SetBkColor、SetTextColor、SetDCBrushColor、SetDCPenColor、SetGraphicsMode 经 `NtGdiGetAndSetDCDword` 改 DC 属性（也是这一轮做的，以前没做）；SetMapMode 只做 MM_TEXT。
- 一张位图只进一个 DC（库存那张不算），记着选进了哪个；选着的 DeleteObject 答 1 不删；DeleteDC 时放开它选着的。
- `NtGdiCreateSolidBrush`、`NtGdiFlush`（底座画的马上就画了，答 1）也做了。
- 程序内存的安全拷贝（`keainie_base_copy`，碰到不许碰的页回到 `keainie_base_failed`）从一次一个字节改成一次 32 个字节（arm64 `ldp q0, q1`，x86_64 两条 `movups`），尾巴照旧一个一个。
  所有系统调用读写程序内存都走它。BitBlt 读来源用每条线程留着的一块缓冲；32 位 DIB 整行直接读进像素缓冲（摆法和画面一样，都是小端），再把不用的那个字节写成 0xFF。
- Mac 输入题加一步：程序在 WM_PAINT 里自己写 20×10 的 DIB section 像素、BitBlt 到客户区，脚本 `picture 115 15` 从 Mac 窗口的画面上读回 123456。

## 排除的

- 把 DIB section 的像素也放在底座、程序读写时同步：程序直接写内存，底座不知道它什么时候写，同步不了。
- 所有位图都放在程序内存里：设备相关的位图程序看不见像素，放在底座里画的时候不用过安全拷贝。
- 只做几种常用的光栅操作、一种种判断：真程序用到的不止这几种（MERGECOPY、SRCERASE……），三元表一次全对，代码更短。
- DIB 的像素直接用指针读写、不经安全拷贝：程序可以 VirtualProtect、VirtualFree 那一块，直接读会把整个进程崩掉。改成让安全拷贝本身快起来，所有读写都受益。

## 量的

`tools/base-bench/bench.c` 加一项 `BitBlt_dib_1080p`：1920×1080 的 32 位 DIB section 整块 SRCCOPY 到一样大的兼容位图（都在内存 DC 里，不开窗口；上屏那段 ADR 0277 量过：1080p 整块拷 0.219 毫秒）。
x86_64 底座（Rosetta），一次的时间：

| | 1080p BitBlt |
|---|---|
| 第一版（安全拷贝一个字节一个字节、每次新要 8 MB） | 17.7～17.9 毫秒 |
| 现在（32 字节一块、缓冲接着用、32 位整行读） | 1.35～1.41 毫秒 |

第一版一帧就超过 60 帧的 16.6 毫秒。改安全拷贝前后用 `compare.py` 各量 7 轮（每次系统调用都走这段代码，手册的规矩；中位数，括号里最小～最大，纳秒）：

| 调用 | 改以前 | 改以后 | 以后 ÷ 以前 |
|---|---|---|---|
| 编号不存在的调用 | 42（41～46） | 40（40～41） | 0.95 |
| NtQuerySystemTime | 65（63～68） | 58（58～60） | 0.90 |
| NtWaitForSingleObject（已经有信号） | 65（64～70） | 63（62～66） | 0.96 |
| NtSetEvent | 64（63～68） | 61（60～68） | 0.96 |
| NtQueryValueKey | 366（358～374） | 374（358～383） | 1.02 |
| NtDuplicateObject + NtClose | 122（120～133） | 116（114～119） | 0.95 |
| NtReadFile 4 字节 | 908（897～916） | 904（898～907） | 1.00 |
| NtQueryDirectoryFile 8 个 | 28732（28613～29178） | 26352（26246～26424） | 0.92 |
| PeekMessageW（空的） | 182（181～189） | 177（176～180） | 0.97 |
| BitBlt_dib_1080p | 17741700 | 1400386（1350425～1440568） | 0.08 |
| 冷启动到退出（毫秒） | 45（44～47） | 45（44～46） | 1.00 |

别的几项都在 0.98～1.01 之间；没有一项变慢（NtQueryValueKey 的 1.02 两边范围重叠）。读得多的（列文件夹）还快了 8%。

## 结果

- 窗口 380 / 405 → 395 / 421：新对 15 道（`memdc_*`），没有新错；对不上的一道是 `memdc_delete_dc`（见「没做的」）。窗口题里还没做的调用 9 → 8 种。
- Mac 输入 61 → 62 / 62：程序写 DIB section 的像素、BitBlt 上屏，从 Mac 窗口的画面上读回来。
- 整卷 2046 / 2107、按调用 62 / 72、三角形 12 / 12、小游戏 47 / 47、管道 20 / 20、真程序 46 / 47、经运行时 ntdll 的测试 7 / 7 不变，棘轮过；底座测试、clippy 两种架构都过。

## 没做的

- StretchBlt、StretchDIBits、SetDIBitsToDevice、GetDIBits、SetDIBits、GetBitmapBits、SetBitmapBits、CreateDIBitmap、MaskBlt、PlgBlt、TransparentBlt、AlphaBlend。
- 16、8、4、1 位的 DIB 和调色板，BI_BITFIELDS，文件映射的 DIB section（给 section 的说一次、答 0）。
- 屏幕 DC 读写：还没有桌面的画面，画了看不见，GetPixel 答 CLR_INVALID。
- 图案画刷（CreatePatternBrush、单色图案的前景背景颜色）、线、文字。
- DeleteObject 给 DC（`memdc_delete_dc`）：借来的 gdi32 把它当 DeleteDC，系统调用这一层分不出来；这一道现在对不上。
- DIB 直接交 CoreGraphics 不拷（零拷贝上屏）：等量出拷贝跟不上再做。
- 1080p 现在要三遍（读、写不用的字节、拷进位图），SRCCOPY 从 DIB 拷到位图可以直接读进目标那几行，少两遍。
