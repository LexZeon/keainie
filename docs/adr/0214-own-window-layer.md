# ADR 0214：窗口层自己写（底座直接答 win32u 的系统调用），不对接 wineserver 的窗口协议

- 状态：已采用
- 日期：2026-12-13
- 靠的是：第一性 3（每一层都要回答「凭什么不能少了你」）、第一性 2（标准是真 Windows 的回答）；第三轮探路的实测；
  Codex T-233（读 Wine 源码的静态推算）；顾问建议过「量窗口这堵墙、比三条路再定」

## 背景
第二轮探路里，`notepad`、`winver` 在底座上最先缺 `NtAddAtom`，后面是底座还完全没有的整张 win32u 系统调用表（窗口、消息、画图都在那里）。
有三条路：

- **(a) 自己写**：借来的 PE 库（`user32.dll`、`gdi32.dll`、`win32u.dll` 的 PE 半边）原样不动，底座直接答它们发的系统调用，
  窗口画在底座自己用 AppKit 建的窗上。
- **(b) 对接**：在底座里实现 Wine 内部协议（wineserver 请求）里窗口相关的那部分，让 Wine 的 unix 侧 `win32u.so`、`winemac.drv.so` 原样跑。
- **(c) 先 b 后 a**：先靠 b 出窗口，再一块块换成自己写的。

## 第三轮探路量到的
在 Wine k7（CrossOver 26.3.0 的源码编的）上跑一个自己写的最小开窗程序：注册类、建隐藏窗、显示、画一次、消息循环 300 毫秒、销毁、等退出。
每段之间建一个带名字的事件当记号，这样在 wineserver 的记录里能切开。wineserver 已经开着、桌面已经在，量了 3 次。

- **时间**：建窗口 66～72 毫秒，显示加画一次 160～176 毫秒，销毁 20～34 毫秒。
- **慢在哪**（`+macdrv` 带时间戳看）：
  - 每建一个 Cocoa 窗口约 13 毫秒，主要在等 Cocoa 的主线程。
  - 建窗口时还会顺带建一扇默认输入法窗（`IME` 类）。
  - 第一次显示时输入法启动，装了 `ole32` 等 5 个库，又建了一扇 2×2 的「Wine IME」窗，光这扇窗的 Cocoa 窗口就花了 **159 毫秒**。
  - 消息循环里，win32u 刷新了一次显示设备缓存：建了两次 MoltenVK 的 VkInstance（只为列显卡），写了 88 个注册表值。
    每个进程都会来一次，桌面进程在程序退出后又来一次。
- **wineserver 请求**（程序主线程）：
  - 启动到第一个记号 2465 次，其中注册表 2097 次。
  - 注册类 2 次；建窗口 45 次（18 种）；显示加画 150 次（33 种）；消息循环 617 次（大多是那次显示设备刷新）；销毁 89 次（其中 `get_window_tree` 48 次）。
  - 去掉注册表和文件映射，从开窗到退出是 **276 次、40 种**。
  - 另一个进程（explorer 的桌面线程）还要答桌面消息。
  - Codex 的静态推算是「到第一次显示约 15 次，连销毁约 22 次」，但只数了 12 种请求。实测同一类请求多得多（`get_window_tree` 60 次、
    `set_queue_mask` 32 次、`get_window_region` 19 次），推算里也说了小计以外还有好几类没算。
- **win32u 系统调用**（主线程，`+syscall`）：
  - 最小窗口用到 **49 种**：启动 205 次、建窗口 36 次、显示加画 175 次、销毁 62 次。
  - 另外每段有 10～31 次 `NtCallbackReturn`，这是系统回过头调程序的窗口过程。
  - `notepad` 头 6 秒用到 **90 种、1548 次**，比最小窗口多 45 种。
- 每个请求本身只要几到几十微秒。几十到一百多毫秒的慢，在 Cocoa 主线程的往返、输入法窗、显示设备刷新上，不在请求次数上。

## 比较
- **(b)**：
  - 要把 Wine 的 unix 侧库（`win32u.so`、`winemac.drv.so`，以及它们要的 `ntdll.so` 内部接口）装进底座。
  - 要实现约 40 种窗口和队列请求、共享内存里的会话对象。
  - 要再跑一个桌面进程：explorer.exe 是另一个完整的 Windows 程序。
  - 显示设备刷新要用到的注册表和 Vulkan 也要接上。
  - 它和 Wine 的内部接口绑死，Wine 每个版本都会改。底座里没有 Wine 的 unix 侧代码（第 ① 关以来的做法）这一点也就破了。
  - 上面量到的慢，它全都继承下来。
- **(a)**：
  - 和底座现在的做法一样：借来的 PE 库原样，底座答系统调用。第一批 49 种，到 notepad 要 90 种。
  - 慢的那几处可以不照搬：输入法窗等真要打字时再建；显示设备用 CoreGraphics 的公开接口问一次，不为列显卡建 VkInstance；
    Cocoa 窗口到要显示时才建。
  - 每个行为都能问真 Windows。窗口过程收到哪些消息、顺序和参数，本来就是程序看得见的回答。
  - 代价是活多：窗口管理（层次、激活、焦点）、消息、GDI 画图、输入、输入法都要自己写。
- **(c)**：b 的活要全做一遍，以后再扔掉。

## 决定
走 **(a)**。

1. **第一步**：系统回调（win32u 回过头调程序的窗口过程：用户态的回调入口和 `NtCallbackReturn`），加上 win32u 那一张系统调用表。
2. **先出题**：注册类、建隐藏窗、显示、销毁时，程序的窗口过程依次收到哪些消息、参数是什么（第一批窗口题）。
   在 GitHub 的 Windows 机器上答。那上面能不能建窗口、跑消息循环，要先验证，不行就看在顾问说的那台 Windows 11 桌面机上答。
3. **窗口画在哪**：画在底座自己用 AppKit 建的窗上，只用公开接口（Objective-C 运行时），不借 `winemac.drv`。
4. **DXMT**：DXMT 现在通过 `winemac.drv` 拿 Metal 图层（Codex T-233）。走 (a) 以后，要另给它接一个图层，到时候先探路。
5. **不影响现有运行时**：这是新底座自己的路，用户现在用的 Wine 运行时（k7 等）照旧。

## 后果
- 工作量大，按顺序来：先能建窗、显示、销毁、消息顺序对，再画图，再输入。
- 第一性 3 要的数字：底座出第一扇窗以后，量同一个程序的建窗、显示时间，和上面的 70 毫秒、170 毫秒比。
- 探路时看到的两处慢（第一次显示时的输入法窗、每个进程一次的显示设备刷新），现在用户用的 Wine 也有，记进 BACKLOG B119。

## 后来
- 2026-12-13，顾问同意走 (a)，提了三条，我的取舍：
  - **收下：第一关照游戏要的排，不照 notepad。** 先让自己编的 D3D11 小程序（之前编过的 bgfx 示例）在底座上开窗，经 DXMT 画出三角形。
    之后依次是：窗口类和建窗口、消息循环、键盘鼠标和原始输入（raw input）、光标限制、显示模式和显示器信息、焦点和激活，再往后才是输入法。
    GDI 画图、字体等，真有程序要了再做。Wine 的 win32u unix 侧加 `winemac.drv` 很大，只做游戏要的那一片，(a) 才收得住。
    上面「决定」第 2 条的第一批窗口题，照这个顺序出。
  - **收下：DXMT 怎么接要尽早定。** DXMT 的 winemetal 是经 Wine 的 Mac 驱动，拿到一个 HWND 对应的 Metal 图层；走 (a) 以后这一步要底座来答。
    先读 DXMT 的 winemetal 源码（LGPL，公开），看它具体调什么，再定底座给它什么。这是 (a) 里唯一还要碰 Wine unix 侧接口的地方。
  - **先记着：窗口题要不要在真桌面上答。** GitHub 的 Windows 机器没有真桌面，DPI、显示器、焦点、输入法可能和桌面机答得不一样。
    顾问那台 Windows 11 桌面机可以当桌面那一边，要用户点头。先在 GitHub 的机器上出题，看到答案真靠不住时再写进 NEEDS_YOU.md 问用户。
- 2026-12-13 第四轮探路（手册「探路记录」）：**GitHub 的 Windows 机器能开窗口、答窗口题。** 它跑在一个能看见的桌面上（会话 2、窗口站 WinSta0 标着
  看得见、桌面 Default、1024×768、一个显示器），窗口拿得到前台和焦点。`tools/nt-answers/window.c` 开一个普通顶层窗口，两台（2022、2025）
  建窗口、显示、画一次、改大小、销毁五段收到的消息号一模一样，跑两遍也一样；只有空收消息那一段会变（外壳来要图标 `WM_GETICON`、
  注册的消息号 0xC0xx 是每台机器自己分的），出题时这一段不比或者只比自己发的。客户区大小跟主题边框走（Windows 304×201，Wine 在 Mac 上 312×206），
  也不比。所以上面「先记着」的第 3 条先不用顾问的桌面机；DPI、多显示器、输入法这些桌面才有的再说。
  和 Wine k7 比：建窗口一段一样；显示时 Windows 多一次 `WM_WINDOWPOSCHANGING`、多 `WM_IME_NOTIFY`（0x282），`WM_GETICON` 在 `WM_NCACTIVATE` 后面，
  Wine 多 `WM_QUERYNEWPALETTE`；销毁时 Windows 先来一条 0x0090（文档里没有）。答案先放在 `tools/nt-answers/window/`，不算分。
- 2026-12-13 第五轮探路：**底座说得出程序调了哪个窗口调用了**。窗口调用的入口在 win32u.dll 里，样子和 ntdll.dll 的一样，
  底座启动时从 ntdll.dll 旁边的 win32u.dll 文件读出编号对名字（`base_nt::numbers::read_file`，不装进内存），并进调用表；
  两边编号撞了就不往下跑。窗口调用还是答 C0000002，但每种在终端里说一次名字；两张表都没有的编号也每个说一次（以前悄悄答）。
  测试 `wine_ntdll.rs` 的 `window_calls_are_numbered_in_win32u`（钉死的 k6）：500 多个，都在 0x1000 以上，不和 ntdll 的撞。
  实测（rt-0012）：window.c 依次要 21 种，notepad 退出前要 22 种，整卷的探针（经 shell32 带进 user32）每个进程都要两种；
  合起来 31 种。每个进程最先的两个是 `NtUserInitializeClientPfnArrays`（user32 交出回调表）、`NtUserGetSystemDpiForProcess`；
  开窗口的依次还有窗口站、桌面、对象信息、DPI 感知、`NtUserCallOneParam` 这类按编号分派的（编号是 Wine 内部的约定，照 Wine 的头文件当线索）、
  `NtGdiOpenDCW`、光标、注册和查窗口类、`NtUserCreateWindowEx`、`NtUserShowWindow`、`NtUserRedrawWindow`、`NtUserPeekMessage`、
  `NtUserTranslateMessage`、`NtUserMessageCall`；notepad 另有 `NtUserRegisterWindowMessage`、`NtGdiCreateBitmap`、`NtUserGetDC`、
  `NtUserSystemParametersInfo`、`NtGdiHfontCreate` 这些。整卷分数不变（1483 / 1544），答案一道没变。
  下一步：先接每个进程都要的两个（回调表记下来，系统 DPI 答 96），再照窗口题（五段消息）一段段接。
- 2026-12-13 第六轮探路：**接上了每个进程都调的两个窗口调用**。`NtUserInitializeClientPfnArrays`：user32 的 PE 半边交过来 4 样
  （A 版、W 版回调表、worker 表、user32 自己的地址；Wine 内部的约定，照 Wine 源码当线索，真 Windows 没有这个调用可问），底座记下来
  （`Calls::client_procedures`，以后回调 user32 用），答成功。`NtUserGetSystemDpiForProcess`：答 96（文档「GetDpiForSystem」、
  USER_DEFAULT_SCREEN_DPI；还没有显示器这一层，问哪个进程都一样）。测试 `window_calls.rs` 2 道先编译不过。
  之后（rt-0012）：window.c 没做的窗口调用从 21 种剩 19 种，依次是 `NtUserGetProcessWindowStation`、`NtUserGetThreadDesktop`、
  `NtUserGetObjectInformation`、`NtUserCallOneParam`、`NtGdiOpenDCW`、光标、注册和查窗口类、`NtUserCreateWindowEx`……，最后还是在 Rosetta 里崩
  （退出码 134，崩之前 ntdll 要 unix 调用 `unwind_builtin_dll`）；屏幕大小答的是 C0000002 当成的数。notepad 最先缺的是 ntdll 的 `NtAddAtom`
  （全局原子，不是窗口层；注册窗口类、注册窗口消息也都靠原子），再是 `NtGdiCreateBitmap`、`NtGdiCreatePatternBrushInternal`，退出码 5。
  下一步候选：原子（`NtAddAtom` 这一组，真 Windows 能从 GlobalAddAtom 这些问）出一批题做掉；窗口站、桌面那三个等 T-243 的题稿。
- 2026-12-13（第七轮探路）：接上窗口站、桌面、对象信息三个窗口调用（`base_nt::winstation`，新的对象种类 `Object::User`）。
  - `NtUserGetProcessWindowStation`：答进程的窗口站句柄，第一次问时放进句柄表，之后一直是这个（文档「GetProcessWindowStation」：不要关它）。
  - `NtUserGetThreadDesktop`：参数是线程号，现在只认调用的线程自己的号，答桌面句柄（和窗口站不是同一个）；别的号答空，以后做。
  - `NtUserGetObjectInformation`：名字（WinSta0、Default）、类型名（WindowStation、Desktop）、USEROBJECTFLAGS（窗口站有 WSF_VISIBLE）；
    给的地方不够时写要几个字节、答 FALSE、不放（文档「GetUserObjectInformationW」）。失败时 GetLastError 还没写：底座还不往 TEB 里写错误码，
    以后和别的窗口调用一起做。依据是真 Windows 的窗口题（`tools/nt-answers/window/`：WinSta0、看得见、Default）和 Codex T-241 的清单（线索）。
  - 新测试在 `crates/host/tests/window_calls.rs`（先失败）。window.c 前 4 道答案和真 Windows 一样（会话号是机器的，不算），
    没做的调用 23 → 20 种；下一个是 `NtUserCallOneParam`（子号 9 是系统指标：屏幕现在还答成 C0000002 当成的数），再是 `NtGdiOpenDCW`、光标。
    notepad 照旧先缺 `NtAddAtom`。整卷 1538 / 1603 不变。
- 2026-12-13（顾问提醒，定成窗口层的规矩）：`NtUserCallOneParam` 这类调用的子号、`__wine_` 开头的、`NtUserInitializeClientPfnArrays` 的回调表，
  都是 Wine 自己的 user32 和 win32u 之间的私有约定，不是 Windows 的；程序看得见的是 user32 那一层，下面的编号各版本 Wine 都可能改。
  所以底座在这一层也绑着 Wine 的内部接口（和不选「整个窗口层照 Wine 写」的理由同一类，只是窄得多）。从下一个窗口调用起照这三条做：
  1. 凡是照 Wine 私有约定答的（子号、回调表、私有调用），标成「对接 Wine」，集中放一张表（子号 → 含义），注明来自哪个 Wine 版本（现在是 CrossOver 26.3.0 的源码包）；
  2. 启动时核一下借来的 user32、win32u 是不是那一版（比如 win32u.dll 调用表的指纹），对不上就明说，不悄悄答错；
  3. 窗口题照旧问 user32 这一层（GetSystemMetrics、GetUserObjectInformationW 这些），不问 syscall 这一层。
  已经接的 `NtUserInitializeClientPfnArrays` 下一个窗口轮一起挪进那张表。
- 2026-12-14 [ADR 0274](0274-skip-unchanged-display-resync.md)：「每个进程一次的显示设备刷新」查到根源：Mac 驱动在程序每次被激活时都强制重查（第一次开窗、每次切回来），一次 24～46 毫秒。补丁 0013 改成显示器指纹没变就不重查，激活那条路等屏幕解锁实测。
