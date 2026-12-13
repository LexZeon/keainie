# 0175：程序自己碰保护页时，底座把异常交给程序：整卷越过保护页，对上 584 → 835 道

- 状态：已采用（x86_64 上经 ntdll.dll 自己的启动流程测过，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0141（保护页碰一次就去掉）、0146（异常照真 Windows 交给程序）、0167（NtContinue）、0173（整卷停在保护页）

## 背景
ADR 0173 以后，整卷停在 `NtProtectVirtualMemory/guard_touch_*`：程序自己的代码碰别处的保护页，真 Windows 交给程序一个
STATUS_GUARD_PAGE_VIOLATION（0x80000001），带两个参数（读 0、写 1，碰的地址），程序的处理函数说接着执行，那一次读写照样完成
（文档「Creating Guard Pages」，第十批答案，ADR 0141）。底座的内存表会去掉保护，但不会交异常，只说一句「处理不了」就交给先来的处理函数：
- 读那一次：先来的处理函数返回，指令重做时保护已经去掉，悄悄读过去了，答 hits=0；
- 写那一次：处理函数已经换成默认的，进程被信号结束（退出码 138）。

## 决定
1. **交异常照 Wine 的 unix 侧摆**：
   - 在出错线程自己的栈上、出错时的栈顶以下摆一块 0x5c0 字节，从低到高依次是：
     - 寄存器现场 CONTEXT，在 0；
     - CONTEXT_EX，在 0x4d0；
     - 异常记录，在 0x4f0；
     - machine_frame（rip、cs、eflags、rsp、ss），在 0x590。
   - 栈顶先往下对齐到 16，这一块再按 64 对齐。
   - 信号返回以后从 ntdll.dll 的 `KiUserExceptionDispatcher` 接着执行，rsp 指着这一块；标志寄存器清掉单步、方向、对齐检查三位。

   这是借来的 ntdll.dll 自己的内部接口，照 Wine 的源码（LGPL）：
   - `dlls/ntdll/unix/signal_x86_64.c` 的 `struct exc_stack_layout`、`setup_raise_exception`、`context_init_xstate`；
   - `dlls/ntdll/signal_x86_64.c` 的 `KiUserExceptionDispatcher`：rsp 当 CONTEXT、rsp + 0x4f0 当记录。

   处理函数说接着执行，Wine 的 `dispatch_exception` 用 `NtContinue` 照改过的现场回去，走 ADR 0167 那一条。
2. **寄存器现场**：
   - ContextFlags 是 `0x10001f`（控制、整数、段、浮点、调试），真 Windows 交给处理函数的就是这个（`exception/delivery` 的 flags=10001f）。
   - 浮点部分直接抄 Mac 信号现场里的 fxsave 格式那 512 字节（`__darwin_x86_float_state64` 从第 8 个字节起），`NtContinue` 用 `fxrstor` 换回去。
   - **MXCSR 在 Rosetta 里取信号处理里读到的值**：CrossOver 的 Wine 源码在 `save_context` 里注明，Rosetta 的信号现场里 MXCSR 不对。
     是不是在 Rosetta 里，照苹果文档「About the Rosetta translation environment」查 `sysctl.proc_translated`。
   - 不带扩展寄存器（没有 CONTEXT_XSTATE），CONTEXT_EX 照 Wine 不带时的样子填；ymm 的高半截不存，见「还没做」。
3. **记录**：
   - 状态码 0x80000001，标志 0，地址是出错的指令；
   - 两个参数：第一个是错误码的第 1 位（写）和第 4 位（取指令）拼成的 0、1、8（Intel 手册卷 3「Page-Fault Exception」，Wine 也这样算），
     第二个是碰的地址。
4. **栈够不够**：
   - 信号处理没有允许嵌套，摆的时候再碰到保护页，进程会直接被系统结束。所以先查：
     - 出错时的栈顶要在这条线程自己的栈里；
     - 这一块低于 TEB 的 StackLimit 时，照栈往下长的规矩（ADR 0141、0146）先一页一页长出来，再摆。
   - 栈不是自己的、长不出来，就不交，照旧当错误。
5. **只在这两种情况下交**：
   - 碰了别处的保护页；
   - 出错的指令是程序的代码（不是底座替程序读写的那几段，那几段照旧按 ADR 0141 记下「是保护页」，各个调用照真 Windows 回答）。

   读写坏地址、除以零、断点这些（第十一批的另外 24 道）下一步再接上：路子一样，只是状态码、参数和信号不同。
   `memory.rs` 里判断「补好了 / 别处的保护页 / 不行」改成一个三选一的答案，不再靠线程上那个可能残留的记号判断。

摆法放在 `base_nt::exception`、`base_nt::context::at_exception`（不碰 Mac，arm64 上能单元测试），取现场、查栈、改寄存器放在
`base_host` 的 `thread::deliver_exception`。

## 验证
- 先写的测试 `through_a_patched_ntdll_the_program_gets_its_guard_page_exceptions`（x86_64，经带底座补丁的 ntdll.dll 自己的启动流程）。
  它照真 Windows 的答案比，改之前程序一读保护页就崩。三种情况：
  - 读：hits=1、两个参数、读 0、地址对、保护去掉（4）、再读不报；
  - 写：参数是 1、那一次写照样写进去（7 + 8 = 15）；
  - **栈快用完时碰**：先用 `alloca` 把栈顶挪到离 StackLimit 只剩 0x100 字节，再写保护页。摆记录前要先把栈往下长，长了以后 StackLimit 往下移。
- base-nt 新加 4 个单元测试：
  - 寄存器现场每个都在文档写的位置，`NtContinue` 照它能接着执行；
  - Wine 要的那一块的每个字段在 Wine 写的位置；
  - 按 64 对齐、整块在栈顶以下；
  - 参数最多 15 个。
- 故意改坏 11 处都抓住：
  - 不交异常；
  - 读写的参数一律 0；
  - 两个参数颠倒；
  - 底座自己碰的不记保护页；
  - 摆记录前不长栈；
  - rcx、rdx 放反；
  - rsp 不指着那一块；
  - 记录放错地方；
  - 出错的地址不填；
  - ContextFlags 少了段和调试两组；
  - 只按 16 对齐。
- `scripts/check-base.sh`：232 通过、0 失败、28 忽略；x86_64 的 7 个 `run_exe` 测试（带两种 ntdll.dll）都过；
  单题照旧 26 / 32，18 种调用全对，没有退步。

## 后果
- **整卷越过了保护页**（用带底座补丁的 ntdll.dll）：答到的从第 591 道到第 902 道，**对上的从 584 道到 835 道**。
  第十批保护页那 7 道（`guard_touch_read`、`_write`、`_readonly`、`_neighbour`、`_by_write_file`、`_by_query`、`start_stack_grow`）全和真 Windows 一样。
- 对不上的 67 道，大多是没做的调用：
  - 读写文件 56 道：读写到哪了要用 `NtQueryInformationFile`，没做，位置都答 -1、0；控制台句柄答 C0000008；
    等事件要用 `NtWaitForSingleObject`，没做，「触发了事件」答 0；
  - 进程号是 0 的 2 道；
  - 保护句柄 2 道（`NtQueryObject` 没做）；
  - 以前就有的内存 4 道。
- **新停在除以零**（信号 8，退出码 136）：探针问系统信息以前，用 kernel32 的 `GetSystemInfo` 算物理页数。
  Wine 的 kernelbase 里 `GetSystemInfo` 要问两类：基本信息（0）和处理器信息（1，SystemCpuInformation）。
  底座只答 0，答 1 是 C0000003；`GetSystemInfo` 什么都不填，页大小是 0，探针接着除以零。
  真 Windows 上除以零也交给程序（C0000094，`exception/divide_by_zero`），底座还没接上 SIGFPE。

## 还没做
- 扩展寄存器（ymm 的高半截）：现在不存，处理函数要是用了 AVX，接着执行时高半截可能变了。
  要做的话照这台机器实际开着的扩展算大小（ADR 0146 里顾问的提醒），摆在这一块后面、64 对齐的地方。
- 别的异常：读写坏地址（C0000005）、除以零（C0000094）、断点、非法指令、特权指令，栈用完（C00000FD），没人接时怎么结束。
- 不是这条线程自己的栈（程序自己换了栈）上出的错：现在不交。
- 32 位程序。
