# 0194：底座能开第二条线程：`NtCreateThreadEx`、`NtResumeThread`、`NtTerminateThread`，等待也真的会等

- 状态：已采用
- 日期：2026-12-13
- 关联：ADR 0150（线程对象、查线程）、ADR 0152（主线程登记）、ADR 0143、0144（线程的栈）、ADR 0162（进 ntdll.dll 自己的启动流程）、
  ADR 0179（等一个东西触发）、ADR 0193

## 背景
整卷里有 22 道题要先开一条线程才问得了：
- 查线程那组 21 道。探针的 `start_thread` 开不了线程，整组没有回答；
- `exception/stack_guarantee_after_set`：在新线程里设保底再问，底座这边答 0。

借来的 Wine dll（LGPL，只看内部怎么走、用哪些编号）开线程、结束线程分这几步：
- kernelbase 的 `CreateThread` 一律叫 `NtCreateThreadEx`，带 CREATE_SUSPENDED，再带一张属性表要线程号和 TEB 地址，然后 `NtResumeThread`；
- `RtlExitUserThread` 先查第 12 类「是不是最后一条线程」（是就结束整个进程），再 `LdrShutdownThread`，最后 `NtTerminateThread(当前线程)`；
- `GetExitCodeThread` 查第 0 类 `THREAD_BASIC_INFORMATION`，读里面的退出码；
- `SetThreadStackGuarantee` 只改 TEB，不进系统调用。

## 决定
1. **线程对象**（`base_nt::thread`，规则，和处理器无关）：
   - 记线程号、挂起几次、退出码、TEB 在哪；
   - 线程号从 0x104 起，每条加 4：真 Windows 的线程号都是 4 的倍数、不是 0；Wine 的临界区拿线程号认主人，0 是「没人拿着」；
   - 查第 0 类：布局照 Wine 的 `include/winternl.h`，还在跑的退出码是 STILL_ACTIVE（0x103，文档「GetExitCodeThread」）；
     有限地查也行（同一篇文档）。处理器掩码给全部处理器，两个优先级给 0，进程号还是 0；
   - 查第 12 类：开始跑了、还没结束的线程只剩一条时答 1；
   - 线程结束了，等它就算等到了（文档「WaitForSingleObject」）。
2. **等待真的会等**：整个进程有一个「变了几次」的计数。事件触发、线程结束时加一，叫醒所有在等的。
   - `NtWaitForSingleObject` 先记下计数，再查等的东西，没触发就睡到计数变了或者到时间，醒了再查；
   - 只剩这一条线程在跑时，一直等就没人来触发（底座还没有定时器、APC），照旧答 NOT_IMPLEMENTED，不让进程卡死。
3. **`NtCreateThreadEx`**（11 个参数，名字和顺序照 Wine 的 `include/winternl.h`，文档没写）：
   - 只能在这个进程里开；
   - 开一条 Mac 线程，从内存表要 TEB 和栈。栈的预留、提交照参数，给 0 的照 exe 文件头（文档「Thread Stack Size」）；
   - 进程号、线程号写进 TEB 的 0x40。SKIP_THREAD_ATTACH、SKIP_LOADER_INIT 两个标志设进 TEB 的 SameTebFlags（照 Wine 的 unix 侧）；
   - 属性表里要线程号的写 CLIENT_ID，要 TEB 地址的写地址，都照给的大小截断，照 Wine 的 `update_attr_list`；
   - 新线程先等到恢复，再照主线程的路子从 `LdrInitializeThunk` 进 Windows，CONTEXT 从 `RtlUserThreadStart` 开始；
   - 进程那份数据（`Process`）原来是主线程栈上的，现在放到堆上一直留着，别的线程也能用：Windows 进程结束时整个 Mac 进程就退出了。
4. **`NtResumeThread`**：要 THREAD_SUSPEND_RESUME，返回原来挂起了几次（没挂起的答 0，文档「ResumeThread」），减到 0 就让它跑。
5. **`NtTerminateThread` 结束自己**（要 THREAD_TERMINATE）：
   - 系统调用只记下退出码，回到 Mac 这一侧以后收尾；
   - 新线程开始时用一小段汇编（`keainie_base_run_thread`）记下这条 Mac 线程最外层的位置。收尾时跳回那里，中间进 Windows、
     系统调用进来的几层都丢掉，Windows 那边的栈帧 Rust 退不出去。Mac 线程照常结束，TEB 和栈还回内存表；
   - 是最后一条线程就结束整个进程；
   - 主线程没有最外层可回，就在 Mac 这一侧一直睡，别的线程接着跑。

## 结果
- `tests/run_exe.rs` 新加一道：开线程、等它、拿退出码 42 和线程号；挂起着开的 50 毫秒后还没跑（退出码 103），恢复后跑完；
  新线程里设保底 0x2345，查到 0x3000。10 道全过。故意改坏 3 处都抓住了：挂起着开的不挂起、线程号写错位置、退出码一直答 103。
- 整卷（探针不变，1328 道）：
  - 只换底座：对上 1208 → **1230**；
  - 再加改答案的 Wine 补丁：1214 → **1236**；
  - 按调用算 27 → **28 / 41**：查线程 21 道全对。
- 线程跑起来以后，整卷新碰到一个没做的 `NtSetEvent`。

## 还没做
- 结束别的线程：`NtTerminateThread` 给别的线程的句柄还答 NOT_IMPLEMENTED。`NtTerminateProcess(NULL)` 也还不结束别的线程，
  它们一直跑到进程退出。卸 dll 时别的线程要是拿着装载器的锁，会卡住，到时候再做；
- `NtSuspendThread`、`NtWaitForMultipleObjects`、`NtGetNextThread`、`NtSetEvent`；
- 线程的优先级、处理器掩码还没有题，进程号还是 0（手册「进程号 2 道」）；
- 32 位程序的线程：底座的 32 位还没开始。
