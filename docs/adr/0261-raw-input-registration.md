# 0261 原始输入的登记：RegisterRawInputDevices 这一组照真 Windows

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0257](0257-game-probe-and-user-folders.md)（小游戏题，卡在哪的表）、[0259](0259-window-rect-and-set-window-pos.md)（上一轮底座）

## 背景

游戏读鼠标、手柄多用原始输入：先 `RegisterRawInputDevices` 登记要哪几类设备，之后窗口收 `WM_INPUT`。
小游戏题登记鼠标、键盘，真 Windows 答成、读回 2 个；底座上登记失败（错误码 6），读回 0 个：三个系统调用
（`NtUserRegisterRawInputDevices`、`NtUserGetRegisteredRawInputDevices`、`NtUserGetRawInputDeviceList`）都没做。
运行时的 user32 把这三个函数直接接到这三个系统调用上，参数就是公开函数的参数，不是 Wine 私有的约定。

文档只说成了答什么、失败答 FALSE 和「看错误码」，边界没写。照 ADR 0259 的流程，先出题：开窗口题加
`w_raw.h` 三十几题（登记、同一类再登记、去掉、各种给错、读回来的个数和次序、窗口销毁以后），推到 `answers-probe`，
真 Windows 2022、2025 各跑一次，两版一样。

## 决定

新的 `base_nt::raw_input` 照答案：

- 一类设备是「用途页、用途」一对，同一类再登记换掉原来的（标志、窗口都换），读回来**按用途页、用途排好**
  （键盘先登记、鼠标后登记，读回来鼠标在前，`raw_two`）。
- 一次登记几个，有一个不对就**一个也不登记**（`raw_half`）。
- 87：结构大小不是 16（小了大了都不行）、个数 0、没给数组、用途页 0、整页（RIDEV_PAGEONLY）的用途不是 0、
  后台也要（RIDEV_INPUTSINK）却不给窗口、去掉（RIDEV_REMOVE）却给了窗口、窗口不在。1004：文档没列的标志位。
  「用途 0 却不是整页」也不行，是从 `raw_cleanup` 推出来的：去掉整页那一类时不带 RIDEV_PAGEONLY，真 Windows 整个答失败。
- 去掉没登记的那一类也算成；窗口销毁了登记还在。
- 读表（两个查询共用）：不给地方答 0、个数写回去；放不下答 -1、个数写回去、122；放得下答个数、个数那一格不动；
  结构大小不对答 -1、87、个数不动。
- 设备表先答一个鼠标、一个键盘（Mac 上总有；真 Windows 也总有，`raw_devices count=some`），句柄是底座自己定的。

## 结果

- 新的 36 行全对，开窗口 214 / 246 → 250 / 282；小游戏 43 → 45 / 47（`raw_register`、`raw_registered`）。
- 测试：`base_nt` 里照答案一步步走；`windows.rs` 从系统调用进去，登记、读表、给错、设备表都比。

## 还没做

- `WM_INPUT`：要等 Mac 的键盘鼠标接进来（和中文输入法、键盘布局一起，困难地图里那一行）。
  怎么接（顾问 2026-12-14，照「用户方便」）：**不用** IOHIDManager、CGEventTap（要「输入监控」「辅助功能」权限，会弹系统授权框）；
  用自己窗口里的 NSEvent（鼠标移动带 deltaX、deltaY，锁住鼠标时照样有增量）；锁鼠标（ClipCursor、相对鼠标的游戏）用
  `CGAssociateMouseAndMouseCursorPosition` 加隐藏光标；手柄用 GameController 框架（GCController，Xbox、PS 手柄都认）。
  这几样都是公开接口、不要授权，只在窗口在前台时收，和 Windows 不带 RIDEV_INPUTSINK 时一样。
- `GetRawInputDeviceInfo`（设备名字、种类详情）、`GetRawInputData`、`GetRawInputBuffer`、RIDEV_DEVNOTIFY 的设备插拔消息。
- 32 位程序（结构是 12 字节）。
- 小游戏还剩声音两行：WASAPI（MMDevAPI 的类没注册，80040154）、XAudio2 以后退出码 5。
