# 0289 区域和裁剪：区域对象、DC 的裁剪、存起来再恢复、要画的区域、ExtCreatePen、鼠标捕获照真 Windows

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0277](0277-paint-into-the-mac-window.md)（画窗口、要画的地方）、[0281](0281-memory-dc-bitblt.md)（内存 DC、BitBlt）、[0283](0283-lines.md)（线）、
  [0286](0286-message-box.md)（出错框、自带的类）、[0287](0287-cursor-and-icon.md)（光标、图标）

## 背景

新一组底座第二轮（上一组过关线剩下的：区域和裁剪、ExtCreatePen、SetCapture）。真程序常见的几件事以前在底座上都不行：

- 换皮肤的窗口用 `CreateRoundRectRgn`、`CombineRgn` 拼形状；画控件时 `IntersectClipRect`、`ExcludeClipRect`、`SaveDC`、`RestoreDC`；
- `BeginPaint` 的 DC 只该画在要画的那几块里（以前要画的地方只记一个矩形）；
- 拖滚动条、拖窗口里的东西靠 `SetCapture`；画虚线、粗线的程序用 `ExtCreatePen`。

以前这些系统调用底座都答还没做，区域只有窗口自己用的一个矩形。

## 先出题

`tools/nt-answers/w_region.h`（窗口题，前缀 `Window/`，键 `rgn_*`、`clip_*`、`update_rgn_*`、`capture_*`、`extpen_*`、`edge_*`），推了两版：

- 第一版 158 道：区域对象（反着的、空的、坐标很大的、合起来的五种、合法不合法、`GetRegionData`、`PtInRegion`、`RectInRegion`、
  `ExtCreateRegion`、椭圆、圆角矩形、多边形两种填法）、画区域（`FillRgn`、`FrameRgn`、`InvertRgn`、`PaintRgn`、视口原点）、
  DC 的裁剪（新的 DC、`SelectClipRgn`、`ExtSelectClipRgn` 五种和区域是 NULL、`IntersectClipRect`、`ExcludeClipRect`、`OffsetClipRgn`、
  `SaveDC`、`RestoreDC`、视口和窗口原点、`SetMetaRgn`、换位图、线、`BitBlt`、`StretchBlt` 被裁）、真窗口（`WS_CLIPCHILDREN` 的系统区域、
  `BeginPaint` 的系统区域、`GetUpdateRgn`、`InvalidateRgn`、`ValidateRgn`）、鼠标捕获、`ExtCreatePen` 的合法不合法和画出来、user32 画的框。
- 第一版有几道一行 printf 里放了两个会改错误码的调用：mingw 从右往左算参数，错误码不可靠。第二版分开取，
  加坐标上限、可写的 `RectInRegion`、`ExtCreateRegion` 头不对的六种、椭圆 26 种、圆角矩形 17 种、`IntersectClipRect` 答几的五种情况，一共 202 道。

看出来的规矩（2022、2025、两次运行答得一样）：

- `CreateRectRgn` 的坐标要在 [-0x8000000, 0x7FFFFFF] 里（28 位），出了答 0、不设错误码；反着给的摆正。
- 合起来的排法是分带：上下挨着、横线一样的带并起来；`CombineRgn` 合法 0、6 答 ERROR 设 87，区域不认得答 ERROR 设 6，`RGN_COPY` 第二个是 NULL 没事。
- `GetRegionData` 没给地方答 32 + 16n，给小了答 0、设 87；`RectInRegion` 先把矩形摆正写回去，写不进去（只读内存）答 0。
- `ExtCreateRegion`：字节数放不下头和那么多矩形、两个以上矩形时头不是 32 字节的答 0，**都不设错误码**；只有一个矩形时头的大小不看；种类 0 也行。
- 多边形在整数点上取样，每行上边算、下边不算，[ceil(左), ceil(右))；`FrameRgn` 的边按 3×3 方块算（斜着挨着洞的点也算边）。
- 椭圆、圆角矩形：外框右下各少 1，**不是真的椭圆**：比同样大的椭圆削得多，有的行左右差一格（`(0,0,10,10)` 第 1 行是 1..6）。
- DC 的裁剪：`SelectClipRgn`、`ExtSelectClipRgn` 答「真能画的那块」（看得见的 ∩ 裁剪）的种类；还没有裁剪时 `RGN_AND` 就是拷一份，
  `OR`、`DIFF`、`XOR` 拿整个 DC 当底；裁剪区域不夹到表面；**`IntersectClipRect` 不管交出来是什么都答 3**，
  **`ExcludeClipRect` 去光了答 1、别的都答 3**（剩一个矩形也是 3）；`ExtSelectClipRgn(NULL, AND)` 答 0 不设错误码。
- `SaveDC` 答 1、2、3…；`RestoreDC(-1)` 恢复最后一份，给几就恢复第几份、它和后面的都丢掉；0、比存的多、一份都没存的答 0、设 87；恢复画刷和原点。
- 裁剪记在设备坐标里，`GetClipBox` 答逻辑坐标；`SetMetaRgn` 后 `GetMetaRgn` 有、裁剪清掉。
- 真窗口：`WS_CLIPCHILDREN` 的系统区域去掉子窗口；`BeginPaint` 的系统区域就是要画的那几块，`GetClipBox` 答 3、`GetClipRgn` 答 0。
- 鼠标捕获：`SetCapture` 答原来的，同一个窗口再抓也发 `WM_CAPTURECHANGED`；别的线程 `GetCapture` 答 0；抓着时光标在同一线程别的窗口上，
  消息给抓着的窗口、坐标是它的客户区坐标；隐藏不放开，销毁放开不发消息；`ReleaseCapture` 没抓着也答 1、不发消息。
- `ExtCreatePen`：`OBJ_EXTPEN` 是 11，`GetObject` 要 28 + 4n 字节；化妆笔宽只能是 1、画刷只能实心；`PS_ALTERNATE` 只给化妆笔；
  `PS_USERSTYLE` 要 1～16 段、别的样式给了段答 87；`PS_NULL` 答的是一支普通笔；化妆笔的虚线单位 3 点，几何笔的单位是宽；
  平头、方头、圆头的长短照答案。

## 决定

**纯算法在 base_nt**（不碰 Mac）：

- `base_nt::region`：`Region` 是分带排好的矩形；合起来五种、挪、点在不在、和矩形有没有重叠、种类、外框；`frame`（方块缩）；
  `polygons`（精确的有理交点、两种填法）；`round_rect`（下面说）。
- `base_nt::paint` 的 `Update`（要画的地方）从一个矩形改成区域。
- `base_nt::gdi` 加 `ExtPen`（校验照答案）、系统颜色的笔；`base_nt::line` 的笔加自定的虚线段、几何笔（平头、方头画成四边形，圆头走宽线）。
- `base_nt::window` 的焦点加捕获。

**宿主**：`calls/paint/clip.rs` 新文件，接区域对象的系统调用、画区域、DC 的裁剪、`SaveDC`、`RestoreDC`、原点的换算；
`BitBlt`、`PatBlt`、`StretchBlt`、画线、画图标改成经「被裁的目标」写：没有裁剪的照以前整块写，有裁剪的按像素判断；
`BeginPaint`、`WM_ERASEBKGND` 的 DC 是几块的话限在要画的区域里；`SetCapture`、`ReleaseCapture`、`GetGUIThreadInfo` 的捕获、
鼠标消息先给抓着的窗口；`ExtCreatePen`。

**椭圆还没拟合出来**：试了三条路都不通（真椭圆在像素中心或整数点取样、Bezier 折线填充、Zingl 的整数椭圆），
`(0,0,10,10)` 那种左右不对称的行和 `(12,8)` 的角说明真 Windows 不是一个真椭圆。这一轮先用两个量调过的椭圆
（半轴少 0.8、圆心往里挪 0.4，在像素中心取样）：43 种对 31 种，别的差一格。答案都在表里，记进困难地图。

## 结果

- 题：新的 202 道对 187 道。没对上的：椭圆、圆角矩形 12 道（差一格）、`MM_ANISOTROPIC` 的裁剪缩放 1 道、user32 画的勾和叉 2 道（借来的 user32 画法）。
- 先写的测试：base_nt 的 region 7 个（合起来、分带、方块缩、多边形两种填法、圆角矩形对上的那些，都拿真 Windows 的答案当期望），
  `Update` 挖洞的；宿主 `regions_and_clipping_follow_windows`（合起来、内存 DC 挖洞裁剪画图、`GetClipRgn`、`SaveDC`、`RestoreDC`、
  视口原点、鼠标捕获、删区域）。故意把「被裁的目标」写回去那一行改坏，测试抓到了（洞里被涂上）。
- 画图都改成经「被裁的目标」以后量了前后（`tools/base-bench/compare.py`，底座 x86_64，交替 7 轮中位数，纳秒）：
  `BitBlt_dib_1080p` 1259525 → 1259188（1.00）、`StretchDIBits_540to1080` 1880788 → 1835500（0.98）、`LineTo_dib_1080p` 2105856 → 1989038（0.94）、
  `TextOut_dib_1080p` 7753775 → 7782300（1.00），没有裁剪时不变慢。
- 同一次量里几个系统调用本身的项动了：编号不存在的 39 → 43、等已经触发的事件 61 → 67、复制再关句柄 110 → 118，这一轮没碰这几条路
  （派发、句柄、等待）。做了对照：改以前的代码只往名字表多塞一项什么都不做的，交替各 9 次：编号不存在的 39.9 → 42.3、`NtSetEvent` 61.7 → 66.0、
  复制再关句柄 113.5 → 122.5，改以后的 45.0、62.6、127.0 在这个范围里，是代码排布的噪声（几纳秒的项对排布敏感），不是改动。
- 窗口 508 / 614 → 695 / 816（新加 202 道，新对 187 道，没有新错）；整卷 2078 / 2137、按调用 63 / 73、三角形 12 / 12、小游戏 47 / 47、
  Mac 输入 74 / 74、管道 20 / 20、真程序 46 / 47、经运行时 ntdll 的测试 7 / 7 不变，棘轮过。

## 没做、以后

- 椭圆、圆角矩形的真算法（答案 43 种都在 `tools/nt-answers/window/`）。
- `MM_ANISOTROPIC`、`MM_ISOTROPIC` 的缩放（裁剪和画都还只认原点）；`ExtCreateRegion` 带变换的。
- 几何笔的拐角（`PS_JOIN_*`）、圆头只走了宽线；阴影线画刷当实心画。
- user32 画的勾、叉（Marlett 那几个字形）。
