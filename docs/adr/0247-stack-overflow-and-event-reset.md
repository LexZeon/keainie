# ADR 0247：栈用完时交给程序，事件能复位

- 状态：已采用（底座轮，新一组的第三轮，接 ADR 0146、0246）
- 日期：2026-12-14
- 依据：
  - 文档「SetThreadStackGuarantee」「Thread Stack Size」「EXCEPTION_RECORD」，「ZwSetEvent」「ZwClearEvent」「SetEvent」「ResetEvent」「Synchronization Object Security and Access Rights」；
  - 真 Windows 的答案：整卷 `exception/stack_overflow*` 9 道（ADR 0146 问的）；这一轮新问的第五十批 28 道（`q_sync.h` 的 `q_event_state`，GitHub 的 Server 2022、2025，64 位、32 位四份一字不差）；
  - 只当线索：`NtResetEvent` 第二个参数的意思、TEB 里放程序设的保底的位置，照 Wine 的 include/winternl.h（位置是在底座上量出来的，见下面）。

## 背景

整卷里栈用完那组（`exception/stack_overflow*`）以前一道都答不出来：

- 线程把栈用到底，底座在信号里认出这是这条线程自己的栈、长不了了，但「把 STATUS_STACK_OVERFLOW 交给程序」那一步一直没写（ADR 0146 写了位置，没写交），只能当作底座处理不了，整个进程崩掉。
- `probe.exe overflow` 子进程退出码是 138（被信号结束），整卷 `stack_overflow_process` 答 `exit=ffffffff`。

## 先写测试

- `tests/blocks.rs`：一直往下长到用完时，`StackBlock::grow` 要答 `Growth::Overflow(离底 1 页)`，不是「长不了」；程序设了保底 0x2345（取整 3 页）时在离底 4 页用完。
- `tests/run_exe.rs` 新加 `through_a_patched_ntdll_a_thread_that_uses_up_its_stack_gets_stack_overflow`：线程递归把 256 KB 的栈用完，处理函数记下异常、换到另一块栈上结束线程；连着来两次，第二次先设保底 0x5000。改之前这道测试进程被信号结束。

## 做法

1. **栈用完了交给程序**：`Space::grow_stack` 本来就会答 `Growth::Overflow`（保底那几页提交、StackLimit 离底 1 页）。这一轮把它一路带上来：`Blocks::grow_stack`、`StackBlock::grow`、`Thread::grow_stack` 都返回 `Growth`，`Thread` 照旧把新的 StackLimit 写进 TEB。信号处理里多一种结论 `Help::Overflow`：
   - 程序的代码碰的：交 `STATUS_STACK_OVERFLOW`，两个参数和访问违例一样（写 1、碰的地址；答案 `params=2 info0=1`）。保底那几页已经提交了，异常记录就摆在那里。
   - 底座自己碰的（比如把结果写进程序栈上的缓冲区）：保底已经提交，再碰一次就行，程序收不到异常。真 Windows 这时怎么报还没问。
2. **程序设的保底**：Wine 的 kernelbase 把 `SetThreadStackGuarantee` 设的值写在 TEB+0x1748。量法：在底座上跑一个程序，设 0x5000 前后比整个 TEB，只有这 4 个字节变了（和 winternl.h 的 GuaranteedStackBytes 位置一样）。长栈时读它，照 `stack_guarantee`（ADR 0146）取大的那个。
3. **事件能复位**：查第二次栈用完为什么读到的全是 0，原来是底座没做 `NtResetEvent`（`ResetEvent` 用它），两次之间事件复位不了，第二次一开始就当作「做完了」。先问真 Windows 28 道：
   - `NtSetEvent`、`NtResetEvent`、`NtClearEvent` 各问：手动的触发了、没触发、自动的；不要原来的、放原来的地方不能写；只有 EVENT_MODIFY_STATE、只有查询权限；信号量、这个进程（-1）、不存在的句柄。
   - 规矩三个一样：要 EVENT_MODIFY_STATE（C0000022）；不是事件的 C0000024，这个进程也是；不存在的 C0000008；放原来的地方不能写时答 C0000005、事件不动；原来触发了没有照实写。`NtClearEvent` 没有第二个参数。
   - 底座：`Event::reset`（自动重置的在锁里改，和 `set` 一样），`base_nt::wait::reset_event`，和 `set_event` 共用一段查句柄和权限；`NtClearEvent` 就是不要原来的复位。
   - `tests/events.rs` 照题目的样子问一遍、写成答案的样子，逐道和 2022、2025 的 64 位答案比；故意把复位接成触发，测试抓住。

## 结果

- 栈用完那组 9 道全对（真 Windows 两版一样）：`stack_overflow`、`_pages`、`_64k`、`_1m`、四种保底、`_process`。`probe.exe overflow` 正常结束。
- 整卷 1779 / 1844 → 1788 / 1844（只换底座）；带上第五十批 28 道 1816 / 1872，按调用 57 / 66 → 60 / 69（新的三种全对）。棘轮过，别的题一行没变。
- 真程序 46 / 47、窗口题 208 / 241、三角形 12 / 12、管道 50 / 50 不变。
- 交替量两次（上一轮对这一轮，各 10 轮）：空程序启动 36.0、36.3 → 36.4、36.1 毫秒；触发事件 61.9、62.2 → 62.8、62.8 纳秒；编号不存在的调用 41.2、41.1 → 43.0、43.0 纳秒，这条路代码没动，同一版内部就在 41～45 之间跳，整个基准程序的总周期数两版差不到 0.3%，像是代码摆放，记进困难地图那一行；其余差在 2% 以内。

## 没做的

- 摆别的异常时把栈用完（`room_on_stack` 一路往下长、碰到用完）：保底已经提交，放得下就放；真 Windows 这时报什么还没问。
- 底座自己碰程序的栈把栈用完时程序收不到异常：同上，没问过。
- 32 位程序的保底默认 1 页：底座还只跑 64 位。
