# ADR 0233：显示窗口、激活、焦点

- 状态：已采用（底座轮，接 ADR 0230、ADR 0232）
- 日期：2026-12-14
- 靠的是：文档「ShowWindow」「SetWindowPos」「WINDOWPOS」「WM_SHOWWINDOW」「WM_WINDOWPOSCHANGING」「WM_WINDOWPOSCHANGED」「WM_ACTIVATEAPP」
  「WM_NCACTIVATE」「WM_ACTIVATE」「WM_GETICON」「WM_SETFOCUS」「WM_IME_SETCONTEXT」「WM_IME_NOTIFY」「WM_NCPAINT」「WM_ERASEBKGND」「WM_SIZE」「WM_MOVE」
  「UpdateWindow」「RedrawWindow」「GetForegroundWindow」「GetFocus」「GetActiveWindow」「Keyboard Input」（焦点和激活）、「MAKELPARAM」；
  真 Windows 2022、2025（这一轮问的，两版一样）：`Window/show`、`Window/update`、`Window/after_show`，和这一轮加的 `Window/show_detail`；
  Wine 11.0（CrossOver 26.3.0 源码包，LGPL，只当对接线索）：`include/ntuser.h` 的 `NtUserShowWindow`、`NtUserRedrawWindow`、
  `NtUserGetForegroundWindow`、`NtUserGetThreadState` 和 `USERTHREADSTATECLASS`，`dlls/user32/input.c` 793–811 行（GetActiveWindow、GetFocus 走它）、
  `dlls/user32/win.c` 1535–1544 行（UpdateWindow 是 RedrawWindow 加 RDW_UPDATENOW | RDW_ALLCHILDREN）、`dlls/win32u/message.c` 的 `user_message_size`
  （同一进程里 WINDOWPOS 原样带过去）、`dlls/user32/winproc.c` 810–836 行（带回来的数据）。

## 背景

window.exe 建完窗口以后，后面的题（显示、画、改大小、销毁）都卡在 ShowWindow：底座还没做，答 0，窗口一直看不见。
原来的题只记消息号，几种消息的参数（WINDOWPOS 的标志、问哪个图标、输入法发什么）不知道，照 Wine 猜会猜错：本机 Wine k7 的次序就和真 Windows 不一样。

## 决定

1. **先补题再做**：window.c 每一段另打一行 `Window/<段>_detail`（原来那一行不变，旧答案照样能比）：WINDOWPOS 的放在谁后面（别的窗口只打 w）、
   位置大小、标志；WM_GETICON、WM_IME_SETCONTEXT、WM_IME_NOTIFY 的参数；WM_NCPAINT 是 1 还是区域；WM_ERASEBKGND 的 DC 是哪一类；WM_MOVE 的坐标；
   激活、焦点给的别的窗口（只打有没有）、WM_ACTIVATEAPP 的线程号是不是 0。问过真 Windows 两版，答案进 `tools/nt-answers/window/`（只加这 6 行）。
2. **ShowWindow 照真 Windows 的次序**（`Window/show_detail`）：
   WM_SHOWWINDOW(1, 0) → WM_WINDOWPOSCHANGING（0043：显示、不改大小、不挪）→ 激活：WM_WINDOWPOSCHANGING（0003，放到最上面；什么也没变，不发 CHANGED）、
   WM_ACTIVATEAPP(1)、WM_NCACTIVATE(1, 0)（DefWindowProc 依次问 WM_GETICON 2、0、1）、WM_ACTIVATE(WA_ACTIVE, 0)（DefWindowProc 给焦点：
   WM_IME_SETCONTEXT(1, C000000F)，DefWindowProc 发 WM_IME_NOTIFY(2, 0)；再 WM_SETFOCUS(0)）→ WM_NCPAINT(1) → WM_ERASEBKGND →
   WM_WINDOWPOSCHANGED（10001843，带真的位置 100,100、大小 320×240）→ WM_SIZE(0, 304×201)、WM_MOVE(108,131)。
3. **WM_SIZE、WM_MOVE 是 ShowWindow 补发的，不是 DefWindowProc 发的**：显示那次 CHANGED 的标志里有 SWP_NOCLIENTSIZE、SWP_NOCLIENTMOVE
   （客户区没变），DefWindowProc 照标志不会发；建窗口时也没发（`Window/create` 只有 4 条）。所以窗口记着「还没收到过大小、位置」，第一次显示时补发。
   改大小那段（`Window/resize_detail` 的 1016：只有 SWP_NOCLIENTMOVE）只发 WM_SIZE，和 DefWindowProc 照标志发的对得上，DefWindowProc 也照这样做。
4. **CHANGED 的标志里那一位 0x10000000 照真 Windows 给**：文档没写它的意思，只在刚显示的那次出现（销毁时是 0x20000000，改大小时没有），
   程序看得到，先照抄这一种；别的情况等题。
5. **输入状态**（`base_nt::window::Input`）：整个桌面一个前台窗口，每条线程各有活动窗口和焦点；`NtUserGetForegroundWindow`、
   `NtUserGetThreadState` 的焦点、活动窗口、前台是不是这条线程的照它答，别的种类先答 0（以前整个调用没做，GetFocus 答的是一个错误码）。
6. **UpdateWindow**（`NtUserRedrawWindow`）：整个窗口当一块算，显示时记下要画，RDW_UPDATENOW 时要画的、看得见的发 WM_PAINT。
7. **不照抄的**：真 Windows 的桌面上还有别的窗口（任务栏这些），所以 WINDOWPOS 里放在谁后面是一个别的窗口、WM_ACTIVATEAPP 带着原来那个程序的线程号；
   底座的桌面上只有程序自己的窗口，照实给 0。WM_ERASEBKGND 的 DC 还没做，先给 0（真 Windows 是一个 DC）。

## 结果

- 新测试 `tests/windows.rs` 2 道：17 条消息、每条的参数和真 Windows 一样，之后看得见、是前台、活动、有焦点，UpdateWindow 发一次 WM_PAINT，
  再显示答 1、不发消息；SW_SHOWNA 只显示不激活，看不见的窗口 UpdateWindow 不画，不是窗口答 0、错误码 1400。临时去掉对接时两道都失败（什么消息也没有），
  接上后全过。这一轮先写的实现（等真 Windows 的细节时写的），后补的测试。`base_nt::window` 单测加 1 道（输入状态）。
- window.exe（底座上跑，0.33 秒）：原来的题 198 / 225 → 201 / 225（`Window/show`、`Window/update`、`Window/after_show` 和真 Windows 一字不差），
  加上细节行 203 / 231；以前对的没有变错。
- 底座测试 41 组两种架构都全过、clippy 两种架构都过；整卷 1619 / 1684、按调用 55 / 61 不变，以前对的没有变错；管道 50 / 50。

## 没做的

- 隐藏（SW_HIDE）、最小化、最大化、还原；已经看得见的再显示时激活。销毁窗口要先隐藏、换激活（`Window/destroy` 的 0090 0046 0047 0086(0) …），下一轮一起做。
- 原来的活动窗口失去激活（WM_NCACTIVATE(0)、WM_ACTIVATE(WA_INACTIVE)、WM_ACTIVATEAPP(0)）、原来的焦点 WM_KILLFOCUS：要第二个窗口或销毁时才有。
- DC：WM_ERASEBKGND 的 DC、BeginPaint、EndPaint、GetDC（`Window/paint`、`Window/window_dc`、`Window/screen_dc`），擦背景也还没真的画。
- 改大小、挪位置、z 序（`Window/resize`）；取消息（PeekMessage，`Window/pump`）。
- 三次 WM_GETICON 是 DefWindowProc 在 WM_NCACTIVATE 里问的，还是激活时系统问的，次序上分不出来；下一批题让窗口过程自己答 WM_NCACTIVATE、不交给 DefWindowProc 看看。
- `Window/metric_93` 两次答得不一样（这一次和存着的不同），和机器有关，不算。

## 后来

- 2026-12-14 [ADR 0273](0273-foreground-focus-timers.md)：激活改成照真 Windows 换前台的那一套（原来的活动窗口失去激活、Z 序、每个顶层窗口 WM_ACTIVATEAPP、焦点的 WM_IME_NOTIFY 在两边 WM_IME_SETCONTEXT 以后）；建窗口时给了 WS_VISIBLE 的建好就显示。
- 2026-12-14 [ADR 0275](0275-gdi-windows-mac-half-destroy-hide.md)：DestroyWindow、ShowWindow(SW_HIDE) 照真 Windows 做了（`Window/destroy`、`destroy_detail` 那两道以前一条消息也没有）；刚显示时多给的 0x10000000 工具窗口不给（`Window/hide_flags`）；原来看得见的 ShowWindow 答 24，不是 1。
