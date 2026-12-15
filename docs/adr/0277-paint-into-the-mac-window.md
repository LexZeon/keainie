# 0277 要画的地方、DC、画进 Mac 窗口

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0275](0275-gdi-windows-mac-half-destroy-hide.md)（普通窗口的 Mac 那一半）、[0276](0276-window-style-close-button-first-click.md)（窗口样式）、
  [0224](0224-gdi-table-and-stock-objects.md)（GDI 对象表）、[0273](0273-foreground-focus-timers.md)（队列、计时器）

## 背景

ADR 0276 以后普通窗口在 Mac 上有样子、收得到键盘鼠标，可是窗口里是空的：

- **底座只记「要不要画」，不记画哪里。** 窗口只有一个 `paint` 开关，InvalidateRect、ValidateRect、GetUpdateRect、BeginPaint、EndPaint
  都答「还没做」。
- **WM_PAINT 不进队列。** 只有 UpdateWindow 当场发一次；程序照 GetMessage 等 WM_PAINT 的永远等不到。
- **没有 DC。** GetDC、GetWindowDC、BeginPaint 给不出 DC，GetDeviceCaps、SelectObject、FillRect 都没法用；WM_ERASEBKGND 的 wParam 是 0。
- **画了也没地方去。** 没有窗口的画面，也没往 Mac 窗口上送。

顾问对这一轮提了三条（2026-12-14）：
1. Mac 那边只用文档写明的办法上屏：`CALayer.contents` 给 CGImage（或者 CAMetalLayer 的纹理），不直接给 IOSurface；
2. 照程序的 DPI 感知走：没声明的程序在 Retina 上看到 96 DPI，由 Mac 放大两倍，GetDpiForWindow、GetDeviceCaps 都要一致，先出题；
3. 只上传画过的矩形，合到显示器刷新的节奏上；量一下 1080p 窗口整块拷和只拷变过的各要几毫秒。

## 先出题

`tools/nt-answers/w_paint.h`，16 道（两遍）。一扇看得见的弹出窗口 p，客户区 200×100：

| 题 | 怎么问 |
|---|---|
| `paint_merge` | InvalidateRect 两块不挨着的，GetUpdateRect 答什么 |
| `paint_validate_left/top/middle/all` | 整个客户区要画，ValidateRect 去掉左半、上半、中间一块、全部以后 GetUpdateRect 答什么 |
| `paint_erase_yes/no/refused` | InvalidateRect 带不带擦背景、窗口过程擦背景答 0 时，BeginPaint 前后发了什么，fErase、rcPaint |
| `paint_queue` | 要画时 GetQueueStatus(QS_PAINT)；PeekMessage 取走以后还在不在；画完以后 |
| `paint_hidden` | 看不见的窗口要画时有没有要画的、有没有 WM_PAINT；显示以后 |
| `paint_default` | WM_PAINT 交给 DefWindowProc |
| `paint_order` | 投递的、要画的、计时器一起在时先取哪个（不派发） |
| `paint_dpi` | 没声明 DPI 感知的程序看到的 GetDpiForWindow、GetDpiForSystem、IsProcessDPIAware、LOGPIXELSX/Y |
| `paint_erase_later` | （第二遍加的）擦背景答 0 以后，再要画两次都不要擦，fErase 是什么；再要一次擦，答 1 以后呢 |

第一遍 GitHub 的 Windows Server 2022、2025 答得一样；`paint_queue` 里 fErase 是 1 出乎意料（这一道只要画、不要擦），
加 `paint_erase_later` 分清「报一次就清」还是「一直报到擦成」；`paint_order` 混进了不认识的消息，改成打出消息号。第二遍：
`paint_order` 两版不一样（混进来的是两版不同号的注册消息和别的窗口的 WM_MOUSEMOVE），没插；别的 13 道两版一样，插进存的答案。

## 真 Windows 答的

- **要画的地方记成包住它的矩形。** 两块不挨着的答包住两块的矩形；ValidateRect 盖住整条边的那一段缩掉，只盖中间的包住的不变，
  全盖住的清空。
- **看不见的窗口不记要画的。** InvalidateRect 以后 GetUpdateRect 答 0、没有 WM_PAINT；显示时边框、背景当场画（WM_NCPAINT、WM_ERASEBKGND），
  整个客户区要画，WM_PAINT 里 fErase 是 0。
- **WM_PAINT 不排队。** GetQueueStatus 答 QS_PAINT（新来的也有）；PeekMessage 取走了还在，画完（BeginPaint、ValidateRect）才没有；
  投递的在前（`priority_*` 早就问过：投递的、要画的、计时器）。
- **fErase 是「还得程序自己擦」。** BeginPaint 要擦的先发 WM_ERASEBKGND，窗口过程答 0 就记着没擦：以后的 BeginPaint 不再发
  WM_ERASEBKGND 也报 fErase，ValidateRect 不清，一直到哪次 WM_ERASEBKGND 答了非 0。
- **DefWindowProc 的 WM_PAINT** 就是 BeginPaint、EndPaint：要擦的发 WM_ERASEBKGND，要画的清掉。
- **没声明 DPI 感知的程序** 看到 96：GetDpiForWindow、GetDpiForSystem、LOGPIXELSX/Y 都是 96，IsProcessDPIAware 答 0。
  GitHub 的机器本来就是 96 DPI，分不出 Windows 有没有替程序换算——这一条照的是文档「DPI awareness」：没感知的程序一律按 96 画，
  系统放大。
- 以前就有、一直没对的几道：`screen_dc`（GetDC(NULL) 是 DC、96 DPI、32 位、和屏幕一样大、选着白画刷、ReleaseDC 以后不在）、
  `window_dc`、`paint`、`paint_valid`（没有要画的也给 DC，rcPaint 空的，EndPaint 以后 DC 不在），
  `resize_detail`、`move_detail`（挪了、改了大小的 WM_NCPAINT 是一个区域，WM_ERASEBKGND 的 wParam 是 DC）。

## 决定

**要画的地方**（`base_nt::paint::Update`）：包住要画的那块的矩形、要不要擦、没擦的记号，规矩照上面。窗口记着它，
看得见、有要画的时告诉它那条线程的队列（`Queue::set_paint`）：投递的、输入、WM_QUIT 都没有时生成 WM_PAINT，取走了也不去掉。
InvalidateRect、ValidateRect、GetUpdateRect、RedrawWindow（带矩形、RDW_ERASE）照这个做；SetWindowPos 显示、挪、改大小时整个客户区
要画，边框、背景当场画：WM_NCPAINT 刚显示的给 1，挪了、改了大小的给一个窗口那么大的区域对象（发完删掉），WM_ERASEBKGND 给一个画在客户区上的 DC。

**DC**：GDI 对象表里加 DC、区域两种对象（ExtType 1、4），表能放进、拿掉，空出来的项再用时第几代加 1，旧句柄认不得。
DC 那一项的 UserPointer 指着程序内存里的一块 DC 属性（Wine 的 `DC_ATTR`，192 个字节，gdi32 自己读写颜色、模式），
默认值照文档：白背景、黑字、OPAQUE、MM_TEXT、R2_COPYPEN、斜接限 10 这些；一次要 64 KB 放 341 块，放掉的再用。
底座记着每个 DC 画在哪个窗口（0 是屏幕）、原点在客户区还是整个窗口、BeginPaint 的只画在要画的那块里、选着哪个画刷画笔。
新做的调用：NtUserGetDC、NtUserGetDCEx、NtUserGetWindowDC、NtUserReleaseDC、NtUserBeginPaint、NtUserEndPaint、NtUserInvalidateRect、
NtUserValidateRect、NtUserGetUpdateRect、NtUserDispatchMessage（借来的 user32 只拿 WM_PAINT、WM_SYSTIMER 来）、NtGdiGetDeviceCaps、
NtGdiGetDCObject、NtGdiSelectBrush、NtGdiSelectPen、NtGdiPatBlt（PATCOPY、PATINVERT、DSTINVERT、BLACKNESS、WHITENESS；FillRect 就是选画刷加 PatBlt），
NtUserCallHwnd 的 GetDpiForWindow（96）。DeleteObject 真删 DC、区域。DefWindowProc 的 WM_ERASEBKGND 用类的背景画刷涂，类没有背景画刷答 0。

**窗口的画面**（`base_nt::paint::Surface`）：每个顶层窗口一块，客户区那么大，一个 Windows 像素 4 个字节（B、G、R、不用，
和 CoreGraphics 的 32 位小端、最高字节不用一样摆）；子窗口画在顶层窗口那一块上，裁到 DC 能画的那块和顶层窗口的客户区里。
画过的地方攒着：ReleaseDC、EndPaint 时（不在 BeginPaint 里的画完马上）交给 Mac 窗口。

**上屏**（顾问①③）：客户区视图里铺一个托管 CALayer 的画面视图（托管图层的视图不该有子视图，所以单独一个，Metal 视图在它上面）。
程序线程把画面拷进一块缓冲（`Frames`），做成 `Picture` 交给 Mac 窗口，不等；主线程来拿时用 `CGDataProviderCreateWithData`、
`CGImageCreate`（sRGB、`kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little`）做成 CGImage，设成图层的 contents。
主线程来拿以前又来了新的，旧的直接交还、只摆最新的——画得再快，主线程每转一圈也只做一张。CoreGraphics 放掉换下来的 CGImage 时，
缓冲交还回来；回来的缓冲只补它离开以后变过的那几块（记最近 8 次变过哪里），太旧的、大小不对的整块重拷。

**DPI**（顾问②）：程序没声明感知 DPI（底座还没做声明那一半），一律 96；一个 Windows 像素一个 Mac 点，Retina 上 CGImage 照图层大小放大
（`contentsGravity` 默认的 resize）。

## 量的

本机（arm64 发行版，`mac_window` 测试，各 30 次取中位）：

| | |
|---|---|
| 1920×1080 整块拷进缓冲 | 0.219 毫秒 |
| 只拷变过的 200×100 | 0.0023 毫秒 |
| 头一张从交出到摆上图层（含 CGImage） | 0.30 毫秒 |

整块拷在这台机器上也只要零点几毫秒，可是每帧都整块拷是白费内存带宽；小窗口局部重画（按钮、文字）只拷几千个像素。

## 排除的

- **IOSurface 直接给图层。** 苹果没写明 contents 能收 IOSurface（顾问①）。
- **NSView 的 drawRect 里画。** 要 AppKit 叫我们画，程序线程等主线程；而且图层托管的视图里 AppKit 会自己往图层上画，和我们换的 contents 打架。
- **每次上屏都整块拷、等主线程摆完。** 程序画一下就要等主线程转一圈；改成交出就走、主线程只摆最新的。
- **这一轮就按显示器刷新（displayLink）合并。** 现在主线程每转一圈最多摆一张，CA 自己按刷新提交；真要 displayLink 等有游戏画得比刷新快、
  量出主线程忙不过来再做（顾问③后半，记在没做的）。

## 结果

整轮检查 r327 的数，填在提交说明里。

- 新题 13 道（插进存的答案的），连同以前一直没对的 `screen_dc`、`window_dc`、`paint`、`paint_valid`、`resize_detail`、`move_detail`。
- **Mac 输入从 44 / 44 到 47 / 47**：程序在 WM_PAINT 里 BeginPaint、FillRect 两块（黑、灰）、EndPaint，脚本的新命令 `picture`
  从 Mac 窗口画面图层的 CGImage 上读回白、黑、灰三点，颜色都对——程序画到 Mac 窗口上这一整条线每轮都跑。
- 先写的测试：要画的地方的合并和去掉、没擦的记号、画面的涂色反色异或和裁剪、改大小、缓冲只补变过的；队列的 WM_PAINT（投递的在前、
  取走还在、画完才没有）；GDI 表放进拿掉换代；宿主这一层 GetDCEx、SelectBrush、PatBlt 画进画面、ReleaseDC 以后认不得、InvalidateRect、
  ValidateRect、GetUpdateRect、BeginPaint 的擦背景和 rcPaint；`mac_window` 交两张画面，读回颜色、换下来的交还。

## 没做的

- **按显示器刷新合并上屏**（顾问③后半）：等量出主线程跟不上再做，用 NSView 的 displayLink（macOS 14 起）。
- **程序声明 DPI 感知**（SetProcessDpiAwarenessContext、清单里的 dpiAware）：声明了的给真实 DPI、画面按像素建、图层 contentsScale 跟屏幕。
- **更多画法**：CreateSolidBrush 这些建对象的调用、画笔画线、文字、BitBlt、内存 DC（NtGdiCreateCompatibleDC）、DIB；裁剪区域、
  视口原点（现在 DC 坐标就是像素）。
- **子窗口的要画的地方**：InvalidateRect 父窗口时子窗口跟不跟着要画（WS_CLIPCHILDREN），GetUpdateRgn、区域形状的要画的地方。
- **屏幕 DC 画了看不见**：还没有桌面的画面。
- `activate_default` 这一轮 2025 版又多了开头那条挪鼠标（时机），记进困难地图。
