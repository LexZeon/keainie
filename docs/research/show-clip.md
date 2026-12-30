# 显示和移回屏幕时，子窗何时画边框和背景（B221）

[真 Windows 2025 的 movepaint 答案](../../tools/nt-answers/movepaint/windows-2025.tsv)同时记录
当场收到的消息、欠画区、像素和随后取到的消息。[原题](../../tools/nt-answers/movepaint.c)中
`fresh` 表示显示后还没取消息，`none` 保持位置和大小不变。看第一次 WM_PAINT 以前，孩子的背景已经是什么颜色，
再看 BeginPaint 是否还会发 WM_NCPAINT 和 WM_ERASEBKGND。E 是背景色，问号是没认出的颜色。

| 题 | 取消息以前 | 取消息时 |
|---|---|---|
| MovePaint/fresh_plain_none | 父窗能画进孩子，采样 EEE-EEE | 两个孩子各自画边框、擦背景 |
| MovePaint/fresh_clip_none | 父窗带 WS_CLIPCHILDREN，采样仍是 EEE-EEE | 两个孩子都只画客户区 |
| MoveKid/fresh_plain_none | 外层窗口已经显示，单独显示中间一层 | 中间层、最里层都画边框、擦背景 |
| MoveKidClip/fresh_plain_none | 外层裁子窗，仍欠整个客户区 | 只有最里层还要画边框、擦背景 |

第一组也见 [Window/enable_show_now、enable_show_pump](../../tools/nt-answers/window/windows-2025.tsv)。
旧底座把所有孩子的边框和背景都留到 BeginPaint。第二组的三个子窗采样点是问号。
现在[记重画区](../../base/crates/host/src/calls/paint.rs)时沿裁剪的父子关系收集当场要擦的孩子。
遇到父窗会画入子窗的，仍往下标记欠画区，停止收集。等[父窗画完](../../base/crates/host/src/calls.rs)
再查孩子是否还在、可见、仍属这棵树。发消息时已经放开窗口表的锁。客户区仍欠着，取消息时画。
带 SWP_DEFERERASE 的下一次摆窗继续推迟擦除，原题 fresh_clip_move_defer 同时核对像素和后续消息。

单独显示普通孩子时，在把新露出的部分加进去以前查同线程父弹窗是否裁子窗、是否已欠整个客户区。
带 WS_CLIPSIBLINGS 建窗的另有 farchild 的 ready 作依据。没有把父窗仅欠一角的情况也改掉。
[补题](questions-for-windows.md#self-a-028b221)区分父窗重标整块、只欠一角、连续两层裁剪和擦背景里藏起孩子，等真机核对。

另看 MovePaint 和 MoveKidClip 的 kid_plain_partly_off_back。子窗原来就欠 58×38，
父窗移出 60 列再回来，孩子露出 46 列。真机 WM_NCPAINT 给 1。原先只传新露出的区域，
现在分重画区时先看孩子本来的欠画区是否已盖满客户区。没有旧账的仍只欠新露出的 46×38。

## 先测后改

[宿主入口测试](../../base/crates/host/tests/windows.rs)用两种显示次序，各试带和不带裁剪，检查隐藏窗、孙窗、
首次显示和 BeginPaint 分别收到的消息及留下的矩形。移回屏幕的测试先验原先干净的孩子，再验已欠整块的。
两次改动前分别失败，133 和 20 是两条消息的十进制编号，251920440 是当次的区域句柄。

~~~text
assertion `left == right` failed: 单独显示 false，裁子窗 true
  left: []
 right: [133, 20]
  left: Some(251920440)
 right: Some(1)
~~~

## 单屏无头复测

从 73993d80c 起，x86_64 调试版配本线 rt。movepaint 原卷 549/580，先改显示 560/580，再改整框 562/580。
余下 18 行都是 clean_calc100、200、300。子窗位置和欠画区究竟哪一处动了，仍等 [framefollow](questions-for-windows.md#gap-ab221)。

三轮各 580 个不同题名。按题名核对，新增 6 行 fresh_clip、5 行 MoveKidClip/fresh_plain 和两行 kid_plain_partly_off_back，没有丢掉原来答对的行。
另用 i686 编 movepaint，去回车后与 64 位的输出逐字相同。这里只用了一份真机卷。
新题 showclip 两种位数各跑 48 组，也逐字相同。底座输出摘录如下，不能当真机答案。

~~~text
ShowClip/000_0 P.nc* P.erase P.changed | visible=1 owed=111 | P.paint C.paint C.nc* C.erase G.paint G.nc* G.erase
ShowClip/100_0 P.nc* P.erase C.nc* C.erase P.changed | visible=1 owed=111 | P.paint C.paint G.paint G.nc* G.erase
ShowClip/100_2 P.erase C.nc* C.erase C.changed | visible=1 owed=111 | P.paint C.paint G.paint G.nc* G.erase
~~~

合跑输出为题、得、当时的底。只抬 movepaint 下限。shape 两种位数各差一行，和 fixtree、
gap-b 记录相同。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，
Shape/abroad 的窗口操作失败，未验证跨进程。没有看实屏，也没跑实际应用。

~~~text
shape.c	24	25
shape.c	22	23
movepaint.c	562	549
updateclip.c	12	12
repaint.c	434	434
mixpaint.c	150	150
ncclip.c	261	261
reshape.c	183	183
taskpaint.c	60	60
taskpaint.c	60	60
~~~

在带 rt、MinGW 和 timeout 的 Mac 仓库根，空 target-cx，复跑原卷并加跨进程题。
night-tools/small.sh 打印计数，须逐行看得分是否达底。farchild 的下限为 0，另对照两份真机答案看 ready、create、change 和 hang。

~~~bash
set -eu
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/show.XXXXXX")"
bash night-tools/small.sh movepaint.c updateclip.c repaint.c mixpaint.c ncclip.c reshape.c taskpaint.c shape.c farchild.c
rmdir "$KEAINIE_HOME"
~~~
