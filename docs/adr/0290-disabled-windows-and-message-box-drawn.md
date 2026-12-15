# 0290 禁用窗口、控件颜色、父窗口显示时子窗口跟着画：出错框在 Mac 上有字、点确定能关

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0272](0272-mac-events-into-the-input-pipeline.md)（Mac 输入题）、[0276](0276-window-style-close-button-first-click.md)（关闭按钮）、[0277](0277-paint-into-the-mac-window.md)（画窗口）、
  [0286](0286-message-box.md)（出错框）、[0289](0289-regions-and-clipping.md)（区域和裁剪）

## 背景

新一组底座第三轮，这一组的过关线另一半：出错框在真的 Mac 窗口上有字、用户点确定能关掉。ADR 0286 让出错框能弹、能找到、能点，
但只在不开窗口时核对过，画出来什么样没看过。

Mac 输入题（`tools/nt-answers/macinput.c`）加一段：按 M 松开时弹 `MessageBoxW(MB_OK | MB_ICONERROR)`。跑下来出错框在 Mac 上是一片空白、
点主窗口的关闭按钮反倒把主窗口问关了。查出来四个原因：

1. `NtUserEnableWindow` 底座没做：出错框开着时主窗口没被禁用，鼠标、关闭按钮照样给它。
2. DefWindowProc 收到 `WM_CTLCOLORDLG`、`WM_CTLCOLORSTATIC` 这一组答 0：借来的 user32 的对话框拿不到画刷，背景什么也不涂。
3. 父窗口显示时，本来就带 `WS_VISIBLE` 的子窗口不算要画：出错框的字、按钮、图标都是子窗口，一个也没画。
4. 对话框先画、后建 Mac 窗口：建以前画的一直留在画布上，没人交给 Mac。

## 先出题

`tools/nt-answers/w_enable.h`（窗口题，键 `enable_*`），推了两版，2022、2025、两次运行答得一样：

- 第一版 11 道：子窗口拿着焦点时禁用、再禁用、打开、再打开；顶层窗口焦点在子窗口上时禁用、打开；窗口不在；
  `SendInput` 点禁用的子窗口、禁用的顶层窗口；出错框开着时主人禁用没有、谁是活动窗口、计时器 `BM_CLICK` 确定以后。
- 第二版加 9 道：DefWindowProc 对 `WM_CTLCOLORMSGBOX`……`WM_CTLCOLORSTATIC` 答哪个系统颜色的画刷、把 DC 的字色、底色、底的模式改成什么；
  父窗口建的时候不可见、两个子窗口带 `WS_VISIBLE`，`ShowWindow` 父窗口当场发什么、要画的有没有，之后取消息时谁按什么次序画。

看出来的规矩：

- `EnableWindow` 答的是「以前是不是禁用的」（文档写的就是这个，容易记反）。禁用时**每次**都先发 `WM_CANCELMODE`（已经禁用的再禁用也发）；
  真变了才加 `WS_DISABLED`，键盘焦点正好在它上面的拿掉（`WM_KILLFOCUS`，焦点在它的子窗口上的不动），再发 `WM_ENABLE(FALSE)`。
  打开只在真变了时发 `WM_ENABLE(TRUE)`。父窗口禁用，子窗口自己的 `IsWindowEnabled` 还是 1。窗口不在答 0、错误码 1400，`IsWindowEnabled` 也设 1400。
- 点禁用的子窗口：鼠标消息给父窗口（父窗口的客户区坐标），`WindowFromPoint` 答父窗口。点禁用的顶层窗口：什么也不发、前台不换，
  `WindowFromPoint` 照样答它。
- 出错框开着：主人收到 `WM_CANCELMODE`、`WM_ENABLE(0)`，关了收到 `WM_ENABLE(1)`；开着时活动窗口是出错框、焦点在它的按钮上。
- DefWindowProc 的控件颜色：出错框、按钮、对话框、静态控件答 3D 面色（15 号）的画刷，字是窗口字色、底是 3D 面色；
  编辑框、列表框答窗口色（5 号）的画刷，字是窗口字色、底是窗口色；滚动条的字是 3D 面色、底是窗口色，画刷不是哪个系统颜色的。底的模式不动。
- 父窗口显示：当场只有父窗口自己的 `WM_SHOWWINDOW`、激活、`WM_NCPAINT`、`WM_ERASEBKGND`；看得见的子窗口整个客户区记成要画
  （`GetUpdateRect` 答整块），当场不发消息。取消息时父窗口先 `WM_PAINT`，再照 Z 序画子窗口，子窗口的 `WM_NCPAINT`、`WM_ERASEBKGND`
  都在它自己的 `WM_PAINT` 里（BeginPaint 发的）。

## 决定

- 新文件 `base/crates/host/src/calls/enable.rs`：`NtUserEnableWindow`、`NtUserWindowFromPoint`、DefWindowProc 的控件颜色和 `WM_CANCELMODE`
  （文档「WM_CANCELMODE」：DefWindowProc 放开鼠标捕获，抓着的是它就放）。
- `base_nt::window::Windows`：找一点上的窗口时禁用的子窗口不算、落在父窗口上，禁用的顶层窗口照样算；加 `window_at`（看整个窗口矩形，WindowFromPoint 用）。
- 鼠标：顶层窗口禁用了的，按键和挪都不送（文档「Window Features」的 Disabled Windows：禁用的窗口收不到用户的键盘鼠标输入）。
- Mac 的关闭按钮点在禁用的窗口上：不发 `SC_CLOSE`，把它拥有的、看得见又能用的窗口（出错框）的 Mac 窗口摆到最前。只动 Mac 那一边，
  不发 Windows 的消息；用户点主窗口时一眼看到先要答哪个。
- 控件颜色照答案；滚动条的画刷真 Windows 是 3D 面色和 3D 高光交错的棋盘格，底座还没有图案画刷，先用这两个颜色的平均做一个纯色的、只建一次。
- 要画的记录（`base_nt::paint::Update`）加 `frame`：父窗口刚显示时看得见的子孙窗口整个客户区要画、要擦、边框也要画；
  BeginPaint 和 DefWindowProc 的 WM_PAINT 先发 `WM_NCPAINT`，再擦背景。
- 顶层窗口的 Mac 窗口刚建好时，之前画好的整张交上去（`present_all`）。
- Mac 输入题的脚本加两条命令：`dialog`（最新建的那个窗口的标题、画面上有没有字）、`click x y`（在最新建的那个窗口的客户区点一下）。
  出错框摆在屏幕哪里是借来的 user32 照屏幕大小排的，所以点的是框里的位置；确定按钮的位置由题里另一条线程打到 stderr，不进期望。
  点完把光标挪回主窗口的 (13,12)，后面打的光标位置和屏幕多大无关。

## 结果

- 窗口题新加的 20 道全对，695 / 816 → 715 / 836，老题没有新错。
- Mac 输入题 74 / 74 → 81 / 81：出错框的 Mac 窗口标题是「Keainie box」，画面上有字；点确定，`MessageBoxW` 答 1，主窗口接着收到按键、关闭。
  把出错框的画面存成图看过：灰底、黑字「Something went wrong.」、确定按钮带焦点虚线框。**左边的错误图标没有**（见下）。
- 测试：`base_nt` 的找一点上的窗口加禁用的子窗口、新的 `the_window_under_a_point`；宿主 `disabled_windows_follow_windows`
  （答以前是不是禁用的、每次 WM_CANCELMODE、变了才 WM_ENABLE、窗口不在 1400、WindowFromPoint 落到父窗口）。故意把答案改反，测试抓到了。

## 没做的

- 出错框的错误图标：`MB_ICONERROR` 是借来的 user32 用 `LoadIcon(NULL, IDI_HAND)` 装的，图标资源和 ADR 0287 的光标资源一样还对不上，记进困难地图。
- 滚动条的棋盘格画刷（等图案画刷）。
- 点禁用的主窗口（不是关闭按钮）时真 Windows 会让出错框闪一下、响一声，没出题，没做。
