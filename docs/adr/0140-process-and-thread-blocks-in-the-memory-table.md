# 0140 进程、线程的数据块和启动参数从内存表里要

- 状态：草稿（arm64 上测过；x86_64 上执行 Windows 代码的测试要等 Rosetta 恢复）
- 日期：2026-12-12

## 背景
程序启动时，系统先替它备好几块内存：进程数据块（PEB）、每条线程的线程数据块（TEB）、启动参数、主线程的栈。
底座以前用 Mac 自己的内存给它们（`Region`），内存表里没有，程序用 `NtQueryVirtualMemory` 查会说是空的，和真 Windows 对不上。
上一步（ADR 0139）已经把 exe 和 ntdll.dll 登记进了内存表，这一步登记这几块。

## 先问真 Windows
`tools/nt-answers/probe.c` 加了 `q_start_memory`，问 10 道（`NtQueryVirtualMemory/start_` 开头），只在整卷里问：要在主线程上问，单题的 dll 不在主线程上。
字段位置照文档「TEB structure」「PEB structure」自己算，栈照 `NT_TIB` 和文档「Thread Stack Size」。2022、2025 两个版本答得一样，64 位、32 位各一份：

| 题 | 答案（64 位） |
|---|---|
| PEB、TEB、启动参数 | 都是程序私有的（MEM_PRIVATE）、已提交、能读能写，申请时也是能读能写 |
| PEB 和主线程的 TEB | 在同一块里，TEB 紧接在 PEB 后面一页（32 位程序隔 3 页：中间是 64 位的那一份） |
| 启动参数 | 另一块，不从页开头放 |
| ntdll.dll 的代码 | 映像，申请时 PAGE_EXECUTE_WRITECOPY，现在能执行、能读 |
| 主线程的栈 | 预留的大小是 exe 文件头的 SizeOfStackReserve；从 StackLimit 到 StackBase 一整段已提交、能读能写；StackLimit 下面一页是保护页（能读能写 + PAGE_GUARD）；最底下只预留 |

第一次问的时候还问了它们在那一块里的偏移，两遍运行对不上（地址随机，每次不一样），CI 在「两遍要一样」那一步停了。
改成只问不变的关系（在不在同一块、隔多远、是不是从页开头放）以后，两遍一样。CI 的「单题和整卷要一样」那一步也把这 10 道列进了「只有整卷有」。

## 决定
1. 新的 `base/crates/host/src/blocks.rs`（两边都编译，arm64 上能测）：
   - `Blocks` 是要内存的地方。真跑程序时是内存表：和程序调用 `NtAllocateVirtualMemory(MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE)` 一样，
     起点按 64 KB 对齐，清零；
   - `ProcessBlocks`：一块里放 PEB 一页，紧接着主线程的 TEB；启动参数另要一块，摆好后把地址和映像基址填进 PEB；
     别的线程的 TEB 各要一块，线程结束时还回去；进程没了，PEB 那一块和启动参数都还回去。
2. 启动参数从块的开头放。真 Windows 的不从页开头放，前面还有别的东西，偏移每个版本都不一样（2022 是 0xb200，2025 是 0xc6a0），地址本身也是随机的，
   程序不该依赖，所以**这一道故意不照做**，测试里写明了。
3. 主线程结束时，它的 TEB 留在 PEB 那一块里，不还，那个位置也不再给后来的线程，免得新线程拿到旧的内容。
4. 启动参数只能备一次，而且要在有线程以前备：`set_start` 要 `&mut`，有线程拿着 TEB 时编译器不让叫；备第二次返回错误。
5. 启动程序（`run.rs`）用 `Process::in_table`，从内存表要。`Process::new` 留着，用 Mac 自己的内存，只给测进出 Windows 代码的老测试用（它们没有内存表）。
6. 底座的 TEB 照旧比 Windows 的多一页，放底座自己的 `Thread` 的地址（ADR 0128），也在内存表里，算在 TEB 那一块。

## 测试（`base/crates/host/tests/blocks.rs`，arm64 上就能跑）
- 直接读 `tools/nt-answers/windows/` 里存着的真 Windows 答案来比：先确认 2022、2025 两个版本一样，再把底座查到的写成和题目一样的样子比。
- 查 PEB、主线程的 TEB、启动参数、第二条线程的 TEB；PEB 里的映像基址、启动参数地址；启动参数的内容就是摆好的那一份；线程结束、进程没了以后都是空的。
- 故意改错 13 处（主线程的 TEB 另要一块、隔一页放、只读、只预留不提交、线程结束不还、进程没了不还、能备两次、不抄启动参数、PEB 里不填、
  主线程的位置再给别人、启动参数和 PEB 放一块……），测试全部抓住。
- arm64 上整个底座 57 个测试连跑 3 遍都过，两边的代码检查没有警告，x86_64 的 19 个测试程序都能链接。

## 还没做
- **主线程的栈**：现在 Windows 代码用的还是 Mac 线程自己的栈，内存表里没有。照答案要：预留 SizeOfStackReserve，最上面提交，下面一页保护页，
  栈往下长碰到保护页时再提交下一页。底座还不会处理保护页（PAGE_GUARD），所以先做保护页，再给 Windows 代码换上自己的栈。
- 别的线程的 TEB 在真 Windows 上是不是也在 PEB 那一块里：还没问，现在各要一块。
- 32 位程序的 PEB、TEB（中间隔着 64 位的那一份）：做 32 位时再定。
- x86_64 上跑：`tests/low.rs`、`tests/threads.rs`、`tests/wine_ntdll.rs`（用 `Process::new`，不变），再跑第 ① 关的 `tests/run_exe.rs`（走新路）。

## 什么数据出现就改主意
- x86_64 上第 ① 关因为这个改动不过了：先看是不是内存表给的内存在 Rosetta 里不能直接写；不行就让 `run.rs` 暂时回到 `Process::new`，把差别记进困难地图。
- 发现有程序依赖启动参数在块里的偏移：再照真 Windows 摆。
