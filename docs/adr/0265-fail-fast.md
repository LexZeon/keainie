# 0265 fail-fast：`int 0x29` 和第二次机会的异常照真 Windows 马上结束进程

- 状态：已采纳
- 日期：2026-12-14
- 相关：[0264](0264-processor-features.md)（共享数据页里的处理器特性，第 23 格以前先答 0）、[0191](0191-traps-to-the-program.md)（坏指令、特权指令怎么交给程序）、
  [0187](0187-answers-on-amx-machines.md)（这台机器答不了的题）

## 背景

程序发现自己坏了（栈上的保护值被改、堆坏了、C 运行库的参数检查不过），要立刻结束、不让任何处理再碰它，就用 fail-fast：
文档「__fastfail」说 x86、x64 上它是 `int 0x29`、代码放在 ecx；另有一个公开函数「RaiseFailFastException」。
共享数据页第 23 格（PF_FASTFAIL_AVAILABLE）告诉运行库能不能用它。ADR 0264 填处理器特性时，底座还不认 `int 0x29`，
这一格先答 0，整卷 Processor 那一类 36 道错这一道。

在底座上量了一下现在的样子（出题程序的子进程，见下）：

- `int 0x29`：Rosetta 给一般保护错（SIGSEGV、陷阱号 13），错误码 0x14a，指令指针停在 `int` 上，`rcx` 里的代码还在
  （Mac 上的 x86_64 小程序实测 30 次都一样，和 Intel 手册卷 3「Error Code」说的一样：第 1 位是 1 指着中断表，第 3 位往上是第几项）。
  底座把它当成写 0x0 的访问违规交给程序，程序的向量化异常处理、顶层过滤函数都被叫到，退出码 C0000005。
- `RaiseFailFastException`：借来的 kernelbase 一直循环调 `NtRaiseException(记录, 上下文, FALSE)`（第二次机会），底座没做它，进程卡住。

## 先出题

`tools/nt-answers/q_fastfail.h`，7 道，接在整卷 q_hardlink2 后面。都在子进程 `probe.exe fastfail <方式>` 里做：子进程先装好向量化异常处理、
顶层过滤函数、atexit，被叫到就往标准输出打一个记号；用 `WerSetFlags` 关掉错误报告的界面，免得 CI 上卡住。父进程读回记号和退出码。

真 Windows 2022、2025，64 位、32 位四份一模一样（运行 49443173524）：

| 题 | 退出码 | 被叫到的 |
|---|---|---|
| `int 0x29`，代码 0、2、7、0x12345678 | C0000409（STATUS_STACK_BUFFER_OVERRUN），代码是几都一样 | 一个也没有，atexit 也没有 |
| `RaiseFailFastException(NULL, NULL, 0)` | C0000602（STATUS_FAIL_FAST_EXCEPTION） | 一个也没有 |
| 带记录（代码 E0000042），带不带 FAIL_FAST_GENERATE_EXCEPTION_ADDRESS | E0000042，就是记录里的代码 | 一个也没有 |

同一次运行顺带修了 ADR 0264 的两道题：BMI2（60）、MOVDIR64B（61）Windows 2022 不认识、CPU 有也不报，那次 2022 换了台有 MOVDIR64B 的机器，
「和 cpuid 一样不一样」就从 1 变成 0。这两道改成只问「没报 CPU 没有的」（`pf_60_not_beyond_cpuid`、`pf_61_not_beyond_cpuid`）。
另外整卷里第一次有了 `info_` 开头的说明行（处理器那几行），它们跟着机器变，`answers.yml` 比答案时跳过（和小游戏题一样）。

## 决定

1. 信号处理（`memory.rs` 的 `trap`）认出一般保护错、错误码指着中断表第 0x29 项（`base_nt::exception::interrupt_vector`），
   不交给程序，整个进程马上以 STATUS_STACK_BUFFER_OVERRUN 结束；详细模式里说一句在哪、代码是几。只认错误码不看指令字节：
   别的 `int n` 错误码指着别的项，特权指令的错误码是 0。
2. `NtRaiseException` 的第二次机会：读记录里的代码，整个进程以它结束。记录读不了答 STATUS_ACCESS_VIOLATION（没量过，照底座读不了参数时的一贯答法）。
   第一次机会（照给的上下文把异常交给程序）还没做，照旧答 STATUS_NOT_IMPLEMENTED；借来的 ntdll 自己分发异常，现在没走到它。
3. 共享数据页第 23 格改成 1。
4. 是别的底座开的子进程时，结束前要把完整的退出码交回去（[ADR 0211](0211-base-starts-child-processes.md)）。fail-fast 在信号处理里走到这里，交回的那条消息改在栈上拼，不申请内存。

## 结果

- 先写测试：`int 0x29` 的错误码（0x14a 是 0x29、0x162 是 0x2c、0 和不指着中断表的不算）；只链 ntdll 的小 exe 执行 `int 0x29`，
  代码 0、7、0x12345678 退出码都是 9（C0000409 的低 8 位）、什么都不打；`NtRaiseException` 第二次机会退出码 0x42、记录读不了答 C0000005；
  栈上拼的退出消息和 `send` 拼的一字不差；处理器特性的几道测试第 23 格改成 1。没改以前那道小 exe 的测试失败（底座说「写 0x0 时出错，底座处理不了」）。
- 在底座上跑子进程：`int 0x29` 退出码 9、什么都没被叫到；`RaiseFailFastException` 不给记录退出码 2（C0000602）、给记录 66（0x42）。
- 量的时候踩了个坑：zsh 里 `fastfail $how` 不按空格拆开，子进程收到一整个「int 7」，不认得、就没执行 `int 0x29`，看着像 Rosetta 跳过了它。
  子进程现在碰到不认得的方式打 `unknown`。

## 还没做

- `NtRaiseException` 的第一次机会。
- 32 位程序（WoW64）的 `int 0x29`：底座还不跑 32 位程序。
- 别的软件中断：`int 0x2c`（断言失败）、`int 0x2d`（调试服务）现在照旧当访问违规交给程序，真 Windows 各有各的状态码，碰到再出题。
