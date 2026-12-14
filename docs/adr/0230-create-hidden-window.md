# ADR 0230：建一个看不见的窗口

- 状态：已采用（定型轮 ⑥，接 ADR 0229）
- 日期：2026-12-14
- 靠的是：文档「CreateWindowExW」「WM_GETMINMAXINFO」「MINMAXINFO」「WM_NCCREATE」「WM_NCCALCSIZE」「NCCALCSIZE_PARAMS」「WM_CREATE」「CREATESTRUCTW」
  「DefWindowProcW」「GetSystemMetrics」「GetParent」「IsWindowVisible」「IsWindowUnicode」「Window Features」、
  「Interprocess Communication Between 32-bit and 64-bit Applications」（窗口句柄只有低 32 位有意义）、系统错误码；
  真 Windows 2022、2025 的 `Window/created`、`Window/create`（0024 0081 0083 0001）、`Window/after_create`（客户区 304×201、窗口 320×240、看不见）；
  Wine 11.0（CrossOver 26.3.0 源码包）的 `include/ntuser.h`、`dlls/user32/win.c`、`dlls/user32/winproc.c`、`dlls/win32u/window.c`、
  `dlls/win32u/message.c`、`dlls/win32u/class.c`（LGPL，只当对接线索：借来的 user32 怎么调 win32u、调窗口过程那一块怎么摆）。
  Codex 的线索表 T-257（回调的长度）、T-259（建窗口的 17 个参数、先后 15 步）。

## 背景
ADR 0229 有了用户态回调。借来的 user32 建窗口时调 NtUserCreateWindowEx，win32u 那一侧要登记窗口、经 4 号回调把消息交给程序的窗口过程；
窗口过程又调 DefWindowProcW（NtUserMessageCall），user32 的 DefWindowProcW 先问「这是不是本进程的窗口」（NtUserCallHwnd）。

## 决定
1. **窗口表** `base_nt::window::Windows`：句柄在 32 位以内（文档：64 位系统上只有低 32 位有意义），低 16 位是第几格（从 0x20 起、隔 2，
   避开 HWND_BOTTOM 1、HWND_BROADCAST 0xFFFF 这些有特殊意思的小数），高 16 位是这一格用到第几次，格子再用时旧句柄碰不到新窗口。
   窗口记着类的原子、窗口过程、A/W、样式、扩展样式、屏幕坐标的窗口矩形和客户区、父窗口（子窗口才有）、主人、实例、菜单、哪条线程建的、文字。
2. **建窗口**（`NtUserCreateWindowEx`，17 个参数进 `wine.rs` 的对接表）：查类（查不到 1407）；子窗口要有父窗口（没有 1406，不是窗口 1400），
   位置从父窗口客户区的左上角算；不是子窗口的，给的父窗口当主人（HWND_MESSAGE 先当没有）。登记时去掉 WS_VISIBLE，然后照真 Windows 的次序：
   - 能拖大小的、重叠窗口发 WM_GETMINMAXINFO，先照文档「MINMAXINFO」填好（最大化多大 61、62 号指标，在哪：工作区往外一个边框，
     最小最大能拖多大 34、35、59、60 号），宽高照答回来的夹住；
   - WM_NCCREATE 带 CREATESTRUCTW 和标题、类名（类名给的是名字就放类自己的名字，整数原子原样放），答 0 就拿掉窗口、答 0；
   - WM_NCCALCSIZE 拿窗口矩形换客户区，窗口过程不带回来就用整个窗口；
   - WM_CREATE 答 -1 就拿掉窗口、答 0。窗口过程改过的 CREATESTRUCT 字段带回来（名字指针不改）。
   每次回调回来都看窗口还在不在。调窗口过程时不拿着锁。
3. **调窗口过程**：4 号回调，那一块照 Wine 的 `struct win_proc_params`（72 字节，带数据时从 80 起接着放），消息按 W 版给，
   A 版注册的类由 user32 换成 A 版；DPI 上下文填「不感知」（文档：不声明的程序默认不感知）。带回 8 字节的 LRESULT，带数据的后面接着数据。
4. **默认的窗口过程**（`NtUserMessageCall` 的 DefWindowProc 那一种）：WM_NCCREATE 照标题设窗口的文字、答 TRUE；WM_NCCALCSIZE 照文档的边框指标算客户区：
   能拖大小的四边 SM_CXFRAME、SM_CYFRAME，有标题栏不能拖的 SM_CXDLGFRAME，只有细边框的 SM_CXBORDER，有标题栏的上边加 SM_CYCAPTION
   （工具窗口 SM_CYSMCAPTION），WS_EX_CLIENTEDGE 再加 SM_CXEDGE。WS_OVERLAPPEDWINDOW 的 320×240 算出来 304×201，和真 Windows 一样。别的消息答 0。
5. **问窗口**：`NtUserCallHwnd` 做了 GetParent（文档：子窗口答父窗口、WS_POPUP 答主人）、IsWindowUnicode、IsWindowVisible（自己和每层父窗口都有 WS_VISIBLE）、
   完整句柄、是不是本进程 / 本线程的窗口；`NtUserCallHwndParam` 做了 GetWindowRect（屏幕坐标）、GetClientRect（左上角 0,0），窗口不在答 0、错误码 1400；
   `NtUserGetProcessDpiAwarenessContext` 答不感知。都是借来的 win32u 核过才答。

## 结果
- 新测试 `tests/windows.rs` 6 道：一段自己写的代码当 KiUserCallbackDispatcher、user32 和程序的窗口过程，照 user32 的样子拆那一块、再调 DefWindowProcW
  （回调里再进系统调用）。核对 4 个消息的次序和长度（120、214、96、214，和 Wine 的一样）、CREATESTRUCT 的每个字段和两个名字、
  窗口和客户区、NCCREATE 答 0 和 CREATE 答 -1 不建、子窗口、没有的类；`base_nt::window` 单测 4 道（句柄、格子再用、304×201、没边框的）。
  这一轮是先写的实现、后补的测试，没照「先写测试」的次序，记在这里。
- 底座上跑 window.exe：`Window/created`、`Window/create`、`Window/after_create` 三道和真 Windows 一字不差，窗口题 194 / 212 → 197 / 217，以前对的没有变错。
  往下停在消息循环：程序转 200 毫秒看 GetTickCount，底座的共享数据页里时间不走，转不出来，20 秒后程序自己的看门狗结束进程（`Window/watchdog gave_up`）。
- 整卷、管道见 STATUS 那一行。

## 没做的
- 共享数据页里的时间（TickCount、InterruptTime、SystemTime）不走：下一轮先做，消息循环那几道题才跑得到。
- 要显示（WS_VISIBLE）、ShowWindow、消息、画：后面几轮。
- 系统菜单（16 号回调）、CW_USEDEFAULT 的默认位置和大小（现在当 0，要问真 Windows）、样式自动补的位（WS_CLIPSIBLINGS、WS_CAPTION、WS_EX_WINDOWEDGE）、
  菜单栏和滚动条占的非客户区、A 版标题（要代码页）、DPI 换算、消息窗口（HWND_MESSAGE）单独的一组。
- 建不成时发不发 WM_NCDESTROY、错误码是多少：没问过真 Windows，现在什么也不发。
- IsWindow：跟销毁窗口一起做；只做 IsWindow 的话，销毁以后还会答在。
