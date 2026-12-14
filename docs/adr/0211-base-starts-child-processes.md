# ADR 0211：底座开子进程：每个子进程另起一个底座，私有通道交回完整的退出码

- 状态：已采用
- 日期：2026-12-13
- 靠的是：第一性 1（真程序要开子进程：启动器、安装程序、浏览器、游戏的崩溃报告），第一性 2（ADR 0209 的 15 道真 Windows 答案当门禁），
  第一性 3（父子直接说话，不经中间的服务端）；Codex T-203、T-220 的路线建议（A 路），代码自己写

## 背景
- 底座以前开不了进程：`NtCreateUserProcess` 答 `C0000002`，`CreateProcessW` 失败。ADR 0209 问了真 Windows 15 道开子进程的题，
  底座只对了 `bad_directory`（Wine 的 kernelbase 先查当前文件夹，没到底座）。结束进程的 15 道（`NtTerminateProcess/`）也要先开得了进程，0 / 15。
- 一个 Windows 进程在底座上就是一个 Mac 进程（程序的代码和底座在同一个进程里）。子进程也要有自己的地址空间，所以另起一个 Mac 进程是最直接的。
- Mac 的退出码只有 8 位：`ExitProcess(0x12345600)` 在 Mac 上变成 1（ADR 0209 的 `return`）。完整的 32 位要另外交回。

## 决定
- **开法（A 路）**：`NtCreateUserProcess` 再执行一次 `keainie-base` 自己（`std::env::current_exe`），带私有的 `--child <ntdll.dll> <程序.exe>`，
  不经 shell。父子之间一条本地套接字（`socketpair`），在子进程里放在 3 号 fd，子进程拿到后标上 `CLOEXEC`，孙子进程不继承它。
  子进程用和父进程同一个 ntdll.dll、同样的盘（`Z:` 是 `/`，`C:` 是底座自己的文件夹）。
- **消息**（`base/crates/host/src/child.rs`，1 字节种类、4 字节长度、内容）：
  - 父 → 子 `START`：程序的 Windows 路径、当前文件夹、命令行、环境变量，都从程序给的启动参数（`RTL_USER_PROCESS_PARAMETERS`）里读。
    Mac 的环境变量不进 Windows 那边（和 ADR 0133 一样）。
  - 子 → 父 `READY`：exe、ntdll.dll 放好了，主线程挂着；带进程号、主线程号、PEB 在哪。`FAIL`：没装成，带状态码。父进程等到其中一个才返回。
  - 父 → 子 `RUN`：主线程第一次恢复到 0。Wine 的 kernelbase 总是挂着开（`THREAD_CREATE_FLAGS_CREATE_SUSPENDED`），
    没要 `CREATE_SUSPENDED` 时自己调 `NtResumeThread`（`dlls/kernelbase/process.c`，LGPL，只当对接的依据）。
    装载器、dll 的初始化都在放行以后才跑，和真 Windows「挂着开时还什么都没跑」一样（`CreateProcess/suspended`）。
  - 子 → 父 `EXIT`：完整的 32 位退出码，在 `_exit` 前发。
- **父进程这边的进程和线程**：
  - 进程句柄指着 `MacProcess::Child`：进程号、PEB、退出码由子进程报的和收尾线程记的来。查进程第 0 类时第一格是退出码（还在跑是 `0x103`）。
  - 线程句柄指着主线程的替身 `Thread::elsewhere`：线程号、进程号是子进程的（`GetProcessIdOfThread`，`CreateProcess/ids`），挂起 1 次，
    恢复到 0 时发一次 `RUN`。它不算这个进程「还有几条线程在跑」，结束时也不动这个数。
  - 每个子进程一条收尾线程：读到 `EXIT` 或者通道断了，再等 Mac 进程真的结束（`waitpid`），才把退出码记到进程和主线程上、叫醒等的人。
    所以等进程、等主线程，醒来时读到的都是完整的退出码（`CreateProcess/return`、`/after_exit`）。
    没交回退出码就没了（被信号结束、崩了）：用 Mac 的退出码，0 换成 1，不让失败看着像成功。
  - 只剩一条线程又要一直等时，以前直接答「没人能触发」；现在还有子进程在跑就照常等，它结束时会叫醒。
- **结束子进程**（`NtTerminateProcess` 给子进程的句柄）：记下给的退出码，对 Mac 进程发 `SIGKILL`，收尾线程照常收，退出码是给的那个；
  已经结束的答 `C000010A`。
- **开之前先查程序**：照属性表 `PS_ATTRIBUTE_IMAGE_NAME` 的 NT 路径找到 Mac 的文件，照 `NtCreateSection` 建映像节的规矩看它是不是 exe
  （`base_nt::image::status_of`：不是 MZ 答 `C000012F`，Wine 的 kernelbase 照它去找 `.bat`、`.com`），不是就不开进程。
  文件不在答 `C0000034`（`CreateProcess/missing_exe` 的错误号 2）。程序是个文件夹答 `C00000BA`：没问过，照打开文件时「要文件给了文件夹」说。
- **属性表**：要 `CLIENT_ID` 的写进程号、线程号。顺带改了 `NtCreateThreadEx`：以前 `CLIENT_ID` 的进程号一格写 0，
  现在写这个进程的号（文档「CLIENT_ID」：两格是进程号和线程号）。
- 参数位置（启动参数里的字符串、属性表的种类号）照 Wine 的 `include/winternl.h`（LGPL，对接用），和底座 `base_nt::start` 摆的一样。
  启动参数里的字符串指针看 `Flags` 的最低位：有是真地址，没有是从开头算的偏移。

## 结果
- `probe.exe only CreateProcess`：**12 / 15**（以前 1）。整卷两栏 **1398 → 1424**、**1404 → 1430**（共 1459），多对 26 道，没有一道原来对的变错：
  - `CreateProcess/` 多对 11 道：return、command_line、app_name、environment、inherit_environment、directory、default_directory、missing_exe、ids、
    still_active、suspended；
  - `NtTerminateProcess/` 0 → **14 / 15**（结束别的进程、结束已经结束的、没权限、关了的句柄这些，题本身要先开子进程）；
  - `exception/unhandled_with_filter`（子进程里没人接的异常，父进程看退出码）。
- 按调用照旧 **41 / 47**：`CreateProcess` 12 / 15、`NtTerminateProcess` 14 / 15，都还没全对。
- 粗量：`probe.exe only CreateProcess`（开 14 个子进程）底座 0.85 秒、空跑 0.06 秒，平均每个子进程约 56 毫秒；
  同一组在 Wine k7（服务端已经开着）2.24 秒、空跑 0.18 秒，约 147 毫秒。Wine 那边 15 道全对、多做了三道要等的题，所以只当参考，不算比赢了。

## 还没做（下一步）
- `CreateProcess/after_exit`：子进程要打开父进程建的命名事件，等它触发了才退出。底座的命名对象只在一个进程里（ADR 0147），
  跨进程要有一处大家都看得见的名字。这是下一个要定路子的地方（谁持有、怎么等、进程结束时谁收），先写 ADR 再做。
- `CreateProcess/inherit_on`、`/inherit_off`：句柄继承（`bInheritHandles`、句柄的继承标志）。要把能继承的句柄指着的东西带到子进程，
  文件可以传 fd，事件这些要跟着上一条一起定。
- `NtTerminateProcess/null_ends_other_threads`：`NtTerminateProcess(NULL)` 结束别的线程（ADR 0194 留下的），和子进程无关。
- 子进程的主线程替身不知道 TEB 在哪（查线程第 0 类答 0）；查子进程只答第 0 类，别的类答 `C0000002`。
- 父进程结束时子进程照常跑下去（Windows 也是这样）；父进程还没放行就没了的，子进程不跑、直接结束。
- 开之前查 exe 时把整个文件读一遍，子进程装的时候又读一遍：大的游戏 exe 会多花时间。以后改成只读文件头，或者和映像的缓存共用。

## 后果
- 每个子进程一个 Mac 进程，加一条父进程这边的收尾线程。不建常驻的服务端：没有中间一跳，开、等、结束都是父子直接说话。
- 以后要跨进程的东西（命名对象、句柄继承、等别的进程）都从这条通道或它的后继上长，不另开一套。

## 后来：收尾的几处时序（2026-12-13，Codex T-224 审出来的）
- **交回的退出码不会被迟到的结束请求盖掉**：收尾线程一读到 EXIT 就在状态锁里记下，之后父进程再结束它答 C000010A
  （和 `NtTerminateProcess/already_exited` 一样）。结束请求先受理、那边又刚好交回了的，照结束请求给的码。
- **信号不会发给别人**：收尾先 `waitid(…, WEXITED | WNOWAIT)` 等它结束但不收，收（`wait`）和定退出码都在状态锁里；
  结束请求在同一把锁里先 `waitid(… | WNOHANG | WNOWAIT)` 看它是不是已经没了，没了就答 C000010A，`kill` 失败答 C0000001、什么都不记。
- **一直等不会错答「没人能触发」**：收尾先叫醒（世代加一）再减「还有几个子进程」；只剩一条线程又要一直等时，
  除了没有子进程，还要从查等的东西以来世代没变过，变了就再看一次。
- **挂着就结束的子进程**：替身线程结束时放掉放行用的通道，之后恢复不再发 RUN。
- **命名管道**：两端建好马上设 `FD_CLOEXEC`（没人连的那一端在实例里等着，以前会被这时开的子进程继承）。
- 测试：`child.rs` 5 道（状态的规矩）、`thread.rs` 1 道、`calls.rs` 1 道、`files.rs` 1 道，都先看着失败再改。整卷照旧 1424 / 1430，没有一道变错。
- 还没做（Codex T-224 列的，没有实际出错的证据，先记着）：READY 以后往程序内存写句柄失败时不放行、收回句柄；
  收尾线程开不起来时撤回；读帧被信号打断时接着读；握手的 60 秒只管一段；主线程比进程先结束时两边的退出码分开；
  控制通道的 SIGPIPE 显式保护（现在靠 Rust 程序启动时忽略 SIGPIPE）。

## 后来：标准输入输出和能继承的句柄交给子进程（2026-12-13，底座定型轮）
- **做法**：`NtCreateUserProcess` 的进程标志有 `PROCESS_CREATE_FLAGS_INHERIT_HANDLES`（CreateProcess 的 bInheritHandles，号码照 Wine 的
  `include/winternl.h`）时，把句柄表里标了继承的句柄交给子进程；属性表给了 `PS_ATTRIBUTE_HANDLE_LIST`（文档「UpdateProcThreadAttribute」的
  `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`）的只交其中的。号码、权限和父进程一样，继承、关不掉两个标志照搬（文档「Handle Inheritance」）。
  - 有 fd 的（磁盘文件、管道、控制台）才交得过去：开子进程时在 fork 以后、exec 以前把 fd 放到子进程的 4 号起（3 号是通道），
    先都复制到最大的号码上面再放到位，免得要放的号码上正是另一个要挪的。START 里带着每个句柄的号码、权限、标志，和重新包成文件要的三项
    （系统记不记位置、是不是盘的根、管道配额）。子进程在开别的句柄以前把它们放到同样的号码上（`Handles::insert_at`）。
    fd 交过去是同一个打开的文件，当前位置、追加都共用，和 Windows 继承的句柄指着同一个文件对象一样。
  - 没用 `SCM_RIGHTS` 经通道传：继承只在开进程那一刻发生，exec 时放好最简单，也不用管辅助数据和普通读混在一起。
  - 启动参数里的三个标准句柄（hStdInput 这些）一起带过去：子进程里是继承来的句柄就照用；不是（没给、给了不能继承的）就照以前
    用子进程这个 Mac 进程自己的标准输入输出（没问过真 Windows 给了不能继承的句柄会怎样）。
- **还不交的**：事件、互斥这些没有 fd 的对象（`CreateProcess/inherit_on`、`inherit_off` 用的是命名事件），要跟着跨进程的命名对象一起定。
  关上时删掉（FILE_DELETE_ON_CLOSE）和命名管道的实例留在父进程那边：子进程关了不删，父进程最后关了才删（没问过）。
  单子里有没标继承的句柄时不交、不报错（没问过）。
- **结果**：第四十二批的 `CreateProcess/stdio_roundtrip`、`stdio_empty`、`stdio_hold` 和真 Windows 一模一样（退出码 3b000d27、3b000d07，
  读到头是 109）。整卷 **1438 → 1441**、补丁版 **1444 → 1447**（共 1476），变的只有这 3 道；按调用照旧 42 / 48（`CreateProcess` 15 / 18）。
  测试：句柄表 2 道（放在指定号码、只列标了继承的）、通道 1 道（启动信息带上标准句柄和继承的句柄），都先编译不过再实现。
- **cmd 的管道通了**：Wine 的 `cmd.exe /c "echo zz| …\sort.exe"` 出 `zz`，三个排序、`sort | findstr` 两段也对。
  但写进文件时 10 次里有 1 次没输出：底座还没做 `NtWaitForMultipleObjects`，cmd 等不了管道里的几个进程就先退出，子进程跟着父进程结束。
  另外底座给程序的环境变量是空的、没有 PATH，cmd 只认完整路径（起始环境是第四十四批题稿 T-237 要问的）。

