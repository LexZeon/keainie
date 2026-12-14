# ADR 0228：窗口类

- 状态：已采用（定型轮 ④，接 ADR 0227「决定」2）
- 日期：2026-12-14
- 靠的是：文档「About Window Classes」「RegisterClassExW」「GetClassInfoExW」「UnregisterClassW」「WNDCLASSEXW」「RegisterWindowMessageW」
  「RegisterClipboardFormatW」「GetClipboardFormatNameW」、系统错误码；真 Windows 2022、2025 的答案（ADR 0227 的 31 道，加这一轮补的 7 道 `Window/class_atom_*`，
  运行 49260837906，两版一样，本机 Wine k7 也一样）；Wine 11.0（CrossOver 26.3.0 源码包）的 `include/ntuser.h`、`dlls/user32/class.c`、
  `dlls/win32u/class.c`、`include/winternl.h`（LGPL，只当对接线索：借来的 user32 怎么调 win32u、TEB 里错误码放在哪）。

## 背景
ADR 0227 问清了窗口类的规矩，排到用户态回调前面先做。做之前顾问提醒：类的原子在真 Windows 上可能不在 NtAddAtom 那张全局原子表（ADR 0217）里，
而是窗口系统自己的一张，RegisterWindowMessage、RegisterClipboardFormat 也用它；别直接拿 ADR 0217 的表，先问清楚。

## 补问的 7 道（两版一样，Wine 也一样）
- RegisterClassW("X") 以后 GlobalFindAtomW("X") 找不到，GlobalGetAtomNameW(类的原子) 也拿不到名字：**类的原子不在全局原子表里**。
- 同名的 RegisterWindowMessageW 答的号和类的原子一样（也在 0xC000 以上），RegisterClipboardFormatW 也一样；GetClipboardFormatNameW(类的原子) 答类的名字：
  **三样共用窗口系统自己那张表**。
- 先 GlobalAddAtomW("Y") 再 RegisterClassW("Y")：类的原子和全局的不是同一个；同名的 RegisterWindowMessageW 和类的一样、和全局的不一样。
顾问猜得对。

## 决定
1. **窗口系统自己的原子表**：`Calls` 里另放一份 [`base_nt::atom::Atoms`]（`user_atoms`），名字的规矩和全局的一样（不分大小写、255 个字、空名字、"#十进制"），
   窗口类、注册的窗口消息、注册的剪贴板格式都用它。和全局原子表是两张，互不相干。
2. **窗口类表** `base_nt::class::Classes`：照 ADR 0227 的规矩——
   - 原子在窗口系统那张表里，同名共用：别的实例注册同名的、注销后再注册，都是同一个原子；类在，原子的引用就在，失败的注册不留引用。
   - 按（实例、名字）分：同一个实例重名 1410；全局类（CS_GLOBALCLASS，还有系统里的类）别的实例再注册 1410；查只找得到自己实例的和全局的。
   - cbSize 不是 80、额外字节为负 87；名字空的 123、太长 87；没有窗口过程照样成功；注销没有的 1411。
   - 没问过的先这样（记在代码里）：查和注销都先找自己实例的、再找全局的；全局类和别的实例的局部类同名照样能注册；查到的实例答类自己的。
3. **接上借来的 user32**（参数怎么摆进 `base_host::wine` 的对接表，借来的 win32u.dll 核过才答，没核过照旧答还没做）：
   NtUserRegisterClassExWOW、NtUserGetClassInfoEx、NtUserUnregisterClass、NtUserGetAtomName（user32 拿 MAKEINTATOM 查、注销时先换成名字）、
   NtUserRegisterWindowMessage（RegisterWindowMessageW、RegisterClipboardFormatW 都走它）、NtUserGetClipboardFormatName。
   user32 准备的菜单名（三个指针）原样留着，查的时候按 A、W 版答其中一个，注销时还回去让 user32 放掉。
4. **错误码写进 TEB**：Wine 的 win32u 失败时自己写 GetLastError 读的那一格（TEB 的 LastErrorValue，64 位 0x68，进对接表），借来的 user32 大多不再设。
   底座的窗口调用现在也写（`Calls::set_last_error`）；以前做的窗口调用（GetUserObjectInformationW 那些）失败时还没写，以后一起补。

## 结果
- 新测试 `tests/classes.rs` 11 道先编译不过，做完全过；`base_nt::class` 3 道单测。
- 底座上跑 window.exe：类的 38 道对上 37 道（以前 31 道里对 4 道，碰巧），差的是系统里的 `Button`（系统的类以后跟着窗口一起做）；
  注册类成功了（`Window/register` 对上），往下停在建窗口（NtUserCreateWindowEx 还没做）。窗口题 194 / 212（上一轮同一版底座在 31 道的题卷上 160 / 203）。
- 整卷 1614 / 1679 不变。

## 没做的
- 系统里的类（Button、Edit……）：要窗口过程、要用户态回调，跟着窗口一起做。
- 注销时删类的背景画刷（文档「WNDCLASSEXW」）：底座还没有程序自己建的画刷。
- 底座的两张原子表都从 0xC000 开始分：刚起的进程里第一个全局原子和第一个类的原子号会一样（真 Windows 的窗口系统那张表一开始就有系统的名字）。
  题 `class_atom_after_global` 比的就是号，碰巧一样会答错；现在 window.exe 里前面已经注册过别的类，没碰上。
