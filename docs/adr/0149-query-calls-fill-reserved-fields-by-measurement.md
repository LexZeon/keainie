# 0149：查进程、查系统、查时间：文档写着「保留」的格子，照真 Windows 上量出来的填

- 状态：已采用（题挪成了「单题」，补问了保留的格子；底座写好了，arm64 上这三种的题全对；真 ntdll.dll 的入口等 Rosetta 恢复）
- 日期：2026-12-12
- 关联：ADR 0120（先铺开启动要用的 34 种）、0130（单题和整卷）、0140（PEB、TEB）、0145（等 Rosetta 时只写 arm64 上能测的）

## 背景
启动要用的 34 种系统调用里，`NtQueryInformationProcess`（5 道题）、`NtQuerySystemInformation`（3 道）、`NtQuerySystemTime`（2 道）
底座还没写。它们是程序和系统库开头最常问的：kernelbase 的 `GetSystemInfo` 要页大小、分配粒度、地址范围，
`GetCurrentProcessId` 一类要 PEB 和进程号，几乎每个程序都要当前时间。

麻烦在结构：文档「NtQueryInformationProcess」的 `PROCESS_BASIC_INFORMATION` 只公开了 PEB 和进程号两格，另外三格写着 `Reserved`；
「NtQuerySystemInformation」的 `SYSTEM_BASIC_INFORMATION` 只公开了处理器个数，前面 24 字节和 4 个指针都是 `Reserved`。
不能看微软的头文件、phnt、ReactOS（docs/LEGAL.md），保留的格子填什么就没有依据；全填 0，`GetSystemInfo` 给出的页大小就是 0。

## 决定
1. **题挪成单题**：这三种的题挪进共用的 `tools/nt-answers/q_info.h`（`NtQueryInformationToken` 要先开令牌，留在整卷里）。
   `host.h` 加了四个「从旁边看一眼」的：`process_facts`（PEB、进程号、`GetProcessAffinityMask`、优先级类别对应的基本优先级）、
   `system_facts`（`GetSystemInfo` 的六样、`GlobalMemoryStatusEx` 的物理内存页数、`GetSystemTimeAdjustment` 的时钟中断间隔）、
   `file_time`（`GetSystemTimeAsFileTime`）、`wait_ms`。
2. **保留的格子靠量**：查之前把放结果的地方全填成 `A5`，查完以后拿公开函数给的值逐格（4 字节一格）去对，写出对得上的偏移，
   和系统一个字节都没写的格子（`untouched`）。答案里只写偏移、对没对上，不写这台机器的具体数（处理器几个、内存多大），
   所以别的机器、底座都能拿来比。第一次没先填，对齐空出来的 4 个字节里是栈上剩的东西，两台服务器答得不一样（运行 49069853523），所以改成先填。
3. **底座只写真 Windows 写的格子**：每种查询给出「多大、写哪几格」（`base/crates/nt/src/info.rs` 的 `Answer`），别的字节不动。
4. **底座给程序的数**：页 4 KB、分配粒度 64 KB、最低地址 64 KB、最高地址和内存表一样（`space::HIGHEST`），照文档「SYSTEM_INFO structure」；
   处理器个数、物理内存照这台 Mac（`available_parallelism`、`sysctl` 的 hw.memsize）；进程号就用 Mac 的，在活动监视器里找得到；
   基本优先级是普通类别的 8；时间从 1601 年起、100 纳秒一格（文档「FILETIME structure」）。

## 量出来的（64 位，Server 2022、2025 一样；运行 49070167075）
- `PROCESS_BASIC_INFORMATION`：第一格低 4 字节是 103（还在跑），第三格是处理器掩码，第四格低 4 字节是基本优先级；第 4、0x1C 字节起的 4 个字节系统不写。
- `SYSTEM_BASIC_INFORMATION`：4 时钟中断间隔、8 页大小、0xC 物理内存页数、0x18（4 字节）和 0x20 这两格是 0x10000（分配粒度和最低地址都是这个数，哪格是哪个从数值分不出；顾问在 Windows 11 桌面机上复查时指出）、0x28 最高地址、0x30 处理器掩码、
  0x38 处理器个数；0、0x10、0x14 写了但不知道是什么，0x1C、0x3C 不写。
- 进程的长度不对是 C0000004，不写实际要多大；系统的长度不对也是 C0000004，写实际要多大。只有 `PROCESS_QUERY_LIMITED_INFORMATION` 也查得了；
  只有结束权限 C0000022；句柄是事件 C0000024。

## 后果
- 32 位：`NtQueryVirtualMemory/start_peb_and_teb` 在 32 位下 TEB 和 PEB 隔多远两次运行不一样（同一台 Server 2022，一次 +3000，一次 -1FB000），
  32 位只问在不在同一块里。64 位没变。32 位（WOW64）的第四格系统根本不写（untouched=c），查系统的结构里没有不写的字节；底座还不做 32 位。
- 题从 862 道到 872 道（32 位 870 道），单题从 716 道到 736 道，和整卷一样。原来的答案除了上面那道 32 位的，一道没变。
- 没问过、先这么定的：`PROCESS_BASIC_INFORMATION` 最后一格（写 0）；`SYSTEM_BASIC_INFORMATION` 的 0、0x10、0x14（写 0）；
  时钟中断间隔的值（15.625 毫秒，文档「Timers, Timer Resolution, and Development of Efficient Code」说的默认值）；进程号是不是都是 4 的倍数。
- 真 kernelbase 的 `GetSystemInfo` 要等 Rosetta 恢复、跑真 ntdll.dll 时才看得到用不用这些格子；这里先保证位置和真 Windows 一样。

## 验证
- arm64 上底座的考题（`queries_answer_like_real_windows`）这三种 20 道全对；整个工作区 70 个测试通过，clippy 两种芯片都干净。
- 故意改坏 30 处（类别、句柄、权限、长度、要不要写实际多大、每一格的位置和宽度、时间写不了、1601 年的起点、处理器掩码），都抓住了。
  时间的起点和处理器掩码另有单元测试：考题里拿来比的 `GetSystemTimeAsFileTime` 在底座的测试里用的是同一个函数，考题抓不到。
