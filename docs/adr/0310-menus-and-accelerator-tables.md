# 0310 菜单和快捷键表：和光标同一张句柄表，行为照真 Windows 答

- 状态：已采纳
- 日期：2026-12-18
- 相关：[0308](0308-sumatrapdf-and-python-measured.md)（量出 SumatraPDF 在底座上卡在菜单、快捷键表）、[0307](0307-use-default-and-appkit-frames.md)（7zFM 主窗口出来了）、[0287](0287-cursor-and-icon.md)（光标的句柄表）

## 背景

ADR 0308 量出 SumatraPDF 3.6.1 在底座上一开就自己退出，打出来没做的调用里有一串菜单、快捷键表的：`NtUserCreateMenu`、
`NtUserCreatePopupMenu`、`NtUserThunkedMenuItemInfo`、`NtUserSetMenu`、`NtUserCreateAcceleratorTable` 等。7zFM 也一样。
有菜单栏的 Windows 程序几乎都要这些，是「能开」这一档绕不过去的一批。

## 接口（线索）

借来的 user32（Wine）把 AppendMenu、InsertMenu、ModifyMenu 先换成 `MENUITEMINFOW`（带子菜单的那一项 ID 填子菜单的句柄、
分隔线顺手变灰，都是 user32 填的），插项、改项、取信息、取 ID、取状态、取子菜单都经 `NtUserThunkedMenuItemInfo(菜单, 位置或命令, 旗标, 方法, MENUITEMINFOW, 字)`，
方法号照 Wine 的 `include/ntuser.h`；GetMenuItemCount 走 `NtUserCallOneParam` 的子号 4，GetMenuInfo（IsMenu 也走它）走
`NtUserCallTwoParam` 的子号 1；GetMenu 读窗口 GWLP_ID 那一格。结构的大小、各项的位置照文档「MENUITEMINFOW」「MENUINFO」「ACCEL」。

## 问真 Windows（`tools/nt-answers/w_menu.h`，25 道）

建、插、加、取信息、勾选、变灰、删、毁、挂到窗口上、快捷键表建、抄、毁。

- **第一遍作废**：插项、勾选这类会改菜单的调用直接写在 `printf` 的参数里。参数先算哪个 C 没有规定，mingw 从右往左算，
  菜单项数在插项以前就取了，答案对不上号。全改成一步一步做，结果先存进变量再打印。
- 第二遍两台各两遍只有一道不一样：带子菜单的那一项的 ID 是子菜单的句柄（每次运行不一样）。这道改成只记「ID 是不是子菜单的句柄」，
  第三遍两台各两遍一字不差。
- 记下来的行为（文档没写或写得含糊的）：
  - 按命令找的，子菜单里的也找得到（`menu_info_inner`）；带子菜单的那一项 GetMenuItemID 答 -1。
  - GetMenuState 带子菜单的那一项答 0x210：高字节是子菜单几项，低字节加 MF_POPUP（`menu_state`）；没有那一项答 -1。
  - CheckMenuItem、EnableMenuItem 答原来的那一位；没有答 -1。
  - 找不到菜单项答 0、错误码 0x5B0（1456）；菜单句柄不对 0x579（1401）；DeleteMenu 找不到时错误码不动（`menu_remove_missing`）。
  - RemoveMenu 拿掉的那一项的子菜单还在，DeleteMenu 连子菜单一起毁（`menu_remove_popup`）；DestroyMenu 连子菜单毁，毁两次答 0、错误码 1401。
  - SetMenu 以后客户区上边正好少 SM_CYMENU，宽不变；SetMenu(0) 客户区还回来，换下来的菜单还在（`menu_window`、`menu_window_off`）。
  - DestroyWindow 连窗口的菜单和它的子菜单一起毁（`menu_window_destroyed`）。
  - 快捷键表照给的原样存、照原样抄回来（fVirt 不改）；不给地方答一共几项；毁两次答 0、错误码 0x57B（1403）；一项都没有建不出来、错误码 87。

## 决定

- 菜单、快捷键表放在光标那张句柄表里（`cursor::Slot` 多一格 `other`），句柄和光标、窗口不撞，换代计数照旧；光标的代码基本不动。
- 菜单的表、找项（按位置、按命令往子菜单里找，最多 16 层，防菜单挂成自己的子菜单时转圈）、照 fMask 存取、状态、删、毁写在
  `base_nt::menu`；宿主 `calls/menu.rs` 只读写程序的内存、设错误码。
- `client_rect` 多一个「有没有菜单」：顶层窗口挂着菜单的，DefWindowProc 的 WM_NCCALCSIZE 上边让出 SM_CYMENU，和已有的
  `window_rect`（AdjustWindowRect）正好反过来。SetMenu 记进窗口以后照 SWP_FRAMECHANGED 重摆一次。
- 菜单栏还不画，TrackPopupMenu、TranslateAccelerator、菜单的消息（WM_INITMENU、WM_COMMAND 从菜单来）以后再做。
- 测试先写：`menus_behave_like_real_windows`、`accelerator_tables_copy_back_what_was_given`、`window_rect_is_the_inverse_of_client_rect`
  加了有菜单的一行；先编不过，实现后过。故意弄坏五处都抓到：子菜单的状态不带项数、DeleteMenu 不毁子菜单、毁菜单不连子菜单、
  客户区不让菜单行、按命令不进子菜单；宿主里毁窗口不毁菜单，窗口题 `menu_window_destroyed` 抓到。

## 结果

- 底座第一次答菜单题就和真 Windows 一字不差（25 道）。
- SumatraPDF：菜单、快捷键表的调用不缺了，还是退出码 5；剩下没做的 `NtGdiCreateDIBSection`（32 位色带文件映射或压缩的那种）、
  ShowScrollBar、CreatePatternBrushInternal、NtOpenProcess 等。档位不变（1 档）。
- 7zFM：菜单都建出来了，进了消息循环（到 TranslateAccelerator），一直跑到超时；挪窗口、一批排窗口、滚动条还没做。档位不变（2 档）。
- 整轮检查：窗口 948 / 1069 → **973 / 1094**（新对 25 道，新错 0）；整卷 2265 / 2322、按调用 71 / 83、三角形 12 / 12、转向 195 / 195、
  小游戏 47 / 47、Mac 输入 81 / 81、管道 20 / 20、真程序 46 / 47、经运行时 ntdll 的测试 7 / 7 不变，棘轮过。
  性能这次跑成 120 帧（上一轮 60 帧），每帧指令 17.85 百万条（17.84、17.87、17.85），帧率不同不比；这一轮的代码不在游戏的路上。
