# 0259 窗口改大小、挪位置：AdjustWindowRectEx、SetWindowPos

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0257](0257-game-probe-and-user-folders.md)（小游戏题，卡在哪的表）、[0258](0258-dispatch-and-translate.md)（上一轮）、
  [0233](0233-showing-a-window.md)（显示窗口，`place` 的前一半）、[0238](0238-real-mac-window-for-dxmt.md)（Mac 那一半）

## 背景

小游戏题（ADR 0257）卡在两处：

1. 照 `AdjustWindowRectEx` 算出 320×240 客户区要多大的窗口再建，真 Windows 客户区正好 320×240，底座 304×201。
   用 `try.sh` 打出来：`AdjustWindowRectEx` 在底座上答 FALSE、矩形原样，底座还没做 `NtUserCallTwoParam`
   （运行时的 user32 经它的 AdjustWindowRect 子号问）。后备缓冲跟着小了（`buffer_size 304x201`）。
2. `SetWindowPos` 改窗口大小，窗口过程收不到 WM_SIZE，`ResizeBuffers` 后还是旧的大小：底座没做 `NtUserSetWindowPos`。
   开窗口题的 `Window/resize` 底座上一条消息也没有。

## 决定

1. **`NtUserCallTwoParam`**：子号表照 `ntuser.h:1230-1238` 进 `wine.rs` 的对接表（`TWO_PARAM`，和 `ONE_PARAM` 一样受版本核对管，
   没核过不答）。做了第 7 号 AdjustWindowRect：第一个参数是 RECT（客户区进、窗口矩形出），第二个指着 16 字节的
   `adjust_window_rect_params`（样式、扩展样式、菜单、DPI）。认不得的子号每种说一次。
   算法照文档「AdjustWindowRectEx」：`base_nt::window::window_rect` 和已有的 `client_rect`（WM_NCCALCSIZE 的默认处理）正好反过来，
   共用同一张边框表（`frame`）；有菜单的上边再加 SM_CYMENU。测试里对 6 种样式核对「先加边框再减回去还是原来的」。
2. **`NtUserSetWindowPos`**：这条线程的窗口交给 `place`（原来只管显示），答 TRUE；窗口不在 FALSE、1400；别的线程的还没做。
   `place` 照真 Windows 2022、2025 的开窗口题：
   - `Window/resize`（改大小）：CHANGING、WM_GETMINMAXINFO（能拖大小的、重叠窗口；和建窗口共用 `clamp_size`）、
     WM_NCCALCSIZE（wParam TRUE，NCCALCSIZE_PARAMS 三个矩形加 WINDOWPOS，user32 收到后自己把指针接上）、WM_NCPAINT、WM_ERASEBKGND、
     CHANGED（1016：客户区左上角没动）、DefWindowProc 发的 WM_SIZE(0, 384×261)。
   - `Window/same_size`（新题，大小没变）：只有 CHANGING、WM_GETMINMAXINFO，**没有 CHANGED**。底座：大小、位置都没变、
     不动 z 序、不显示不隐藏、没有 SWP_FRAMECHANGED，问完最大最小就完了。
   - `Window/move`（新题，只挪）：不问最大最小、不算客户区（文档「SetWindowPos」：没有 SWP_FRAMECHANGED 时 WM_NCCALCSIZE
     只在改大小时发），**边框、背景照样重画**，CHANGED 0815（客户区大小没变）、WM_MOVE(158,151)。
   - CHANGED 带的位置是相对父窗口客户区的（子窗口），标志里客户区大小没变加 SWP_NOCLIENTSIZE、左上角没动加 SWP_NOCLIENTMOVE。
3. **Mac 那一半跟着走**：客户区变了，Mac 窗口照内容区摆（`frameRectForContentRect:`、`setFrame:display:`，AppKit 公开文档），
   客户区视图、Metal 视图本来就跟着改大小。

新题先推到 `answers-probe` 在真 Windows 上跑，同时写实现：「大小没变」那题是写测试时发现手上没有实测才补的，答案和照 Wine 写的不一样
（Wine 的源码只当接口线索，行为照真 Windows）。

## 结果

- 小游戏 39 → 43 / 47：窗口建出来客户区 320×240，后备缓冲 320×240，改大小有 WM_SIZE，`ResizeBuffers` 后 400×300，画得出来。
- 开窗口题 208 / 241 → 214 / 246：`Window/resize`、`Window/after_resize` 对了；新的 5 行对 4 行。
- 整卷 1987 / 2047、按调用 60 / 69、三角形 12 / 12、管道 20 / 20、真程序 46 / 47 不变，棘轮过。

## 还没做

- WM_NCPAINT 的 wParam 真 Windows 给要重画的区域（`[region]`），WM_ERASEBKGND 给 DC（`dc=3`）；底座给 1 和 0（区域、DC 还没做），
  `Window/resize_detail`、`Window/move_detail` 还不对。
- z 序、SWP_HIDEWINDOW、别的线程的窗口、客户区换算里的菜单栏和滚动条。
- 用户在 Mac 上拖窗口边改大小、挪窗口：要反过来告诉程序（WM_SIZE、WM_MOVE），和 Mac 键盘鼠标输入一起做。
- 小游戏还剩：原始输入（`RegisterRawInputDevices`）、WASAPI（MMDevAPI 的类没注册）、XAudio2 以后退出码 5。
