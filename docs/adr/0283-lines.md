# 0283 画线：CreatePen、MoveToEx、LineTo、Polyline、PolylineTo、Rectangle 照真 Windows

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0281](0281-memory-dc-bitblt.md)（内存 DC、位图、BitBlt）、[0282](0282-stretch-blt.md)（缩放拷贝）

## 背景

老程序、启动器、设置窗口的框线、分隔线、表格线，软件渲染的网格，都是选一支笔再 `MoveToEx`、`LineTo`、`Polyline`、`Rectangle` 画的。
以前底座这几样都答「还没做」：`NtGdiCreatePen`、`NtGdiMoveTo`、`NtGdiLineTo`、`NtGdiPolyPolyDraw`（Wine 的 gdi32 的 `Polyline`、`PolylineTo`、
`PolyPolyline` 都走它）、`NtGdiRectangle`。Codex 的 T-299（画线题稿）还没交，照「不等调研」自己出题。

顾问看过 0282 以后提了一条：底座里还没有字，出错框是空的，比线和框要紧；画线这一轮做完，下一组底座做字（记进手册的下一步）。

## 先出题

`tools/nt-answers/w_line.h`（`window.c` 里 `probe_stretch()` 以后调 `probe_line()`），在 64×24 的兼容位图上画（白底），读回来：
细线打画到的点（两位十六进制，先 x 后 y），粗线、虚线、框打一行行的样子。两版，都推去真 Windows 2022、2025 跑，两版答得一字不差，18 行：

- `line_octants_a`、`_b`：从 (8, 8) 往 28 个方向画：横竖斜，一步正好落在两点正中间的（6 比 1、2 比 1），7 比 3 的。
- `line_position`、`line_polyline`：当前位置、一点长的线、接着画的拐角（R2_NOT 看画几次），Polyline、PolylineTo 动不动当前位置，0 点、1 点。
- `line_rop2`：红笔在白底、黑底上的八种二元光栅操作。
- `line_wide`、`line_wide_more`、`line_wide_zero`、`line_wide_bend`、`line_wide_even`：宽 0、2、3、4、5 的横线、竖线、斜线，长度是零的，折线拐角。
- `line_styles`、`line_styles_more`、`line_dash_restart`：四种虚线在 OPAQUE、TRANSPARENT 下，接着画、MoveToEx 以后、重新选笔以后节拍从哪接，宽 2 的虚线，空笔。
- `line_color`：红笔、DC 笔（SetDCPenColor）。
- `line_rectangle`、`line_rectangle_wide`、`line_rectangle_even`：边框画在哪、里面用画刷、反着给、1×1、2×2、空画刷、空笔，宽 2、3、4 的笔，PS_INSIDEFRAME。
- `line_clip`：一截在位图外面的线，看得见的点和整条画在里面时比。

第一版的缓冲 400 个字节，`line_rectangle_wide` 打到一半截断了；第二版改成 1200，加了虚线什么时候从头来、Rectangle 虚线边框的方向、
长度是零的粗线、粗折线拐角、偶数宽。第二版推上去就照第一版的答案开写，一轮只等了一次。

## 真 Windows 答的

- **细线**：主方向（走得多的那个）一步一点，另一个方向取最近的那一点；**正好在两点正中间时取坐标小的那边**（往上、往左，八个方向都这样，
  不是「往起点那边」）；终点不画。一截在外面的线，看得见的点和整条画在里面时一样。`LineTo` 到当前位置什么也不画、答 TRUE。
- **当前位置**：`LineTo` 以后在终点，`MoveToEx` 答以前的位置；`Polyline` 不动它，`PolylineTo` 挪到最后一点。`Polyline` 少于 2 点答 FALSE，
  `PolylineTo` 0 点答 TRUE。连着的 `LineTo` 拐角那一点只画一次（每段不画终点）。
- **二元光栅操作**：和文档「Binary Raster Operations」的表一样（红笔异或白是青，与是红……）。
- **虚线**（宽 1）：PS_DASH 画 18 空 6，PS_DOT 画 3 空 3，PS_DASHDOT 画 9 空 6 画 3 空 6，PS_DASHDOTDOT 画 9 空 3 画 3 空 3 画 3 空 3。
  OPAQUE 时空的那几点画背景颜色，TRANSPARENT 不动。**接着 `LineTo` 时节拍接着走**，重新选同一支笔也接着走，`MoveToEx` 以后从头来。
  宽大于 1 的虚线画成实线（文档「CreatePen」）。
- **粗线**：两头是圆的，终点也盖住；宽 3 横线是十字的端点，宽 5 竖线是圆的；偶数宽的往左、往上多半格（宽 2 横线盖上面一行和自己这一行）；
  长度是零的画一个圆点；折线拐角只画一次。偶数宽、斜着的两边不对称，看得出是先把轮廓的顶点取整再填。
- **Rectangle**：右、下边不含（边框画在 左…右-1、上…下-1）；细笔的边框是四段线，**从右上角起往左、逆时针一圈**，虚线节拍从头来；
  里面用画刷填 [左+1, 右-1)×[上+1, 下-1)；1×1 的什么也不画，2×2 的只有边框；反着给的摆正；空画刷不填；
  空笔时填 [左, 右-1)×[上, 下-1)（文档「Rectangle」说的「少一个像素」）。粗笔的框是**方角**的一圈，盖住中线两边 宽/2、(宽-1)/2；
  PS_INSIDEFRAME 的整圈缩在矩形里面，矩形比笔还窄的整块涂笔的颜色，宽是 0 的什么也不画。

## 决定

- 纯算法 `base_nt::line`：二元光栅操作换成三元操作码（`ternary_of`，和 BitBlt 走同一个 `ternary`）；细线 `walk`（只走主方向落在能画的那块里的
  那几步，从 -20 亿画到 20 亿的线也只走看得见的）；虚线节拍；粗线 `wide`；`rectangle`。
- **画线先记横条再画**（`Plot` 记下一段段 `Span`，照次序画）：画到窗口画面、底座的位图时直接改；画到程序内存的 DIB 时只读写那几段。
  第一版照 0281 的路先把外接矩形整块读出来、画好再写回去，1080p 上一条斜线要读写 8 MB（见「量的」）。
- 粗线：像素中心离线段不超过 宽/2 - 0.25 的都画（奇数宽线在像素中心上，偶数宽的往垂直方向的左、上挪半格），一行行算出盖住的那段，
  整条折线的横条按行合起来再画，拐角不重复画。这是试出来最接近的一种：宽 3 横线、宽 5 竖线、长度是零的、拐角、偶数宽的框一点不差，
  别的差几点（见「没做的」）。
- 宿主（`paint/bitmap/line.rs`）：当前位置在 DC 属性第 28 个字节（gdi32 的 `GetCurrentPositionEx` 直接读），二元光栅操作、背景模式也在 DC 属性里；
  虚线走到第几点记在底座的 DC 里（`Dc::dash`），`MoveToEx` 清零。DC 笔的颜色读 DC 属性（`SetDCPenColor` 走 `NtGdiGetAndSetDCDword`，0281 做了）。
  `NtGdiPolyPolyDraw` 先做折线和 PolylineTo，多边形、贝塞尔说一次「还没做」、答 0。

## 排除的

- 照 Wine 的 dibdrv：它每次 `LineTo` 都把虚线节拍从头来（`reset_dash_origin`），真 Windows 接着走。Wine 的源码只当接口线索。
- Bresenham 的老写法（误差项从 dx/2 起）：正好一半时往起点那边走，往左上画的几条和真 Windows 差一点。
- 粗线拿一个笔头形状沿着细线的点盖章：宽 3 斜线每行 3 点，真 Windows 是 4 点。
- 粗线用真正的圆（半径 宽/2）：宽 3 横线上下两行头上各多两点；半径 宽/2 - 0.25 最接近。

## 量的

`tools/base-bench/bench.c` 加「LineTo_dib_1080p」：1920×1080 的 32 位 DIB section 上 64 条从左边斜着画到右边的细线（每条盖住整张图，最难的情形），
一次 64 条，一批 20 次。

| 做法 | 64 条 | 一条 |
|---|---|---|
| 外接矩形整块读写（第一版） | 27.12～27.17 毫秒 | 0.42 毫秒 |
| 只读写画到的横条 | 2.32～2.38 毫秒 | 36 微秒 |

快十一到十二倍。窗口画面、底座的位图本来就直接改，不受影响。

## 结果

整轮检查（r334，和 r333 比）：窗口 412 / 441 → 426 / 459，新对 14 道（细线 28 个方向、当前位置、折线、二元光栅操作、四种虚线、
虚线什么时候从头来、颜色、裁剪、三种框、长度是零的粗线、粗折线拐角），没有新错；对不上的 4 道都是粗线的几点（`line_wide`、`line_wide_more`、
`line_styles_more` 里宽 2 那一行、`line_wide_even`）。整卷 2046 / 2107、按调用 62 / 72、三角形 12 / 12、小游戏 47 / 47、Mac 输入 62 / 62、管道 20 / 20、
真程序 46 / 47、经运行时 ntdll 的测试 7 / 7 不变，棘轮过；底座测试、clippy 两种架构都过。

先写的测试：`base_nt::line` 9 个（二元光栅操作的表、17 个方向的点、裁掉一截、很长的线只走看得见的、虚线节拍和接着走、宽 3 横线宽 5 竖线、
长度是零的圆点、粗折线拐角、各种框和虚线边框的方向，都拿真 Windows 的答案当期望）；宿主测试 `lines_follow_windows`（LineTo、MoveToEx 答以前的位置、
R2_NOT、虚线和 OPAQUE、Polyline、PolylineTo、Rectangle、空笔、宽 3）。

## 没做的

- 粗线的确切几点：真 Windows 是把轮廓（中间一条加两头的圆）的顶点取整再填。宽 4 横线、宽 3 斜线、宽 2 横线头上、偶数宽的竖线斜线还差几点
  （窗口题 4 道）。下一步：拿 6 组实测拟合轮廓多边形（圆用几个顶点、怎么取整、填的时候边上的点算不算），记在困难地图。
- 拐角的样子（PS_JOIN_*）、端点的样子（PS_ENDCAP_*）、`ExtCreatePen`、用户自定的虚线（PS_USERSTYLE）、PS_ALTERNATE。
- 多边形（`Polygon`、`PolyPolygon`）、贝塞尔、`Ellipse`、`RoundRect`、`Arc`、`Pie`、`Chord`。
- 坐标变换（SetMapMode、SetViewportOrgEx 这些）以后的线；裁剪区域（SelectClipRgn）。
- 画刷只认实心的；带花纹的画刷、位图画刷填 Rectangle 里面还不填。
