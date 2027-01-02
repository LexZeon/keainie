# 0280 无边框全屏：GetWindowLong、SetWindowLong、显示器、摆位、置顶照真 Windows，Mac 窗口跟着换样式、藏菜单栏和 Dock

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0276](0276-window-style-close-button-first-click.md)（Mac 窗口照 Windows 样式建）、[0277](0277-paint-into-the-mac-window.md)（画到 Mac 窗口上）、
  [0279](0279-quit-asks-the-program.md)（应用委托）

## 背景

游戏和播放器切「无边框全屏」，常见的写法是这样（很多程序、引擎都这么写，文档里各个函数都有）：

1. `GetWindowLong(GWL_STYLE)` 读样式，`GetWindowPlacement` 记下原来的位置；
2. `MonitorFromWindow`、`GetMonitorInfo` 拿窗口所在显示器的矩形；
3. `SetWindowLong(GWL_STYLE)` 去掉 `WS_OVERLAPPEDWINDOW`；
4. `SetWindowPos(HWND_TOP, 显示器矩形, SWP_NOOWNERZORDER | SWP_FRAMECHANGED)`。

切回来时把样式加回去，`SetWindowPlacement`，再 `SetWindowPos(SWP_FRAMECHANGED)`。

以前底座这几样都没做：GetWindowLong 一律答 0，SetWindowLong、GetWindowPlacement、SetWindowPlacement、GetMonitorInfo、
MonitorFromWindow 都没有。程序拿不到显示器的大小，样式也改不掉。另外：

- 系统调用只答 32 位（eax），`GetWindowLongPtr(GWLP_USERDATA)` 这种 64 位的值高一半丢了。
- Mac 窗口建好以后样式就定了，程序去掉标题栏，Mac 那边还有。
- 程序盖满屏时，Mac 的菜单栏和 Dock 还压在上面。
- 置顶（`WS_EX_TOPMOST`）没做。

顾问在 0276 那一轮提过：无边框全屏单独做一轮。

## 先出题

`tools/nt-answers/w_fullscreen.h`，接在 window.c 后面，算分的 27 道：

- GetWindowLong 读三种窗口的样式、扩展样式（`long_style`），各个位置（`long_fields`），GWLP_USERDATA 的设和读、错误码（`long_user`），
  类给的多出来的字节（`long_extra`），不对的位置、不在的窗口（`long_bad`）；SetWindowLong 改扩展样式里的置顶（`long_exstyle`）。
- SetWindowPos 的 HWND_TOPMOST、HWND_NOTOPMOST：带主人的弹出窗口（`topmost`），一个孤立、看不见的窗口置顶、再置顶、取消、再取消（第二版加的四道）。
- 显示器：MonitorFromWindow、GetMonitorInfo 两种大小（`monitor_info`、`monitor_sizes`），屏幕外的点和矩形照三种标志（`monitor_from`）。
- GetWindowPlacement、SetWindowPlacement 和它们的 length（`placement`、`placement_length`）。
- 切过去、切回来整个走一遍，每一步窗口收到什么、之后的样式、位置、大小（`full_style`、`full_cover`、`full_placement`、
  `full_back_style`、`full_back_placement`、`full_back_frame`），一开始就盖满屏的弹出窗口（`full_popup`）。
- 建窗口时发不发 WM_SIZE、WM_MOVE（第三版加的 `create_size_*` 四道：看得见的重叠窗口，看不见的弹出窗口，看不见、看得见的子窗口）。

不同机器屏幕不一样：和屏幕一样宽高的打 W、H，显示器信息只打和屏幕的关系。三版都跑了 2022、2025 两遍。

## 真 Windows 答的

2022、2025 答的一字不差（下面说的都是两版一样的）：

- **GetWindowLong**：重叠窗口建好以后样式多了 WS_CLIPSIBLINGS（04CF0000），扩展样式多了 WS_EX_WINDOWEDGE；弹出窗口也多 WS_CLIPSIBLINGS，
  子窗口不多。不对的位置答 0、错误码 1413，不在的窗口 1400。64 位的 GWLP_USERDATA 高一半在。
- **SetWindowLong 改样式**：先 WM_STYLECHANGING、再 WM_STYLECHANGED，wParam 是 GWL_STYLE（-16）或者 GWL_EXSTYLE（-20），lParam 指着旧的、新的；
  边框、客户区不跟着变，要等 SWP_FRAMECHANGED。扩展样式里的置顶那一位改不了：WM_STYLECHANGING 里是要改的，存下的、WM_STYLECHANGED 里的照旧。
- **置顶**：WINDOWPOS 的 hwndInsertAfter 不是程序给的那个特别值，是摆到谁下面。置顶的摆到最上面（0）；HWND_TOP、取消置顶，不置顶的窗口摆到
  **最下面那个置顶窗口的下面**。真 Windows 上那个窗口是任务栏的（第二版的探路行打出类名：2022 上是看不见的 TaskListThumbnailWnd，
  2025 上是 Shell_TrayWnd，都是别的进程的、置顶的）。看不见的窗口挪 Z 序，WM_WINDOWPOSCHANGING 是 0013，WM_WINDOWPOSCHANGED 多了
  SWP_NOREDRAW（181B）。已经置顶的再置顶、Z 序没变，只有 WM_WINDOWPOSCHANGING，没有 WM_WINDOWPOSCHANGED。
- **显示器**：MONITORINFO 认 40、104 两种大小，别的答 0、错误码 87；不在的显示器 1461。屏幕外的点、矩形，DEFAULTTONULL 答 0，别的两种答主显示器。
  设备名 `\\.\DISPLAY1`。
- **摆位**：GetWindowPlacement 不管 length 填多少都答 1、不写 length；SetWindowPlacement 的 length 不是 44 答 0、错误码 87。
  没最小化、最大化过的位置是 -1,-1。平常的位置是窗口矩形，从工作区的左上角算。
- **切过去**：WM_STYLECHANGING、WM_STYLECHANGED；SetWindowPos 依次 WM_WINDOWPOSCHANGING、WM_GETMINMAXINFO、WM_NCCALCSIZE、WM_NCPAINT、
  WM_ERASEBKGND、WM_WINDOWPOSCHANGED，DefWindowProc 先发 WM_MOVE、再发 WM_SIZE。
- **切回来**：SetWindowPlacement 照平常的位置摆回去；样式加回去以后 SWP_FRAMECHANGED，没挪没改大小也照样有 WM_NCPAINT、WM_ERASEBKGND。
- **建窗口时的 WM_SIZE、WM_MOVE**（第三版）：弹出窗口、子窗口建好马上发（先 WM_SIZE 再 WM_MOVE，在 WM_SHOWWINDOW 前面），看不看得见都发；
  重叠窗口不发，等第一次显示时补（以前的 `Window/create`、`show` 就是这样）。一开始就盖满屏的弹出窗口（`full_popup`）也是建好马上发。
- **建窗口时就显示的**（带 WS_VISIBLE）：WM_WINDOWPOSCHANGING 是 0043，WM_WINDOWPOSCHANGED 多了 SWP_NOZORDER（10001847）；
  以后再 ShowWindow 的没有这一位（`show_detail` 的 10001843）。父窗口看不见的子窗口带 WS_VISIBLE 建，只收到 WM_SHOWWINDOW，
  没有 WM_WINDOWPOSCHANGING、WM_WINDOWPOSCHANGED，也不画。

## 决定

1. **系统调用能答 64 位。** 以前 Mac 这一侧只答 eax、高 32 位是 0。现在答 64 位的调用（GetWindowLongPtr、SetWindowLongPtr）用 `wide` 把高一半
   放在线程局部变量里，回 Windows 那一侧时拼进 rax。和「这条线程要结束」放在同一个线程局部变量里（`AfterCall`），每次系统调用只碰一次：
   第一版分开放，最短的几个系统调用慢了 3～6%（42 → 45 纳秒）；合起来以后前后比 0.93～1.03，在误差里（下面「量的」）。
2. **GetWindowLong、SetWindowLong**（`base_nt::long`，CallHwndParam 的 9～12 号，`NtUserSetWindowLong`、`NtUserSetWindowLongPtr`）：
   建窗口时照上面补 WS_CLIPSIBLINGS、WS_EX_WINDOWEDGE；类给的多出来的字节放在窗口里；改样式先后发 WM_STYLECHANGING、WM_STYLECHANGED，
   置顶那一位不让改。别的线程的窗口改样式答还没做（要跨线程 SendMessage）。
3. **显示器**（`base_nt::monitor`，MonitorFromWindow、MonitorFromRect、GetMonitorInfo）：主显示器在最前，句柄从 0x10001 起；
   交得最多的那一块，都不交照标志。工作区先当整块显示器（Mac 的菜单栏、Dock 在全屏时会藏起来，平常的工作区以后接 `visibleFrame`）。
4. **GetWindowPlacement、SetWindowPlacement**：照上面；SetWindowPlacement 摆到平常的位置，再照 showCmd 显示。
5. **建窗口**：弹出窗口、子窗口建好马上 WM_SIZE、WM_MOVE；建窗口时显示的 WM_WINDOWPOSCHANGED 带 SWP_NOZORDER（底座自己的一位
   `SWP_AT_CREATION` 告诉 `place`，发给程序以前去掉）；父窗口看不见的子窗口显示时只设上 WS_VISIBLE。
6. **置顶和 Z 序**：顶层窗口分两层，置顶的在上面（`Slot::rank`）；HWND_TOPMOST、HWND_NOTOPMOST 换层、挪到那一层最上面；
   WINDOWPOS 里带的照上面改（`Windows::lowest_topmost`）；Z 序没变的当没动；一直看不见的 WM_WINDOWPOSCHANGED 带 SWP_NOREDRAW。
7. **Mac 那边**：
   - SWP_FRAMECHANGED 时照新样式换 Mac 窗口的 `styleMask`（`Window::restyle`），客户区照新的重摆：去掉标题栏的变成无边框窗口。
   - 置顶的窗口这个程序在前台时用 NSFloatingWindowLevel（顾问的意见，不用盖住一切的 CGShieldingWindowLevel），离开前台落回普通层级
     （应用委托加 `applicationDidBecomeActive:`、`applicationDidResignActive:`）。
   - 有看得见、没有标题栏、窗口矩形包住整块显示器的顶层窗口时，用 NSApplication 公开的 `presentationOptions` 藏起菜单栏和 Dock
     （HideDock | HideMenuBar），没有了放回来；只在变了的时候设。只在这个程序在前台时起作用，切走了 Mac 自己放回来。
8. **Mac 输入题加两次 F11**：程序照上面的常见写法切过去、切回来；脚本新命令 `frame` 读 Mac 窗口的 styleMask、盖没盖满屏、
   窗口层级、程序的 presentationOptions。切过去是无边框、盖满、藏菜单栏和 Dock（a），切回来照原样（f、0）。

## 排除的

- **用「自动藏」（AutoHideDock | AutoHideMenuBar）。** 顾问提的是自动藏。真 Windows 上全屏窗口盖住任务栏，光标到了屏幕边上任务栏也不出来；
  游戏顶部的界面（菜单、血条）也不该被光标碰出来的菜单栏挡住。用「藏」：切到别的程序时 Mac 自己放回来，用户不会被困住。
- **用 Mac 自己的全屏（`toggleFullScreen:`，单独一个空间）。** 程序没要这个：它只是把窗口摆满屏。Mac 的全屏有动画、换空间，
  程序的 SetWindowPos 一下变成一段动画，程序看到的大小也对不上；切到别的程序也要切空间。以后可以给用户一个开关。
- **在底座里造一个任务栏窗口，好让 hwndInsertAfter 和真 Windows 一样指着它。** 这几道题真 Windows 指着的是别的进程（Explorer）的窗口；
  底座里只有程序自己的窗口。造一个假的会让 EnumWindows、FindWindow 看到一个不存在的程序。Mac 的菜单栏、Dock 算不算「任务栏」、
  SHAppBarMessage 怎么答，以后单独一轮定。所以 `topmost`、`notopmost_alone`、`notopmost_again`、`full_cover`、`full_popup`、
  `create_size_overlapped_visible` 这 6 道暂时对不上（别的都对上了）。

## 量的

系统调用改成能答 64 位，每次系统调用都多碰一次线程局部变量。`tools/base-bench/compare.py`，改以前（40f564f）、改以后各 7 轮交替，中位数（纳秒）：

| 调用 | 改以前 | 第一版（分开放） | 改以后（合成一个 `AfterCall`） |
|---|---|---|---|
| 编号不存在（进出一次） | 42 | 45（1.06） | 41（0.97） |
| NtQuerySystemTime | 61～62 | 63（1.03） | 60（0.98） |
| NtQueryPerformanceCounter | 62～63 | 64（1.03） | 65（1.03） |
| NtWaitForSingleObject（已触发） | 70 | 69 | 64（0.93） |
| PeekMessageW（空） | 178～179 | 176 | 172（0.97） |
| 冷启动到退出 | 44 毫秒 | 44 毫秒 | 45 毫秒 |

第一版慢的那几个都是最短的调用；合成一个以后都在 0.93～1.03 之间，和两次量「改以前」之间的差一样大，留这个做法。

## 结果

整轮检查 r331：窗口 359 / 378 → 380 / 405（新对 21 道，没有新错；没对上的 6 道见上面「排除的」最后一条），
Mac 输入 53 → 61 / 61；整卷 2046 / 2107、按调用 62 / 72、三角形 12 / 12、小游戏 47 / 47、管道 20 / 20、真程序 46 / 47、
经运行时 ntdll 的测试 7 / 7 不变，棘轮过。

Mac 那一侧是 Mac 输入题的 `frame` 从真的 NSWindow、NSApplication 上读回来的（styleMask 0、盖满屏、presentationOptions a；切回来 f、不盖满、0），没有人眼看过。

## 没做的

- 工作区先当整块显示器（AppKit 的 `visibleFrame` 还没接）。——v5-140 接了，见 [taskbar.md](../research/taskbar.md)。
- EnumDisplayMonitors（要用户态回调）。
- 别的线程的窗口改样式、改摆位（答还没做）。
- HWND_TOP、HWND_BOTTOM、插在某个窗口后面的 Z 序。
- 任务栏：Mac 的菜单栏、Dock 在 Windows 程序看来是什么（FindWindow("Shell_TrayWnd")、SHAppBarMessage 的 ABM_GETTASKBARPOS、
  WINDOWPOS 里那个最下面的置顶窗口），上面 6 道题等它。——v5-140 做了：任务栏就是 Mac 的菜单栏。
- 最小化、最大化（WS_MINIMIZE、WS_MAXIMIZE 现在只在 GetWindowPlacement 里读）、SetWindowPlacement 的 ptMinPosition、ptMaxPosition 只存不用。
