# 坐标给到 32 位的边上（B180）

程序把窗口摆到 2147483647，底座开发版当场中止，发布版绕到另一头去。[minpos](../../tools/nt-answers/minpos.c) 带 `--normal`
两种位数都停在 `nt/src/window.rs` 的 `window.left + x`。这是一类：窗口、客户区、边框、滚动条、菜单、裁剪、画图，凡是拿程序给的数做加减的都一样。

## 真 Windows 怎么办

2025 上问了五份题，两种位数答得一字不差。

| 谁给的 | 真机怎么收 | 题 |
|---|---|---|
| SetWindowPos、MoveWindow、DeferWindowPos、CreateWindow | 位置收进 [-32768, 32767]，宽高收进 [0, 65535]，说了不挪、不改大小的那样不收 | farpos 的 make_*、move_* |
| 窗口过程在 WM_WINDOWPOSCHANGING 里改的、SetWindowPlacement | 不收；右边、下边停在 2147483647，消息里报的宽高还是原数 | minpos 的 normal_1_1_* |
| ClientToScreen、MapWindowPoints、AdjustWindowRect、GetClientRect | 照 32 位绕圈答 | farpos 的 calc_*、map_* |
| 区域、裁剪 | 出了 ±2^27 答失败；CreateRectRgn 还给错误码 87 | farpos 的 rgn_*、clip_* |
| DC 原点、FrameRgn 的宽 | 只留低 28 位 | farpos 的 clip_*、farshape 的 frame_* |
| 滚动条范围 32 位装不下 | 没有滑块，页照绕回来的量夹 | farpos 的 bar_0_*、bar_1_* |
| 窗口过程说最小 1×1 | 建的时候留下两边边框，以后留下标题栏和按钮的地方（全套按钮 136×39） | leastsize |

## 改法

矩形的加减都走 [`Rect`](../../base/crates/nt/src/metrics.rs) 的几个方法（`sized`、`moved`、`seen_from`、`shrunk`、`grown`）和
`plus`、`less`、`coord`：过头的停在边上。交给程序看的那几样照真机绕圈，写明在那一处。换的地方拿
`cargo clippy -- -W clippy::arithmetic_side_effects` 列出来一条条看过；没有把它开成常设检查，剩下的几百处是下标和有界的小数。

顺着随机题另外修的：

- 画面照窗口多大就要多大，65535 见方要 16 GB。现在每边最多 16384、一共不过 2^27 点，从左上角留起。
- FrameRgn 的边框宽给 20 亿要一步步走 20 亿步，改成成倍地缩。
- 很高的斜形状拿去裁剪只算画面上下各 65536 行。椭圆高过一千来万行的不肯，同真机。
- TileWindows 一扇能排的都没有时除以零（补丁 0821）；CascadeWindows 的大小和回头的地方也不对，一起照真机改。
- DrawText 同时要两种省略号、窄得放不下时断言失败（补丁 0822）。

## 改前改后

| 题 | 行 | 改前 | 改后 |
|---|---|---|---|
| minpos --normal | 32 | 中止 | 32 |
| minpos | 32 | 26 | 32 |
| farpos | 427 | 中止 | 402 |
| farshape | 142 | 中止 | 116 |
| cascade | 457 | 189 | 457 |
| leastsize | 155 | 53 | 155 |
| [farfuzz](../../tools/nt-answers/farfuzz.c)，24 段 | 24 | 0 | 24 |

farfuzz 是固定种子的随机题，24 段、每段 700 步，拿边上的数喂窗口、菜单、滚动条、区域、画图和 DrawText。登记的是头 16 段。
答案是我们自己的要求，不是真答案：真 Windows 上问过一回，头 11 段里第 1 段卡住（一亿行的多边形，那步后来改小了）、第 9、10 段自己也没掉。

## 没学的

- InvalidateRect 给到极值（dirty_*，10 行）：真机绕圈以后少失效一块，甚至一点不失效。我们多画，不少画。
- SetWindowPlacement 给反过来的矩形（place_*，15 行）：真机的客户区高会答成二十亿，照不照都是坏的。
- 字号大过几万（font_*）：真机的 GetTextMetrics 失败，我们照样给出数。从多大起失败没问。
- 很扁、很高的椭圆，端点差几个到几百个像素；65535 见方的窗口真机一点也画不上，我们画得上左上角那块。

## 快慢

取消息、InvalidateRect 到 EndPaint、PatBlt、BitBlt、Rectangle、GetClientRect、ClientToScreen、MoveWindow、ScrollWindowEx、CombineRgn、FrameRgn、SetScrollInfo 改前改后各量三遍取最好的，差都在一成以内（空取消息 1.0 微秒，前后一样）。
