# 0258 投给自己的按键、鼠标消息送到窗口过程：派发参数、TranslateMessage

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0257](0257-game-probe-and-user-folders.md)（小游戏题，卡在哪的表）、[0240](0240-message-queue-and-real-windows-triangle.md)（投递的消息）、[0230](0230-create-hidden-window.md)（建窗口、调窗口过程）

## 背景

小游戏题（ADR 0257）给自己的窗口投一个空格键 `WM_KEYDOWN`、一个 `WM_MOUSEMOVE`，取消息、`TranslateMessage`、`DispatchMessageW`。
真 Windows 2022、2025：窗口过程收到按键（`key_down 1`）、鼠标（`mouse_move 10,20`），`TranslateMessage` 换出 `WM_CHAR` 32（`key_char 32`）。
底座上消息进了队列、取得到，窗口过程一条都没收到，`WM_CHAR` 也没有。

先在底座的 `NtUserMessageCall` 里临时打出认不得的种类，跑一遍小游戏题：派发前各问一次 `0x3001`（按键 0x100、鼠标 0x200），
另有一次 `0x3002`（`WM_GETMINMAXINFO`，第 3 个参数 0x80 像是放名字的大小，是查消息名字的调试用的，不影响）。
`0x3001` 是 Wine 的 `include/ntuser.h` 里的 `NtUserGetDispatchParams`（Wine 自己加的种类，当接口线索）：运行时的 user32 的 `DispatchMessageW`
先用它问窗口过程和参数，拿到了在程序里自己调。底座以前别的种类都答 0，user32 就当没有可调的，消息丢了。

## 决定

1. **取派发参数**（`MESSAGE_CALL_GET_DISPATCH_PARAMS = 0x3001`）：7 个参数是窗口、消息号、wParam、lParam、放参数的地方、种类、消息是不是 A 版的
   （只看低 32 位，高位是 user32 没清的）。是这条线程的窗口，照建窗口时调窗口过程的那一块（`win_proc_params`，ADR 0230）摆好：
   消息照程序给的 A、W 版，WM_CHAR 照「派发」换（`enum wm_char_mapping` 的 `WMCHAR_MAP_DISPATCHMESSAGE`，4），答 TRUE。
   没给窗口（线程消息）答 FALSE；窗口不在答 FALSE、错误码 1400、那一块不动；别的线程的窗口答 FALSE、错误码 1159（Wine 当线索，还没问真 Windows）。
2. **TranslateMessage**（`NtUserTranslateMessage`，新的 `base_nt::keyboard`）：照文档「TranslateMessage」，按下的键（WM_KEYDOWN、WM_SYSKEYDOWN）
   出字的，换成 WM_CHAR、WM_SYSCHAR 投进自己这条线程的队列，窗口、lParam、时间原样（文档「WM_CHAR」：lParam 和按键消息的一样）；
   给的是 WM_KEYDOWN、WM_KEYUP、WM_SYSKEYDOWN、WM_SYSKEYUP 答非零，换没换都一样，别的答 0。
   字照美式布局、什么都没按住（文档「Virtual-Key Codes」，VK_OEM_1 到 VK_OEM_7 写了美式键盘上是哪个键）：底座还没有真的键盘输入，
   按键状态都是「没按」（`Game/key_state_after_post` 真 Windows 也是没按），所以 Shift、Caps Lock、Ctrl、小键盘数字、死键还没做，
   等接上 Mac 的键盘输入时和按键状态一起做。

都是程序自己这条线程里的事，不过桥。

## 验证

- 先写测试：建好窗口问派发参数，那一块的每一格（过程、窗口、消息、两个参数、A/W、换字法、A/W 两个过程）、A 版、窗口不在、没给窗口；
  按名字调 `NtUserTranslateMessage`，取到 WM_CHAR 32、lParam 原样，松开答非零不投、鼠标消息答 0 不投。没做以前都失败。
  基础库里换字的表（字母小写、数字、美式标点、回车、Esc，Shift、方向键、F1 不出字）。
- 小游戏题 36 → **39 / 47**（`key_down`、`key_char`、`mouse_move` 和真 Windows 一字不差）。窗口题 208 / 241 不变：
  `pump`、`send_order`、`priority` 那几道还卡在别的地方（系统自己发的消息、WM_PAINT、计时器），不是派发。
- 整卷 1987 / 2047、按调用 60 / 69、三角形 12 / 12、管道 20 / 20、真程序 46 / 47 都不变，棘轮过；两种架构的测试、clippy 都过。
- 顺带：认不得的 `NtUserMessageCall` 种类每种说一次（「底座还没做这种 NtUserMessageCall：0x3002（消息 0x24）」），以后不用临时加打印。

## 后来

- 2026-12-14 顾问提醒：写死美式布局，法式、德式这些键盘的人打字会出错字。记进困难地图当已知限制；真修法是照 Mac 当前的输入源换字
  （Carbon 公开的 `TISCopyCurrentKeyboardLayoutInputSource` 加 `UCKeyTranslate`），接 Mac 键盘输入时和中文输入法那条主线一起做。
  `0x3001`、`WMCHAR_MAP_DISPATCHMESSAGE`、`win_proc_params` 的摆法都在 `wine.rs` 的对接表里，`NtUserMessageCall` 没核过版本（`wine_checked`）不答。
- 2026-12-14 [ADR 0259](0259-window-rect-and-set-window-pos.md)：下一步做了，窗口客户区、SetWindowPos 改大小，小游戏 39 → 43 / 47。
- 2026-12-14 [ADR 0272](0272-mac-events-into-the-input-pipeline.md)：有了真的按键状态，TranslateMessage 看这条线程看到的键：Shift、Caps Lock 换大小写和上档符号，只按 Ctrl 出控制字符；还是美式布局。
