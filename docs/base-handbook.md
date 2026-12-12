# 底座攻坚手册

每轮开头读这一页，结尾更新它。决定和理由在 [ADR 0119](adr/0119-own-base.md)。

## 现在在哪
- **第 ① 关，开始写代码了**：`base/crates/pe` 能读 exe、dll，摆成装进内存以后的样子，改好重定位，按名字查导出。
  64 位、32 位的 exe 和 dll 都和链接器的结果逐字节相同，真的 ntdll.dll 也摆对了（[ADR 0122](adr/0122-map-image-like-real-windows.md)）；老式文件不改、返回「不在首选地址」（[ADR 0125](adr/0125-only-dynamicbase-images-relocated.md)）。
  `base/crates/host` 把它们真的映射进内存、按节设好权限，**第一次执行了 Windows 代码**：自己编的 dll，还有借来的 ntdll.dll 里几个纯计算的函数
  （[ADR 0127](adr/0127-first-windows-code.md)）。还没有线程数据块和系统调用，跑不了完整的程序，所以分数还是 0。
- 工具：人流统计（B108，[nt-traffic.md](research/nt-traffic.md)）说清要写哪 34 种系统调用；
  标准答案机（B109，[nt-answers.md](research/nt-answers.md)）有 21 种的题和真 Windows 的答案。
- 记分牌（[ADR 0120](adr/0120-base-breadth-then-depth.md)、[ADR 0121](adr/0121-answers-from-real-windows.md)、[ADR 0123](adr/0123-scoring-undocumented-calls-and-ratchet.md)，一种调用的题全对才算 1 分，满分最多 28）：

| 谁 | 分数 | 对的题 |
|---|---|---|
| 自己的底座 | **0 / 21**（已写、未验证 0） | 0 / 144 |
| k6（参照） | 13 / 21 | 119 / 144 |

- **下一步**：给线程准备 TEB（线程数据块）和 PEB，写进 `gs:0x30`、`0x58`、`0x60`（做法和代价见知识地图、ADR 0119 补充），
  核对办法：执行 ntdll.dll 里读 TEB 的小函数（比如 `RtlGetLastWin32Error`、`RtlSetLastWin32Error`），存进去的值要读得回来；返回 Mac 代码以后，Rust 的线程局部变量和打印照常。
  测试里先确认 macOS 自己没在用这几格，用完恢复原值。
- 下一步的第一条命令：`grep -n "gs:0x30\|_thread_set_tsd_base\|amd64_set_gsbase" ~/.keainie/build/wine-cx/src/wine/dlls/ntdll/unix/signal_x86_64.c`。
- 节奏：3 轮底座（B108、B109、PE 装载）、1 轮主线（k7 验证，ADR 0124）做完了。第二组底座轮做了 2 轮（老式文件、第一次执行 Windows 代码），**还有 1 轮底座**，再 1 轮主线（B110，32 位画图提速）。

## 目标
从零写出自己的 Windows 底座，把闲着的性能放出来。用户的原则：「短链原则不在短，在创造性的留出与释放性能。」
收益看减少多少等待和往返，不看少几层。
算过一笔账（B108）：图形程序一帧里，系统调用和 wineserver 请求合计不到 1%，**省这两种桥几乎不会提高帧率**；能赚的是启动（约六分之一的时间在问 wineserver）
和等待、读文件多的程序。D3D 到 Metal 走的是另一种桥（unix 库调用），还没数，不在这个结论里；提高帧率的线索多半在占满的渲染线程上。

## 造桥的原则
1. 先数人流，先写走得最多的。
2. 能不过桥就不过：只关本进程的事在进程里解决，真要跨进程的才找协调者。
3. 要过就成批过，能不等就不等。
4. 每种请求自带次数和耗时计数，默认关。
5. 通用：不认游戏名，不认芯片型号；每个 Windows 行为都有公开文档或真 Windows 的实测当依据，写在代码旁边。

## 知识地图
依据分四种：文档（微软公开文档）、实测（真 Windows 上的结果）、参考 Wine（读了源码，只用于 Wine 的内部接口）、还不知道。

| 问题 | 现在知道的 | 依据 |
|---|---|---|
| unix 侧启动时要从 ntdll.dll 取什么 | 12 个导出：`LdrInitializeThunk`、`RtlUserThreadStart`、`KiUserExceptionDispatcher`、`KiUserApcDispatcher`、`KiUserCallbackDispatcher`、`KiRaiseUserExceptionDispatcher`、`DbgUiRemoteBreakin`、`LdrSystemDllInitBlock`、`__wine_ctrl_routine`、`__wine_syscall_dispatcher`、`__wine_unix_call_dispatcher`、`__wine_unixlib_handle` | 参考 Wine：`unix/loader.c` 的 `load_ntdll_functions` |
| Windows 代码怎么找到 TEB（每个线程的数据块） | 从 `gs:0x30` 取。macOS 自己也用 gs 存线程数据，Wine 把 TEB 的三项直接写进对应位置：`0x30`（自己的地址）、`0x58`（TLS 指针）、`0x60`（PEB） | 参考 Wine：`unix/signal_x86_64.c` |
| 这样写有什么代价 | `0x60` 那一格系统的 `localtime` 会用，Wine 把 `localtime` 换成了自己的。`0x30`、`0x58` 苹果在公开的源码里写明为 Windows 留空，但不是承诺；Go 的运行时也用 `0x30`，进程里不能有 Go 代码 | 参考 Wine；苹果公开的 libpthread、xnu 源码（ADR 0119 补充） |
| 系统调用从 Windows 这边怎么进来 | ntdll.dll 里每个 Nt 函数把编号放进 eax，跳到 `__wine_syscall_dispatcher` 指向的地址；参数在 r10、rdx、r8、r9 和栈上。编号的高位选表（0 是 ntdll，1 是 win32u），低 12 位是表里的序号。k6 的 ntdll 在返回后依赖 `gs:0x30` 仍然指着 TEB | 参考 Wine：`unix/signal_x86_64.c` |
| 过一次桥有多贵（k6） | 程序调用自己的函数 2 纳秒，调用系统 DLL 里的小函数 2～3 纳秒，一次最便宜的系统调用（等一个已经好了的事件）约 86 纳秒，两个线程用事件叫醒对方一个来回约 4.6 微秒，问一次 wineserver 约 8～10 微秒 | 实测：[nt-traffic.md](research/nt-traffic.md)、[mach9-compare.md](research/mach9-compare.md) |
| 第一次映射 exe、dll 时谁改重定位 | 带 DYNAMICBASE 的：真 Windows 由系统改好，返回成功，文件头的 ImageBase 也改；同一个映像的第二份视图不再改，返回 40000003。Wine 留给 ntdll.dll 改。不带 DYNAMICBASE、或者去掉了重定位的：系统不改，返回 40000003 | 实测：[nt-answers.md](research/nt-answers.md) 的 `image_*` 题（ADR 0122、0125），只测了 64 位 |
| 34 种里哪些没有公开文档 | 6 种：NtGetNlsSectionPtr、NtInitializeNlsFiles、NtGetNextThread、NtContinue、NtQueryDefaultLocale、NtSetDefaultLocale。照借来的 ntdll.dll 的约定写，不算分 | 文档网站查不到页面（ADR 0123） |
| 第一条 Windows 指令之前要备好什么 | 第一个 TEB 和 PEB、共享数据页、进程参数（命令行、环境变量、标准输入输出）、主程序和 ntdll.dll 的映像、线程栈、API 集合表 | 参考 Wine：`start_main_thread` |

## 困难地图
每碰到一个难点记三样：卡在哪（能复现的步骤或数据）、它排除了哪条路、下一步试什么。

| 难点 | 卡在哪 | 排除了什么 | 下一步 |
|---|---|---|---|
| unix 库调用（DXMT 这类）的次数数不出来 | Wine 的跟踪只有系统调用和 wineserver 请求，没有 unix 库调用 | — | 写自己的入口时自带计数 |

## 每轮规矩
- 留下一个能跑的提交。一条路 3 次不通就换，记进困难地图。连续 5 轮分数没动，叫顾问一起复盘。
- 分数只许升不许降，和真 Windows 对上了才算分。底座拿到第一分时，把 `answers.sh ratchet` 接进 CI（现在只跑它的自测）。
- 先深还是先广这类选择，写三行：依据的数字、推出的做法、什么数据出现就改主意（ADR 0120）。
- 过关、没过关、换路时，告诉顾问（3 行以内）和用户（白话：过没过、数字、下一步）。
