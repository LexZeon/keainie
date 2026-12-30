# 0287 光标和图标：系统光标、换光标、藏光标、关住光标、画图标照真 Windows，Mac 上跟着换样子、关住只给移动量

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0286](0286-message-box.md)（出错框，自带的类光标是 0）、[0272](0272-mac-events-into-the-input-pipeline.md)（Mac 输入题）、[0281](0281-memory-dc-bitblt.md)（BitBlt、DIB）、
  [0283](0283-lines.md)（画线，三元光栅操作）

## 背景

上一轮（出错框）冒出来的：`LoadCursor(NULL, IDC_ARROW)` 走的 `NtUserFindExistingCursorIcon`、`CreateCursorIcon`、`NtUserSetCursorIconData` 底座一个都没有，
自带的类光标是 0（12 道 `builtin_*` 差的就是它），出错框的图标画不出来，`SetCursor`、`GetCursor` 也空着。
顾问补的（第一人称的游戏一开局就藏光标、锁在窗口里靠相对移动转视角）：ShowCursor 的计数、SetCursor(NULL)、ClipCursor、失去前台时放开一起做，
Mac 那边用公开的 NSCursor 和 `CGAssociateMouseAndMouseCursorPosition`，切走一定放开。

## 先出题

`tools/nt-answers/w_cursor.h`（接在窗口题里，`--cursor-child` 开子进程），推了两次：

- 18 个系统光标：句柄、和别的 IDC_ 同不同、再装一次、A 版、LR_SHARED、不带 LR_SHARED、要 48 大小的；每个的形状（掩码、彩色的行打成样子）和热点；
- DestroyCursor 删系统光标、删自己建的两次、认不得的；CreateIconIndirect（彩色、单色、没有掩码）、CopyIcon、GetIconInfo、GetIconInfoExW；
- DrawIconEx 13 种：DI_NORMAL、DI_MASK、DI_IMAGE、拉大、画刷、裁掉、DI_DEFAULTSIZE、预乘 alpha 的三种、单色、认不得的；
- SetCursor、GetCursor、GetCursorInfo（cbSize）、ShowCursor 的计数、另一条线程的；
- ClipCursor：边、反的、空的、屏幕外的、NULL，销毁窗口、同进程换前台、最小化，子进程关住以后前台换过去、子进程退出；
- DefWindowProc 的 WM_SETCURSOR：各个命中测试码。

第一版的 CURSORINFO 标志在跑题的机器上一直是 2（CURSOR_SUPPRESSED，没有真鼠标），和有鼠标的机器无关，第二版去掉；第二版加了 GetIconInfoExW 的完整模块名。

## 真 Windows 答的（2022、2025）

- **系统光标**：16 个装得到，IDC_SIZE、IDC_ICON 答 NULL；不带 LR_SHARED 装系统光标失败（文档）；LR_SHARED 不管要多大都给同一个（文档「regardless of the size」）。
  GetIconInfoExW 的模块是「user32」（不是 user32.dll 的全名），`LoadImage(user32.dll 的模块, 32512, LR_SHARED)` 和系统的箭头不是同一个。
- **删**：DestroyCursor 删系统光标答 1、不设错误码、光标还在；自己建的第一次答 1，第二次答 0、错误码 1402（ERROR_INVALID_CURSOR_HANDLE）；认不得的也是 0 / 1402。
- **ShowCursor**：计数每条线程自己的，从 0 起，答新的；线程走了它的计数不留。
- **SetCursor**：答原来的；给坏句柄答 0、1402，不换；新线程 GetCursor 答 IDC_WAIT；2022 的 GetCursorInfo 的光标是前台线程的（2025 答 0）。
- **GetCursorInfo**：cbSize 必须正好 24，不对答 0、87。
- **ClipCursor**（照 2022；2025 那台机器上 SetCursorPos 不起作用）：右边、下边不含；先裁到屏幕里；空的照关；反的、整块在屏幕外的答 1 并放开；
  销毁窗口、同进程换前台、最小化都不放开；**前台换到别的进程、关住它的进程退出时放开**（两版一样）；GetClipCursor(NULL) 答 0、998。
- **DrawIconEx**：DI_NORMAL 又有预乘 alpha 的：目标 = 来源 + round(目标 × (255 − a) / 255)，最高字节一样算；只有 DI_IMAGE 是 SRCCOPY、alpha 字节原样拷；
  DI_MASK 有 DI_IMAGE 时 SRCAND、没有时 SRCCOPY，DI_IMAGE 有 DI_MASK 时 SRCINVERT；只有掩码的图标下面一半当 XOR；给了画刷先涂满再画；
  拉大缩小取最近的点；DI_DEFAULTSIZE 用 32；认不得的 0、1402。
- **WM_SETCURSOR**：HTCLIENT 换成类的光标（类没有就不换），答 0；左右边框 sizewe、上下 sizens、左上右下 sizenwse、右上左下 sizenesw，答 1；
  别的换箭头答 0；wParam 不是自己的不换、答 0（先问父窗口）。
- **像素的最高字节**（DrawIconEx 的 alpha 题看出来的）：GDI 画的写 0；SRCCOPY 原样拷；32 位 DIB 读写都保留。底座以前一律写 0xff。

## 决定

- **纯算法** `base_nt::cursor`：光标表 `Icons`（奇数句柄、LR_SHARED 按模块和资源找、动画的帧和步、删过的）；`Pointer`（每条线程的光标和计数、
  关在哪一块、哪个进程关的、系统光标的号和句柄）；`clip_for`（裁到屏幕、反的放开）、`clamp`（右下不含）；`draw_icon`（上面那几种画法）；
  `to_rgba`（做成 Mac 的光标图）。`paint`、`dib`、`stretch`、`line` 改成照真 Windows 的最高字节。
- **宿主** `calls/cursor.rs`：`NtUserFindExistingCursorIcon`、`CallOneParam` 的 CreateCursorIcon、`NtUserSetCursorIconData`、`GetIconSize`、`GetIconInfo`、
  `GetCursorFrameInfo`、`DestroyCursor`，这一轮加 `SetCursor`、`GetCursor`、`ShowCursor`、`GetCursorInfo`、`ClipCursor`、`GetClipCursor`；
  `calls/paint/bitmap/icon.rs` 的 `DrawIconEx`。系统光标第一次要时经借来的 user32 的 LoadImage 回调装（资源是 Wine 的），user32.dll 的光标资源
  用 LR_SHARED 装的都记成系统光标，模块答「user32」。自带的类登记时给箭头（ADR 0286 的 12 道）。DefWindowProc 的 WM_SETCURSOR 照上面。
  SetCursorPos、Mac 送来的鼠标挪光标前先夹到关住的那块里。线程走了忘掉它的光标和计数。
- **Mac 那边** `cocoa/cursor.rs`：显示的是前台线程的光标，变了才交给主线程。Mac 自带有的（箭头、I 形、十字、手、禁止、左右、上下）用 `NSCursor` 的类方法，
  斜着的两种用 macOS 15 起的 `frameResizeCursorFromPosition:inDirections:`（先 `respondsToSelector:` 问，没有就用程序的图），别的把程序的位图做成 NSCursor；
  计数小于 0、SetCursor(NULL) 换成透明的。只在光标在我们窗口的内容上时 `set`，出去了换回箭头一次，不改别的程序上的光标。
  关住时 `CGAssociateMouseAndMouseCursorPosition(false)`，鼠标事件只交移动量（`MacInput::Delta`，零头留到下一次），底座夹好以后 `CGWarpMouseCursorPosition`
  摆过去；**这个程序离开前台时马上接回去、底座放开**（`MacInput::Inactive`）。不开窗口、造假输入时不碰真的光标（答题、测试不挪用户的鼠标）。
  都是 AppKit、CoreGraphics 公开的。
- **Mac 输入题**加一段：程序按 F 关住客户区 (10,10)-(110,60) 并藏光标，脚本造三次只带移动量的鼠标事件（+500,0；−1000,−1000；+3,+2），
  WM_MOUSEMOVE 依次在 109,45、10,10、13,12（右下不含）；按 G 打光标在哪、关在哪，再放开、显示。

## 排除的

- 关住时照 Mac 光标的位置算：鼠标和光标断开以后 Mac 光标不动，位置一直是摆过去的那一点，只能用事件里的移动量。
- 直接 `NSCursor hide`、`unhide`：它们是计数的、整个程序的，和 Windows 每条线程的计数、只在窗口上不显示对不上，切走以后还可能藏着；改用透明的光标图，只在内容上 `set`。
- 底座改 LoadImage 的大小去凑「LR_SHARED 不管大小」：大小是借来的 user32 在程序那一侧先挑好再问的，系统调用改不了（困难地图）。

## 结果

- 先写的测试：`base_nt` 的光标 9 个（句柄奇数、LR_SHARED、动画、关住的边、每条线程的计数和进程放开、画图标七种、做成 Mac 图、DI_DEFAULTSIZE），
  `system_cursor_ids_become_handles`；最高字节改了的那几个照真 Windows 改了期望；宿主测试 `cursors_follow_windows`（换光标、坏句柄、计数、cbSize、
  关住和夹法、GetClipCursor(NULL)、画认不得的、删两次）。
- 窗口 458 / 540 → 508 / 614：新加 74 道（两版一样的），新对 50 道，没有新错——`builtin_*` 12 道（类光标）、`draw_*` 12 道、`icon_*` 13 道、`cursor_*` 13 道
  （`cursor_clip` 四道、`cursor_show`、`cursor_show_thread`、`cursor_info`、`cursor_wm_setcursor`、`cursor_destroy_system`、`cursor_done`，
  箭头、帮助、禁止三个的形状和 Wine 的资源正好一样）。`cursor_set`、`cursor_set_thread` 两版答得不一样、没进表，本机答的和 2022 一字不差。
  对不上的：系统光标 18 道的形状和热点（资源是 Wine 的）、装法 18 道（LR_SHARED 要大的、不带 LR_SHARED、pin 和 person 没有、size 和 icon 有）、
  `cursor_infoex` 的 user32_same（模块名对上了：借来的 user32 把 LoadCursor(NULL, …) 当 user32.dll 的模块装，分不出来）、子进程两道（底座没有 NtOpenEvent、关住的状态各进程不共用）。
- Mac 输入 62 / 62 → 74 / 74。整卷 2046 / 2107、按调用 62 / 72、三角形 12 / 12、小游戏 47 / 47、管道 20 / 20、真程序 46 / 47、经运行时 ntdll 的测试 7 / 7 不变，棘轮过。
- 屏幕锁着，Mac 上光标的样子没有亲眼看；关住、移动量、放开由 Mac 输入题走真的 AppKit 事件队列验过。

## 没做的

- 系统光标的样子用的是 Wine 的资源：形状、热点和 Windows 的不一样，pin、person 没有，size、icon 多了。照 Windows 画自己的光标资源要另出题打每个点，不打包微软的文件。
- 跨进程：关住的状态、前台在哪个进程，各进程的底座不共用；子进程那两道要 `NtOpenEvent` 和共享的状态。
- `SetCapture`、`ReleaseCapture`（按住按钮拖出去）、`NtUserGetCursorFrameInfo` 动画光标在 Mac 上动起来、`SetSystemCursor`、`CreateIconFromResourceEx` 的 PNG 图标。

## 2026-12-28 补记（B186）

依据同一份 Window/cursor_sys_*、cursor_infoex、cursor_shape_*，补丁 0520 在 user32 挑资源前先按系统号找共享句柄。
显式传模块时仍按模块和资源找。缺的手形和热点、掩码不对的几种照测出的尺寸自画，不取 Windows 的图。
补丁 0521 在 32 位转接处先验调用方的 CURSORINFO 大小。

ANI 的图可以复用，时长按步保存。主线程按已经过去的时间挑图，等 AppKit 事件最多等到下一步。
不显示动画时不定时唤醒。额外的像素超过 16 MiB 或读不到，仍显示第一张。
[两种位数实测与待验](../research/cursor.md)另记窗口图标、插入符和提示气泡。
