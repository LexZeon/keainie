# 0167：底座做 NtContinue：在 Mac 那一侧查好，回到 Windows 那一侧再换寄存器、跳过去

- 状态：已采用（x86_64 上验证，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0128（进出 Windows 代码时的切换）、ADR 0144（两边各用各的栈）、ADR 0162（第 ② 关走 ntdll.dll 自己的启动流程）、ADR 0166

## 背景
ADR 0166 以后，用带两处改动的 ntdll.dll 跑 hello.exe，会停在「底座还没做这个系统调用：NtContinue（0x43）」，然后因为 SIGTRAP 退出。

Wine 的 `LdrInitializeThunk` 做完准备，会用 `NtContinue(CONTEXT, TRUE)` 照底座摆的那一份 CONTEXT 接着执行：从 `RtlUserThreadStart` 开始，
交给它 exe 的入口和 PEB（ADR 0162 第 1 条）。以后处理完异常，回到出错的地方也要用它。

这个调用没有公开文档，是 Wine 的 ntdll.dll 和 unix 侧之间的接口，和 ADR 0162 里 unix 侧要做的事一类。
它做的事有公开文档：
- 文档「RtlRestoreContext function (winnt.h)」：把调用者的寄存器换成一份 CONTEXT 里的；
- 文档「CONTEXT structure (winnt.h)」：各寄存器的位置，`ContextFlags` 里分控制（Rip、Rsp、标志）、整数、浮点、段、调试几组。

## 决定
1. **处理时只查、只记，不跳。** 系统调用由 Rust 在 Mac 那一侧处理。那时 Mac 的栈、线程上的格子、可能拿着的锁都还在，跳走以后就没人收拾了。
   所以 `NtContinue` 的处理只做三件事：
   - 把 CONTEXT 整个读进底座自己的内存，读不了答 C0000005；
   - 检查、修正这一份；
   - 记在这条线程上。

   回到 Windows 那一侧以后，线程看到有这一份，就照它换掉所有寄存器，从 Rip 接着执行（`thread.rs` 里的 `keainie_base_resume`）。
   这时 Mac 那一侧的几层都已经结束，什么也没拿着。
2. **查什么、改什么**（`base_nt::context::prepare_to_continue`）：
   - 控制和整数两组都要有。只给了一部分的，没给的寄存器该是什么还没弄清，先答 C0000002（还没做），不猜。
   - MXCSR 的高 16 位是保留的，带着它装进去处理器会出错（Intel 手册卷 1、卷 2 的 MXCSR 和 FXRSTOR）。所以只留低 16 位。
     给了浮点那组时，`FltSave` 里的 MXCSR 也换成这一份：真正装进去的是 `FltSave` 里的那一份。
3. **怎么换**：
   - 给了浮点那组的，先用 `fxrstor` 从 `FltSave` 换 x87、MXCSR 和 xmm0～15。
   - 栈指针换成 CONTEXT 里的，把 Rip 和标志压在新栈指针下面。
   - 整数寄存器都换好，最后换装着 CONTEXT 地址的那一个，再 `popfq`、`ret`。
   - CONTEXT 抄在底座自己的线程结构里（16 字节对齐），不放在要跳去的栈上，不会被压栈盖掉。
   - 压的这两格在新栈指针以下，Windows 的 x64 约定里那里本来就随时会被覆盖（没有红区）；碰到保护页时照常往下长（ADR 0143）。
4. **不管的**：
   - 段寄存器：macOS 上程序改不了，Wine 的 unix 侧也照这台机器在用的值。
   - 调试寄存器那组：还没做。
   - AVX 的高半（XSTATE）：还没做。
   - 第二个参数（要不要先处理 APC）：底座还没有 APC。

## 依据
- 寄存器的位置和分组：文档「CONTEXT structure」。
- 行为：文档「RtlRestoreContext」。
- 谁调、什么时候调：Wine 的 `dlls/ntdll/signal_x86_64.c`、`dlls/ntdll/unix/signal_x86_64.c`（CrossOver 26.3.0 的源码，LGPL，只为接口）。
- 标志寄存器的第 1 位是保留的，读出来总是 1：Intel 手册卷 1 的 EFLAGS 一节。

还没有真 Windows 的标准答案：答案机里没有 `NtContinue` 的题。坏地址答 C0000005，和别的调用读不到参数时一样。以后加题核实。

## 测试
- `tests/resume.rs`（arm64、x86_64 都跑）：
  - 完整的一份原样记下，只接着执行一次；
  - 地址 0、8、接近顶的读不了，答 C0000005，什么都不记；
  - 少了控制或整数那组，答 C0000002；有控制、整数两组、没有浮点那组也行；
  - MXCSR 的保留位去掉了，两处一致。
- `tests/resume_run.rs`（x86_64）：Windows 代码填一份 CONTEXT，经和 ntdll.dll 一样的入口调过去。落地以后检查：
  - 15 个整数寄存器、rsp、标志（进位位）、xmm6、xmm15、MXCSR 都是 CONTEXT 里的；
  - 再调一次入口，底座照常答 C0000005 回来。

  故意去掉恢复 r12 的那条指令，或者去掉 `fxrstor`，这个测试都失败。
- `tests/run_exe.rs` 新加一个（要 `KEAINIE_BASE_PATCHED_NTDLL` 指着带两处改动的 ntdll.dll，没给就跳过）：
  hello.exe 经 ntdll.dll 自己的启动流程打印一行、退出码 0。
- `scripts/check-base.sh`：216 通过、0 失败、26 忽略（以前 207 通过）。

## 结果
- 用带两处改动的 ntdll.dll 跑 hello.exe：ntdll.dll 自己的启动流程走完，用 `NtContinue` 进了 `RtlUserThreadStart`。
  exe 打印一行，退出码 0。钉死的 k6 ntdll.dll 照旧停在 c0000022（ADR 0164），要等 `base/wine-patches` 里的改动进运行时。
- 整卷探针也走完了启动流程，进了自己的 `main`。探针自己说「建不了临时文件夹」，退出码 2：底座还没做 `NtCreateFile`。
  这是下一步，有题、能算分。
- 记分牌没动：单题 21 / 28，整卷 0 / 29。
- 一路上还没做、但没挡住的调用：
  - `NtOpenKey`、`NtCreateKey`
  - `NtFsControlFile`
  - `NtSetDefaultLocale`、`NtQueryDefaultLocale`
  - `NtGetNextThread`
