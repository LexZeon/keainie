# ADR 0234：怎么把窗口交给 DXMT 画（探路）

- 状态：已采用（探路轮，接 ADR 0214「后来」、ADR 0233）
- 日期：2026-12-14
- 依据：
  - DXMT v0.81 源码（`~/.keainie/build/dxmt-src`，提交 ca4f7fb，LGPL，只当对接线索）：
    - `src/winemetal/main.c`（DllMain 调 `__wine_init_unix_call`）；
    - `src/winemetal/unix/winemetal_unix.c` 1656–1735 行（`_CreateMetalViewFromHWND`、`_ReleaseMetalView`）、3184 行（`__wine_unix_call_funcs`）；
    - `src/d3d11/d3d11_swapchain.cpp` 135、210 行（交换链建起来时要图层，放掉时还）。
  - Wine 11.0（CrossOver 26.3.0 源码包，LGPL，只当对接线索）：
    - `dlls/winecrt0/unix_lib.c`（`__wine_init_unix_call`、`__wine_unix_call_dispatcher` 第一次调用时从 ntdll 的导出取）；
    - `include/winternl.h` 2439 行（`MemoryWineUnixFuncs = 1000`）；
    - `dlls/ntdll/unix/virtual.c` 838–862、6200–6212 行（按映像找 .so、dlopen、取 `__wine_unix_call_funcs`）、`dlls/ntdll/unix/loader.c` 1636–1642 行（.dll 换成 .so）；
    - `dlls/winemac.drv/d3dmetal.c` 39–66、397–423 行（`macdrv_functions` 表，24 个指针、192 字节）；
    - `dlls/winemac.drv/cocoa_window.m` 690–703、4036–4068 行（在内容视图里加一个带 CAMetalLayer 的子视图）；
    - `dlls/ntdll/unix/loader.c` 2411–2463 行（Mac 的主线程只跑 CFRunLoop，Windows 的主线程另开）。
  - 苹果公开文档「Thread Safety Summary」（AppKit 的窗口和视图要在主线程上动）、「CAMetalLayer」「nextDrawable」、「dlopen(3)」「dyld」的 @rpath、@loader_path。
  - 实测：本机（M2 Max，macOS 27.2）上的探路程序，x86_64（Rosetta）和 arm64 两种都跑过，数字见下面「量过的」。

## 背景

建窗口、ShowWindow 的消息都和真 Windows 对上了（ADR 0230、0233），可窗口只在底座的表里，屏幕上什么也没有。
顾问建议（2026-12-14）先定 DXMT 怎么接、让自己编的 D3D11 小程序在底座上画出三角形，窗口消息的细节够三角形用就停。
ADR 0214「后来」也收下过「尽早读 DXMT 的 winemetal 定对接」，一直没动。

## 看到的：DXMT 要底座给什么

1. **Wine 的 unix 库**。d3d11.dll、dxgi.dll 都导入 winemetal.dll；winemetal.dll 的 DllMain 调 `__wine_init_unix_call`（Wine 的 winecrt0 里的）：
   - 先拿 `NtQueryVirtualMemory(自己的映像基址, 1000)` 换一个句柄。Wine 在这里 dlopen 和 dll 同名的 .so（`x86_64-windows/x.dll` 对 `x86_64-unix/x.so`），
     答它的 `__wine_unix_call_funcs` 表的地址。
   - 以后每个调用都走 ntdll 导出的 `__wine_unix_call_dispatcher(句柄, 编号, 参数块)`，等于在 Mac 那一侧调 `表[编号](参数块)`。
   - 底座已经填了 `__wine_unix_call_dispatcher`，可是只认 ntdll 自己的句柄，1000 这一类也没做，所以 DllMain 答失败。
     实测三角形程序在底座上进 main 以前就退了，退出码 66，就是 0xC0000142（dll 初始化失败）的低 8 位。
   - Wine 自带的 d3d11 走 wined3d、winevulkan，也要 unix 库，所以这一步不是 DXMT 专用的，有 unix 那一半的 Wine dll 都过这座桥。
2. **winemetal.so 装进来时就要两个库**：`@rpath/winemac.so`、`@rpath/ntdll.so`（LC_LOAD_DYLIB，不是弱链接）。
   - ntdll.so 里只用 `NtSetEvent`（Metal 做完一批活时在 Metal 自己的线程上通知 Windows 那一侧的事件），winemac.so 里一个符号也不用。
   - 实测三种摆法：
     - 替身和 winemetal.so 放在同一个文件夹里，能装；
     - 用符号链接指过去，不能装（dyld 按真实路径算 @loader_path）；
     - **先把两个替身装进来（RTLD_GLOBAL，install name 就是 `@rpath/ntdll.so`、`@rpath/winemac.so`），再从 DXMT 原来的地方装 winemetal.so，能装**，
       NtSetEvent 接到替身上，不用复制 32 MB 的文件。
3. **从窗口拿 Metal 图层**。交换链建起来时调 `CreateMetalViewFromHWND(hwnd, device)`。unix 那一侧做这几步：
   - 用 `dlsym(RTLD_DEFAULT, "macdrv_functions")` 找 Mac 驱动导出的函数表（CrossOver 给 D3DMetal 定的，DXMT 照用）；
   - `get_win_data(hwnd)` 拿到一个结构，只读第 4 个指针 `client_cocoa_view`（客户区的视图）；
   - `macdrv_view_create_metal_view(视图, 设备)` 在它里面加一个带 CAMetalLayer 的子视图，`macdrv_view_get_metal_layer` 拿图层；
   - 最后 `release_win_data`。放掉时调 `macdrv_view_release_metal_view`。
   - 找不到表就按单个符号名再找一遍。
   - 表里另外 15 个（注册表、显示器、窗口位置这些）DXMT 不用。
   - 实测 Rust 编的可执行文件里放一个 `#[unsafe(no_mangle)] pub static`，不加链接参数，同一进程里 `dlsym(RTLD_DEFAULT)` 就找得到、调得通。
4. **画和交给屏幕不在主线程**。DXMT 在自己的线程上 `nextDrawable`、编码、`presentDrawable`，只有建子视图那一下要主线程。
5. DXMT 的三个 dll 另外只导入 ucrt（api-ms-win-crt-*）、kernel32、user32、gdi32、advapi32；winemetal.dll 从 ntdll 只要 `LdrGetDllHandle`、`NtQueryVirtualMemory`、
   `RtlFindExportedRoutineByName`。这些底座都已经能装、能答（window.exe 走过）。

## 量过的（`$S/b270/spike.m`，不进仓库）

两种摆法：
- **甲**：Windows 的主线程就跑在 Mac 的主线程上（底座现在这样），PeekMessage 时顺带取 Cocoa 的事件；
- **乙**：Mac 的主线程只跑 AppKit（Wine 这样），Windows 的主线程另开一条，窗口操作经主线程做。

| 量的 | x86_64（Rosetta） | arm64 |
|---|---|---|
| 主线程上空取一次 Cocoa 事件（甲：每次 PeekMessage 都要付） | 中位 5.5–5.6 µs，p99 6.9–7.3 µs | 中位 3.8 µs，p99 4.6–4.7 µs |
| 另一条线程到主线程来回一次（乙：每次窗口操作付，画一帧不付） | 中位 9.3–9.5 µs，p99 14–15 µs | 中位 5.5–5.8 µs，p99 10.8–11.2 µs |
| 第一次在主线程上建窗口和 Metal 图层（AppKit 起来） | 24–56 ms | 17 ms |
| 别的线程上取图、清屏、交出去、等做完（窗口没摆到屏幕上） | 中位 8.5 ms（120 Hz 一格），读回的像素对 | 一样 |

## 决定

1. **线程照乙摆**，理由：
   - 游戏每帧都调 PeekMessage，有的一帧调很多次。照甲，每次都要多付 5.5 µs，照乙只查底座自己的队列。
     窗口操作（建、显示、挪、改大小）不是每帧都有，每次多 9.4 µs 可以接受。
   - 照甲，别的 Windows 线程要建窗口时，主线程可能正卡在 Windows 的等待里，会死锁。
   - 具体摆法：
     - Mac 的主线程开头只跑 CFRunLoop，挂一个源把 Windows 的主线程另开出来（和 Wine 一样）；
     - 第一次有窗口要上屏幕时才起 AppKit，不开窗口的程序不付那 17–56 ms；
     - Windows 线程的窗口操作经主线程做，画图不经。
2. **unix 库照 Wine 的接口做成通用的**：
   - `NtQueryVirtualMemory` 的 1000 类：照映像找同名的 .so（`x86_64-windows` 对 `x86_64-unix`），dlopen，答 `__wine_unix_call_funcs` 的地址；
     1001（WoW64 那一张表）先答不支持。
   - `__wine_unix_call_dispatcher` 遇到不是 ntdll 的句柄，就在 Mac 那一侧调 `表[编号](参数块)`，编号超出表的长度答错。表的长度 .so 里没写，要想办法：
     Wine 不查，底座至少要挡住空指针。
   - 装 .so 以前先装底座自己的 `ntdll.so`、`winemac.so` 替身（install name 照上面）。ntdll.so 替身的 `NtSetEvent` 转进底座，要能从不是 Windows 线程的 Mac 线程调。
3. **Mac 驱动的表由 keainie-base 自己导出**（`macdrv_functions`，192 字节，次序照 Wine 的 `d3dmetal.c`）：
   - 前 10 个做（`get_win_data` 给的结构前 4 个指针照 DXMT 读的摆，`client_cocoa_view` 是窗口客户区的 NSView；
     建子视图、取图层、放掉都在主线程上做）；
   - 后 14 个先放空指针，DXMT 不用，以后有程序要再说。
4. **DXMT 的 dll 放在哪、怎么排在 Wine 自带的前面**：底座要一个「先在这个文件夹里找 dll」的设置（和 Keainie 给 Wine 打的 `WINEDLLPATH_PREPEND` 一个意思），
   做 unix 库那一轮一起定，不碰 DXMT 组件原来的文件。
5. **三角形题** `tools/nt-answers/triangle.c`：
   - 内容：开窗口；D3D11 建设备和交换链（FLIP_DISCARD，两个缓冲）；着色器运行时用 d3dcompiler_47 编；画一个单色三角形；
     交出去以前读回中心和左上角两个像素；只打每一步的 HRESULT 和像素。
   - 颜色都选 n/255 正好的数，没有舍入问题。
   - Wine k7 + DXMT（`WINEDLLPATH_PREPEND` 指 DXMT 组件）上：每一步都是 0，中心 `FF3300FF`、角上 `000066FF`，和算出来的一样。
   - Wine 自带的 d3d11（wined3d）上，同一个 d3dcompiler_47 编出来的着色器被它拒了（`Failed to parse DXBC`），是 Wine 那一侧的事，不追。

## 往下的次序（画出三角形为止）

1. unix 库（上面第 2 条）和 dll 文件夹（第 4 条）：三角形程序能进 main，DXMT 的 d3d11 建得起设备（还没有窗口图层）。
2. 线程照乙摆：
   - 改了以后，系统调用的速度、整卷、窗口题、管道都不能变；
   - 再量一次 Windows 主线程不在 Mac 主线程上以后，启动多花多少。
3. 真窗口：ShowWindow 时在主线程上建 NSWindow 和客户区的视图，导出 `macdrv_functions`。
4. 三角形要的其余窗口调用：PeekMessage、TranslateMessage、DispatchMessage、DestroyWindow 先做到够用。
   - 销毁的次序照 `Window/destroy_detail`；
   - Codex X-098 提醒，建窗口的回调里线程结束时，窗口会留在表里，一起收拾。
5. 三角形：底座上打的和 Wine k7 + DXMT 一样。之前把 triangle.exe 交给真 Windows 问一次：GitHub 的机器没有显卡，HARDWARE 开不开得了要先看，
   开不了就改成退到 WARP、打印里不带是哪一种。

## 没做的、不确定的

- 主线程上的 AppKit 怎么起：Wine 在 CFRunLoop 的回调里调 `[NSApp run]`。从 GCD 主队列的块里开嵌套的 run loop 时，主队列后面的块会不会被卡住，要实测，
  可能要改用 CFRunLoop 的源，不用 dispatch。
- winemetal.so 有 32 MB（带着 airconv），dlopen 要多久没量；第一次建交换链要多久也没量。
- 按键、鼠标从主线程送到 Windows 线程的消息队列，是这之后的事。
