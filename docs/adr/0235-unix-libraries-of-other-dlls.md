# ADR 0235：别的 dll 的 unix 库

- 状态：已采用（底座轮，接 ADR 0234）
- 日期：2026-12-14
- 依据：
  - Wine 11.0（CrossOver 26.3.0 源码包，LGPL，只当对接线索）：
    - `include/wine/unixlib.h`（`unixlib_handle_t` 是 8 个字节；表里一项是 `NTSTATUS (*)(void *args)`；`__wine_unix_call_funcs`）；
    - `dlls/ntdll/unix/virtual.c` 838 行起（`get_builtin_unix_funcs`：按映像开头找，dlopen、取 `__wine_unix_call_funcs`，没有 unix 库答 STATUS_DLL_NOT_FOUND，库里没有表答 STATUS_ENTRYPOINT_NOT_FOUND）、6200 行起（1000 类先看长度是不是 8，再看是不是自己这个进程）；
    - `dlls/ntdll/unix/loader.c` 1600–1642 行（`find_builtin_dll`：`<路径>/<处理器>-windows/a.dll` 的 unix 库在 `<路径>/<处理器>-unix/a.so`，扩展名换成 `.so`）；
    - `include/minwindef.h` 60 行（unix 库里 WINAPI 是空的，替身的 NtSetEvent 用普通 C 调用约定）。
  - DXMT v0.81 源码（提交 ca4f7fb，LGPL，只当对接线索）：`src/winemetal/unix/winemetal_unix.c` 2549 行（`NtSetEvent` 声明时不带 WINAPI，从 Metal 的线程上调）、函数表中间有一项是 NULL；`src/winemetal/unix/meson.build`（链接时写着要 `@rpath/ntdll.so`、`@rpath/winemac.so`）。
  - 苹果公开的 `<mach-o/loader.h>`（读 `.so` 要装哪些库）、`<mach-o/getsect.h>`（`getsegmentdata`）、`dlopen(3)`、`dladdr(3)`、`man fcntl` 的 F_GETPATH。
  - 实测：本机（macOS 27.2）上底座跑 triangle.exe，旁边放 DXMT 的 d3d11.dll、dxgi.dll、winemetal.dll。

## 背景

ADR 0234 探出来 DXMT 要底座给三样，第一样是 Wine 的 unix 库：winemetal.dll 在 DllMain 里拿自己映像的开头问 `NtQueryVirtualMemory` 的 1000 类，
要它 unix 库（`x86_64-unix/winemetal.so`）里函数表的地址，以后带着这个数调 unix 调用。底座以前只认 ntdll 自己的，1000 类答「不认得这一类」，
DllMain 失败，三角形题进 main 以前就退了（0xC0000142）。

## 决定

1. **映像记得自己从哪个文件来**：`section::Source` 多一个 `origin`（Mac 上的路径），底座的 `MacSource` 用 F_GETPATH 问 macOS；
   映像建的时候记下，`Space::image_at` 按映像的开头找到它。
2. **1000 类照 Wine 答**（`Calls::unix_functions`）：长度不是 8 答 C0000004；不是这个进程照查内存的规矩；地址不是一个映像的开头（映像中间、自己申请的内存）、
   映像的文件不在 `<处理器>-windows` 里、旁边的 `<处理器>-unix` 没有同名 `.so`，都答 C0000135；库里没有 `__wine_unix_call_funcs` 答 C0000139。
   问过的按 `.so` 的路径记下，不再装。装上的不卸，和 Wine 一样。1001 类（WoW64）底座没有，照旧不认得。
3. **运行时自己的不装**：启动时告诉底座运行时放 PE dll 的文件夹（挂成 system32 的那个，`Calls::set_runtime_folder`，路径先解开符号链接），
   旁边 `<处理器>-unix` 里的是 Wine 自己 unix 那一半（`win32u.so` 这些），底座顶替了它们，这些 dll 来问时直接答 C0000135，不去试。
4. **装以前看它要装哪些库**（`unix_libraries::needs`，照 `<mach-o/loader.h>` 读加载命令）：只许系统的（`/usr/lib/`、`/System/Library/`）
   和底座的两个替身。别的不装、说一句：Wine 自己 unix 那一半的库（`win32u.so` 这些）底座还没有，硬装会把 Wine 的 unix 侧带进来。
   只认 64 位、这台 Mac 的处理器的。
5. **替身 `ntdll.so`、`winemac.so`**（源码在 `base/crates/host/unix/`，build.rs 用编底座的同一个 rustc 各编成一个几 KB 的 dylib，
   install name 和 Wine 的一样）：第一次装 unix 库以前装上（RTLD_GLOBAL），unix 库里写着要的这两个名字 macOS 就用它们。
   `ntdll.so` 现在只有 `NtSetEvent`，转给底座（底座装上替身时把自己的函数填进它的 `KEAINIE_BASE_SET_EVENT`）；从任何一条 Mac 线程都能调，
   找进程靠 `Calls::serve_mac_side` 装的那一个（一个进程只有一份替身，放在全局）。`winemac.so` 是空的：winemetal.so 一个函数也不从它拿。
   以后别的 unix 库要更多 ntdll.so 的函数，照样加进替身。
6. **unix 调用照表调**：不是 ntdll 的句柄，先看是不是给出去过的表；编号在表里、那一项不空，就在这条线程上（已经换到 Mac 的栈）调过去。
   表有多长没地方写，装的时候数：从头数到第一项既不是空的、也不指向这个库自己的代码（`__TEXT`）为止，表也得在库的数据段里。
   编号超出的、那一项空着的答 C0000002（Wine 照调，会崩）。DXMT 的表中间就有一项 NULL，一开始数到它就停，后面的都调不到，先改测试再改的。

现在 `.so` 的替身放在编出来的地方（`env!("OUT_DIR")`），底座只在本机和 CI 里跑。以后随底座一起发的时候，替身跟着放进包里、照包里的位置找。

## 测的

- 新测试 `unix_libraries`（两种处理器都跑）：build.rs 编的测试用 unix 库（`unix/fixture_so.rs`，表是「加法、空着、调 NtSetEvent」三项，链接替身）
  放在临时的 `<处理器>-unix`，旁边 `<处理器>-windows` 放一个小 dll 映射进来：1000 类答一张表，再问还是它；长度 4、16 答 C0000004；
  映像中间、自己申请的内存、没有 `.so` 的、不在 `<处理器>-windows` 里的答 C0000135；`.so` 里没有表（拿空的替身当）答 C0000139；
  0 号算出 3 + 4、1 号（空的）答 C0000002、2 号经替身调回底座触发了事件，从别的 Mac 线程调也行；表外的编号、不是给出去过的数都答 C0000002。
  没实现时失败在第一问（答 C0000003），实现了过；表里加了空的那一项以后失败在 2 号（数表停在了空的那一项），改了数法以后过。
- 单测 2 道：`.so` 在哪（`winemac.drv` 也是换扩展名）、只许系统库和替身（读测试用 unix 库的加载命令，有 `@rpath/ntdll.so`）。
- 三角形题（`tools/nt-answers/triangle.c`）在底座上，旁边放 DXMT 的三个 dll（符号链接，F_GETPATH 给的是 DXMT 文件夹里的真路径）：
  以前进 main 以前就退（0xC0000142）；现在 `Triangle/window ok`，DXMT 装上 winemetal.so，经 Metal 问到最高 D3D_FEATURE_LEVEL_11_1、
  用 11_0、建了内部的着色器库，建交换链时停下：DXMT 用 GetWindowThreadProcessId 看窗口是不是这个进程的，底座的
  `NtUserCallHwndParam` 还没做这个子号（答 0、不写进程号），于是说「cross-process swapchain not supported yet」，`Triangle/device 80004005`。
- Wine 自己的 win32u.dll 也来问 1000 类（每个开窗口的程序都有）。没加第 3 条时，它的 win32u.so 过了「要装哪些库」那一关
  （只要系统库和 ntdll.so），装的时候缺替身里没有的 `KeAddSystemServiceTable`，dlopen 当场失败（初始化代码没跑）、说一句、答 C0000135；
  加了第 3 条以后不试、不说，直接答 C0000135。和以前答 C0000003 一样，它照常往下走（窗口题的输出一字不差）。测试里多一个「运行时」文件夹，
  旁边放能装上的测试用 unix 库，加第 3 条以前答成功、失败，加了以后答 C0000135、过。
- 快慢：窗口题（window.exe）改之前、改之后交替各跑 16 次（同一个计时程序里起），中位数 390.7 对 389.1 毫秒，没有变慢；
  `/usr/bin/time` 量 10 轮，墙上、用户态、内核态的中位数都一样（0.34、0.07、0.03 秒）。一开始每次另起计时程序、固定先后量，看着慢 15～20 毫秒，
  加了第 3 条以后同样量法还是慢 9～15 毫秒，而 F_GETPATH 每次只要 1 微秒、一共 12 次，1000 类整个 0.5 毫秒：是量法不稳，不是真慢。
  控制台小程序（debug.exe）两边都是 85 毫秒。
- 整卷 1619 / 1684、按调用 55 / 61 不变，以前对的没有变错（ratchet 0）；窗口题 203 / 231 不变；管道 50 / 50。

## 后果

- 底座第一次装上并调了别人的 Mac 代码：DXMT 的 Metal 部分在底座里跑起来了。别的带 unix 库的 dll（Wine 的、第三方的）走同一条路，
  只要它要的 ntdll.so 函数替身里有。
- 下一步（底座轮）：`GetWindowThreadProcessId`（NtUserCallHwndParam 的 GetWindowThread），再是线程摆法（Mac 主线程只跑 AppKit）、
  真的 NSWindow 和底座导出的 `macdrv_functions`（ADR 0234 的第二、三样）。
- 替身 `ntdll.so` 要的函数会越来越多（`KeUserModeCallback` 这种从 unix 侧回到 Windows 那边的，要等用户态回调能从 Mac 线程开）。

## 后来（2026-12-14）：路径里有符号链接时认不出运行时自己的 unix 库

- GitHub 上的 ci 从加了这道测试的 39f9074 起一直没过（`unix_libraries.rs` 的「运行时自己的：答找不到 dll」那一句答了成功），本机一直过，
  每轮只看了答案机，没有发现。
- 原因：`set_runtime_folder` 先把放 dll 的文件夹解开符号链接再记，测试设它的时候那个文件夹还没建，解不开就照原样记；
  映像的路径是 F_GETPATH 问出来的真路径。CI 机器上测试目录的路径里有符号链接，两边就对不上，运行时自己的 unix 库被当成别人的装上了。
  本机把编译目录放在一个符号链接后面，同样的错就出来了。
- 改成解开要比的那个 unix 文件夹本身，还没有的解开上一层再接上名字（`unix_libraries::real`）。测试改成经过符号链接告诉它、
  放 dll 的文件夹这时还没有，改之前本机也过不了。
- 以后每轮提交后也看 ci 和 smoke 的结论，不只看答案机。

## 后来（2026-12-14）：第 3 条改了，替身成批过桥

- [ADR 0263](0263-runtime-unix-libraries-and-batched-stand-in.md)：第 3 条只留底座顶替了的三个（`ntdll.so`、`win32u.so`、`winemac.so`）不装，
  运行时里别的 unix 库（声音驱动这些）和别人的一样装；装以前读符号表，替身缺函数就不装并一次说全。第 5 条的替身 ntdll.so 不再一个函数一个槽，
  改成一份名单（`base/crates/host/unix/ntdll_calls.rs`）两边 `include!`，按编号进底座的同一个入口。
