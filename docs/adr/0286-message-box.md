# 0286 出错框：MessageBoxW 在底座上能弹、有字、按钮能点（自带的类、找窗口、列窗口、桌面窗口）

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0285](0285-system-parameters.md)（系统参数，消息字体）、[0284](0284-text.md)（文字）、[0276](0276-window-style-close-button-first-click.md)（SendMessage 给别的线程的还没做）、
  [0275](0275-gdi-windows-mac-half-destroy-hide.md)（销毁、下一个活动窗口）、[0280](0280-borderless-fullscreen.md)（显示器、64 位的答）

## 背景

这一组底座的过关线是「MessageBoxW 一个中英文混排的出错框有字、按钮能点」：启动器、设置窗口、程序自己出错时都靠它。
以前在底座上调 MessageBoxW 答 -1、错误码 1411（类不存在）：借来的 user32 要用系统自带的对话框类 `#32770`，底座一个自带的类也没登记。

## 先出题

- `tools/nt-answers/w_msgbox.h`：带 `--msgbox-child` 把自己开成子进程（出错框卡住也不拖累后面的题，7 秒看门狗），
  每种出错框在另一条线程里开，主线程用 `EnumThreadWindows` 找 `#32770`，读标题、样式、DM_GETDEFID、焦点、字体、
  按 Z 序每个子窗口的类、ID、样式、字和字体、矩形，再点一下（BM_CLICK、WM_CLOSE、ESC、回车）看答什么。十种：MB_OK、点 ID 1、
  中英文混排加错误图标、几行、300 个字、YESNOCANCEL 加 DEFBUTTON2、ABORTRETRYIGNORE、回车加 TOPMOST、CANCELTRYCONTINUE、标题是 NULL。
- `tools/nt-answers/w_enum.h`：14 个自带的类各问一次 `GetClassInfoExW(NULL, 名字)`；两个顶层窗口、子窗口、孙窗口、消息窗口，
  问 FindWindow、FindWindowEx、EnumChildWindows、EnumThreadWindows、EnumWindows、GetWindow 的几种关系、桌面窗口。
- 推了四次：第一版 MB_OK 那一个按钮按 ID 1 去点，点不着、等到超时，后面的都没问；第二版加自带的类和找窗口；
  第三版找不到按钮就打出来、发 WM_CLOSE，另加一种按 ID 1 的；第四版加 GetWindow 和桌面窗口。

## 真 Windows 答的

- **自带的类**：14 个都查得到，实例 0、类多出来的字节 0、没有图标。`#32770`、`#32768`、`#32769`、`#32772` 是整数原子；
  Button、ComboBox 样式 0x8B，ComboLBox、`#32770` 0x808，Edit、ListBox、Static 0x88，`#32768` 0x20808（带画刷 COLOR_MENU+1），
  `#32769` 8（画刷 COLOR_BACKGROUND+1），MDIClient 画刷 COLOR_APPWORKSPACE+1；窗口多出来的字节 Button、ComboBox、ComboLBox、Edit、ListBox、Static、IME 8，
  `#32770` 30，MDIClient 16，ScrollBar 80，`#32768` 24，Message 4；光标是箭头（Edit 是别的，`#32768` 没有）。ScrollBar 的样式两版不一样（0x8B、0x88）。
- **子窗口的次序**：**先建的在上面**（`GetWindow(GW_CHILD)` 是第一个建的，EnumChildWindows 先序：C1、G、C2）；顶层窗口后建的在上面。
- **找窗口**：标题不分大小写；FindWindow 先找顶层窗口、再找消息窗口；FindWindowEx 从哪个往后找只在它那一层（最后一个顶层窗口后面答 0）；
  找不到答 0、**不设错误码**。EnumThreadWindows 线程不存在答 TRUE（什么也不列）、不设错误码；EnumChildWindows 没有子窗口答 FALSE。
- **GetWindow**：关系不认识的答 0、不设错误码；消息窗口的下一个是别的系统消息窗口（这个程序看不见的那种）。
- **桌面窗口**：类 `#32769`、看得见、样式 0x96000000、整块主显示器、不是这个程序的线程、GetParent 答 0、顶层窗口的 GA_PARENT 是它；
  句柄两台机器不一样（0x10010、0x1000C），这一行进不了答案表。对话框基本单位 8×16。
- **出错框**：十种都弹出来、都答了对的值。对话框样式 0x94C801C5、扩展 0x10101，字体 Segoe UI -11（不是消息字体的 -12）；
  **MB_OK 那一个按钮的 ID 是 2**（IDCANCEL），点它答 1（IDOK）；DM_GETDEFID 答 0x534B 加默认按钮的 ID；有图标的多一个 ID 20 的 Static（SS_ICON）；
  标题是 NULL 的叫「Error」；DEFBUTTON2 时回车答 2；WM_CLOSE 和 ESC 都答取消（MB_OK 答 1）。窗口的大小两台一样，在屏幕上的位置不一样。

## 决定

出错框的样子（模板、摆放、按钮的 ID）是借来的 user32（Wine 的）自己排的，底座只管它下面的系统调用。这一轮把它一路要的补齐：

- **自带的类**：`base_nt::class::BUILTINS` 照上面的答案（窗口过程的号是借来的 user32 交表的次序，接口照 Wine 的 ntuser.h）；
  user32 交来 W 版那张表（`NtUserInitializeClientPfnArrays`）时一次登记，`system` 是真的，哪个实例都查得到。光标先不给（见「没做的」）。
- **窗口表**（`base_nt::window`）：子窗口的 Z 值从一半往下数（后建的在下面），顶层窗口照旧；加「消息窗口」（父窗口给的 HWND_MESSAGE）、
  对话框的信息（DIALOGINFO 指针）、自带控件的种类（FNID）、属性、帮助号几格；新的查法 `desktop_children`、`message_windows`、`descendants`（先序）、
  `siblings`、`relative`（GetWindow）。
- **宿主** `calls/find.rs`：
  - `NtUserBuildHwndList`（EnumWindows、EnumThreadWindows、EnumChildWindows、GetDlgItem 都靠它）：最后一格放 HWND_BOTTOM，放不下答 STATUS_BUFFER_TOO_SMALL、告诉它要几格；
  - `NtUserFindWindowEx`（类名可以是整数原子）；`NtUserCallNoParam` 的 GetDesktopWindow（0x10010）、GetDialogBaseUnits、ExitingThread、ThreadDetach
    （线程走了它建的窗口都没了，文档「DestroyWindow」）；
  - `NtUserGetAncestor`、`NtUserGetGUIThreadInfo`（活动窗口和焦点）、`NtUserGetClassName`、`NtUserInternalGetWindowText`；
  - 属性 `NtUserSetProp`、`GetProp`、`RemoveProp`（用名字加的在全局原子表里加一次、拿掉时减一次）；
  - `NtUserSetWindowFNID`、`NtUserAlterWindowStyle`、`NtUserSetWindowContextHelpId`、`NtUserModifyUserStartupInfoFlags`、`NtUserNotifyWinEvent`、`NtUserCallMsgFilter`；
  - `NtGdiOpenDCW` 的显示器（和 GetDC(NULL) 一样）。
- **calls.rs** 里补：DefWindowProc 的 WM_SETTEXT（顶层窗口顺便换 Mac 窗口的标题）、WM_GETTEXT、WM_GETTEXTLENGTH；SendMessageTimeout（这条线程的窗口）；
  GetWindow、IsChild、MapWindowPoints、私有数据（自带控件放自己东西的那几个字节）、SetDialogInfo、GetDialogInfo、IsWindowEnabled、ActivateOtherWindow、
  GetWindowDpiAwarenessContext；AllocWinProc、GetDialogProc 照原样答（底座不换 A、W 的过程句柄）；桌面窗口的 IsWindow、IsWindowVisible、GetWindowRect、
  GWL_STYLE、类名；MonitorFromWindow 窗口不在（NULL 也是）时照文档按 dwFlags 给主显示器（借来的 user32 的 MessageBox 用它摆在正中，以前答 0，摆到了很远的地方）。

## 排除的

- 自己写一个出错框：样子、ID 照真 Windows 了，但要自己写对话框模板、按钮、Static 的画法和模态循环，借来的 user32 都有；先把它下面的系统调用补齐，
  能弹能点，样子的差别记下来（MB_OK 的按钮 ID、大小、字体 -11）。
- 找窗口时按标题照字节比：真 Windows 不分大小写（`find_top` 的 case）。

## 结果

- 先写的测试：`base_nt` 的 `listing_and_relatives_follow_windows`（子窗口次序、先序、GetWindow 七种关系、消息窗口单独一层）、
  `builtin_classes_fit_the_procedure_table`，旧的 `children_owned_and_next_active` 照真 Windows 改成先建的在上面；
  宿主测试 `finding_and_listing_follow_windows`（自带的类登记、列窗口和放不下、找窗口不设错误码、GetWindow、GetAncestor、桌面窗口和类名、属性、WM_SETTEXT 和截断）。
- 同一条线程里用定时器回调去看、去点的小程序（`MB_OKCANCEL|MB_ICONERROR` 点取消、`MB_YESNOCANCEL` 按 ESC、`MB_OKCANCEL|MB_DEFBUTTON2` 按回车、MB_OK 发 WM_CLOSE）：
  出错框居中、标题和按钮的字都在、按钮 76×28，前三种答 2、和真 Windows 一样；MB_OK 发 WM_CLOSE 答 2（真 Windows 答 1，借来的 user32 的按钮是 ID 1）。
- 窗口 450 / 510 → 458 / 540：新加 30 道（两版一样的），新对 8 道——`find_top`、`find_ex`、`enum_child`、`enum_thread`、`builtin_n32768`、
  `msgbox_done`、`msgbox_child`，还有一道老题 `class_system_button`（自带的 Button 类以前查不到）；没有新错。
  对不上的新题：12 个 `builtin_*` 差在光标（见「没做的」）、`get_window` 差在消息窗口的下一个、10 个 `msgbox_*` 差在借来的 user32 排的样子和别的线程问不到。
- 整卷 2046 / 2107、按调用 62 / 72、三角形 12 / 12、小游戏 47 / 47、Mac 输入 62 / 62、管道 20 / 20、真程序 46 / 47、经运行时 ntdll 的测试 7 / 7 不变，棘轮过。
- 窗口题里还没做的调用 8 → 18 种：出错框一路走得更远了，冒出来的是光标图标、区域和裁剪、鼠标捕获、画笔、SendMessageTimeout 给别的线程这几块。

## 没做的

- **光标、图标**：`LoadCursor(NULL, IDC_ARROW)` 走 `NtUserFindExistingCursorIcon`、`CreateCursorIcon`，底座还没有，自带的类光标是 0，
  12 个 `builtin_*` 因此对不上；出错框的图标也画不出来。下一个底座轮做。
- **区域和裁剪**：按钮、Static 画的时候要 `CreateRectRgn`、`ExtSelectClipRgn`、`IntersectClipRect`、`GetRandomRgn`、`ExtCreatePen`、`GetSysColorPen`、
  `SetLayout`、`TransformPoints`，还没有，画的可能不全。
- **鼠标捕获**：按下按钮要 `SetCapture`、`ReleaseCapture`，还没有。
- **SendMessage、SendMessageTimeout 给别的线程的窗口**：题里主线程问出错框的 DM_GETDEFID、WM_GETFONT 都答不上（ADR 0276 记过）。
- **ANSI 的代码页**：ANSI 窗口的 WM_SETTEXT、WM_GETTEXT 只照 ASCII 转，别的字节先照 Latin-1、说一声。
- 借来的 user32 排的出错框和真 Windows 的不一样：MB_OK 的按钮 ID 1（真的是 2）、发 WM_CLOSE 答 2（真的是 1）、DM_GETDEFID 总是 1、字体、大小；
  消息窗口的 GetWindow(GW_HWNDNEXT) 真 Windows 有别的系统消息窗口。见困难地图。
