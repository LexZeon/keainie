# 0162：第 ② 关先走通 ntdll.dll 自己的启动流程

- 状态：已采用（开关做好了，进得去，还没跑通）
- 日期：2026-12-13
- 关联：ADR 0119（自己的底座、五关）、ADR 0120（先广后深）、ADR 0132（低地址和入口）、ADR 0133（启动数据、直接接导入）、
  [人流统计](../research/nt-traffic.md)（B108）

## 背景
第 ① 关是绕过 ntdll.dll 自己的启动流程过的：底座放好 ntdll.dll 和 exe，自己接上 exe 从 ntdll 导入的函数，再直接跳进 exe 的入口
（`base/crates/host/src/run.rs`）。只导入 ntdll 的最小程序这样能跑。

2026-12-12 让整卷（`answers.exe`）经底座跑了一次：退出码 126，底座说「还没做：有线程局部变量（TLS）的程序」。
TLS 只是第一个拦住它的。探针还导入 KERNEL32、ADVAPI32、SHELL32 和 C 运行库的一组 `api-ms-win-crt-*`，一共 12 个 dll。
真实的程序都是这样：装 dll、按依赖顺序跑各自的初始化、准备 TLS、给 C 运行库备好命令行和环境，这些都要做。

这些事 ntdll.dll 自己的装载器会做。Wine 的 unix 侧放好 ntdll.dll 以后，从 `LdrInitializeThunk` 进去，剩下的都由 ntdll.dll 的 PE 侧完成，
最后用 `NtContinue` 跳到 `RtlUserThreadStart`，再经 kernel32 到 exe 的入口。

## 决定
第 ② 关的第一件事，是让底座照 Wine unix 侧的接法进 ntdll.dll 自己的启动流程，不自己写装载器。
接口照 Wine 的源码（CrossOver 26.3.0，LGPL）读，只读接口，不抄实现：

1. **进去的那一刻**（`dlls/ntdll/unix/signal_x86_64.c` 的 `call_init_thunk`）：在栈底下 16 字节对齐处放一个 `CONTEXT`，
   其中 `Rip` = `RtlUserThreadStart`、`Rcx` = exe 的入口、`Rdx` = PEB、`Rsp` = 栈底 − 0x28；
   然后把 `rcx` 设成这个 `CONTEXT` 的地址，`rsp` 设成它下面 8 字节，跳到 `LdrInitializeThunk`。
2. **ntdll.dll 里要填的变量**（`dlls/ntdll/unix/loader.c` 的 `load_ntdll_functions`）：
   `__wine_unix_call_dispatcher` 填底座自己的入口，`__wine_unixlib_handle` 填一个底座认得的数。
   系统调用的入口第 ① 关已经接好（ADR 0132），`__wine_syscall_dispatcher` 要不要也填，跑起来看。
3. **unix 调用**（ntdll 的 9 种，`dlls/ntdll/unixlib.h`）：底座自己接。
   - 写调试输出：写到终端。
   - 精确时间：照 `NtQuerySystemTime` 的办法。
   - 通知装了一个模块：什么都不做。
   - 装 `.so` 的 dll、回退它的栈：不支持，底座只用 PE 的 dll。
   - 问 wineserver（`wine_server_call`）和另外 3 种：报「没做」，在终端里记下是谁要的。
     底座不用 wineserver，PE 侧直接问它的那些事，以后换成系统调用或者在进程里做。
4. **dll 从哪里找**：Wine 的 PE 侧按环境变量 `WINEDLLDIR0`、`WINESYSTEMDLLPATH` 这些找自带的 dll（`dlls/ntdll/loader.c`）。
   底座把这些变量指到钉死的运行时里的 `x86_64-windows` 目录；PE 侧开文件用的名字底座要认得出来（`NtOpenFile` 已经有了，名字的写法要核对）。
5. **还差的系统调用**：打印一行字的程序走 Wine 自己的启动流程要用 34 种，底座有 21 种，还差 13 种（次数按人流统计）：
   | 类 | 调用 |
   |---|---|
   | 注册表（5 种，39 次） | `NtQueryValueKey` 20、`NtCreateKey` 9、`NtOpenKey` 6、`NtSetValueKey` 2、`NtOpenKeyEx` 2 |
   | 语言区域（4 种，10 次） | `NtGetNlsSectionPtr` 6、`NtQueryDefaultLocale` 2、`NtSetDefaultLocale` 1、`NtInitializeNlsFiles` 1 |
   | 文件（2 种，4 次） | `NtCreateFile` 2、`NtFsControlFile` 2 |
   | 线程（2 种，3 次） | `NtGetNextThread` 2、`NtContinue` 1 |

   注册表先做成进程里的，开始是空的：读不到的照真 Windows 报找不到，底座记下读了哪些键，再决定要预先放进哪些。
   语言区域的数据用运行时自带的 `.nls` 文件，做成 section 映射给程序。
6. **开关**：先给 `keainie-base` 加一个开关走这条路，旧的直接跳入口那条路留着，直到新路能跑 hello.exe。之后新路成为默认，旧路删掉。

## 进展
2026-12-13，第 1、2、3、6 条做好了：`keainie-base --ntdll-start <ntdll.dll> <exe>`。
- `CONTEXT` 照文档「CONTEXT structure」排（`base/crates/nt/src/context.rs`），段寄存器照这台机器真在用的填（Wine 也这样）。
- unix 调用（`base/crates/host/src/unix.rs`）：调试输出、精确时间、通知装了模块，这 3 种底座回答；其余报「没做」，每种在终端里说一次。
- 底座处理不了的坏地址，进程结束前在终端说一句在哪条指令、碰了哪个地址（不能用调试器，见困难地图）。
- 旧的近路照旧是默认，第 ① 关的测试都过。

hello.exe 第一次走这条路（k6 的 ntdll.dll）：
- **进去了。** ntdll.dll 的 PE 侧跑了 17 个系统调用：
  申请、释放内存，开工作目录和 `C:\windows`（底座还没配盘符，照规矩报找不到），开、建注册表键（没做），查令牌、查内存等。
  它还经调试输出那条 unix 调用打了一行 Wine 自己的提示（打不开工作目录），说明 unix 调用的入口接通了。
- **然后崩了，两处都是底座没照 Wine 的 unix 侧备好线程数据块：**
  1. Wine 的 64 位 ntdll.dll 认定线程数据块是 0x3800 字节：64 位 TEB（0x2000）、32 位 TEB、0x800 字节的调试输出缓冲区
     （`dlls/ntdll/thread.c` 的 `get_info`，`unix/unix_private.h` 的 `teb_size`）。底座只给了 0x3000，自己还占着 0x2000 那一格，
     调试输出写到了块外面（release 编译时崩在 `__wine_dbg_strdup`）。
  2. Wine 的 unix 侧建线程时先填好几项（`unix/virtual.c` 的 `init_teb`）：activation context 栈的指针和它的链表头、静态 Unicode 缓冲区。
     底座没填，指针是 0（debug 编译时崩在 `RtlFindActivationContextSectionString` 读地址 0）。
- 下一步：线程数据块照 Wine 排到 0x3800，底座自己那一格挪到它后面；照 `init_teb`、`init_peb` 核对 TEB、PEB 里 unix 侧该填的每一项，
  有真 Windows 答案的按答案填，没有的先出题问。

2026-12-13 第二步，线程数据块照 Wine 排好：
- 每条线程要 0x4000 字节：前 0x3800 照 Wine（64 位 TEB、32 位 TEB、调试输出），底座自己那一格放在 0x3800。
  真 Windows 的标准答案只问 TEB 和 PEB 在不在同一块里（`start_peb_and_teb`），不问大小，改大不影响。
- 照 `init_teb` 填 4 样：activation context 栈的指针和它的空链表、静态 Unicode 串（最多 261 个字符、缓冲区在 TEB 里）、
  栈预留那一块的开头（`DeallocationStack`，Wine 的 `virtual_alloc_thread_stack` 填）。32 位 TEB 里的那几项 64 位程序用不到，没填。
  进程号、线程号（`ClientId`）底座还没有，先不填，用到了再说。
- 结果：**hello.exe 不崩了。** ntdll.dll 的初始化走完，去 `C:\windows\system32` 找 kernel32.dll；
  底座还没配盘符，找不到，ntdll.dll 照规矩说「could not load kernel32.dll, status c0000135」、退出（退出码 0x35）。
  debug 编译的卡死也没了：带不带 `KEAINIE_BASE_VERBOSE` 各 3 次都正常结束；把布局改回 0x3000 又卡住，
  所以卡死也是调试输出写出了数据块（多半写坏了紧挨着的别的内存）。
- 测试：`tests/threads.rs` 查这 4 样和调试输出那块（改之前失败）；`tests/run_exe.rs` 查 hello.exe 走到「找不到 kernel32.dll」、
  不崩、30 秒内结束；布局改回原样时它报「卡住了」。
- 下一步：定 C: 对到哪里（ADR 0157 留到「接真 ntdll 时再定」），让 ntdll.dll 在 `C:\windows\system32` 找到 kernel32.dll。

## 不选的路
- **底座自己写装载器**（装 dll、跑初始化、准备 TLS）：做的是 Wine 的 PE 侧已经做了的事，和真 Windows 也差得更远。
  将来换掉借来的 ntdll.dll 的时候，自己的 ntdll.dll 里本来就要有装载器，写在 Mac 这一侧的会白写。
- **先把单题做到 28 种**：单题分数能涨，但整卷一题都答不了，第 ② 关还是过不了。13 种里注册表和文件那 7 种本来也在这条路上，顺路做。

## 怎么算这一步做成了
- hello.exe 经 `LdrInitializeThunk` 进去、经 `NtContinue` 到自己的入口，打印一行字，退出码 0；
  进程里没有 wine 的库，wineserver 前后一样（和第 ① 关同样查）。
- 然后整卷：`answers.exe` 经这条路跑完，和真 Windows、k7 的答案对照，记进记分牌的「整卷」一栏。

## 什么数据出现就改主意
- PE 侧直接问 wineserver 的次数多、种类杂：说明这条路要在进程里补一大块 wineserver 的活，先量清楚再定。
- ntdll.dll 的 PE 侧要的东西多到底座里堆满 Wine 特有的接口：考虑提前写自己的 ntdll.dll（ADR 0119 的第三阶段）。
