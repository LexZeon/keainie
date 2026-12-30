# B133⑥　只筛计时器时取走哪条消息

微软 [PeekMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-peekmessagew) 的 PM_REMOVE 要从队列中取走读到的消息。
[KillTimer](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-killtimer) 不撤回已经投递的 WM_TIMER。
[Windows 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)的 timer_noremove_kill、timer_noremove_order
分别验证了只看后撤销还能取到、后来投的消息排在它后面。timer_proc 还验证了 DispatchMessageW 会调回调。
这次复查[按父窗取消息](child-filter.md)时，发现同一轮可能派发同一回调两次，漏掉另一个。直接按子窗取也能复现。

## 两次筛选之间变了什么

[宿主](../../base/crates/host/src/calls.rs)先看一条，写进程序给的 MSG，写成了才取走。两步都在同一次队列锁里。
按 [ADR 0273](../adr/0273-foreground-focus-timers.md)，只看时才生成的 WM_TIMER 已经放进投递队尾，计时器已重新计时。
普通筛选和 PM_QS_POSTMESSAGE 都包含投递，第二次能找到它。但如果只要 QS_TIMER，第二次就会跳过它再找下一个到点的计时器。
于是程序收到 1 号，底座把 2 号的到期时间推到下一轮。程序放宽筛选后又收到留在投递队列里的 1 号。

现在[队列](../../base/crates/nt/src/queue.rs)在写完 MSG 后统一走 remove_seen。
排除投递仍看到 WM_TIMER 时，只核对并取走刚追加的队尾。不能放宽筛选从头找，程序可能事先投过内容完全相同的消息。
其余情况沿用原来的第二遍，仍按刚看到的子窗取。回调仍在放锁后派发。
宿主单测固定时间，核对 MSG 中的窗口、编号、回调和取尽。队列单测在相同的两条中间再放一条，核对剩下的次序。
[原有父子窗、输入和内部重画测试](../../base/crates/nt/src/window/paint_order.rs)都改用宿主的取法。

## 同进程复测

旧版 e86822a74 和改后版本用同一份 rt，无头单屏。[题](../../tools/nt-answers/timerpick.c)给隐藏子窗口设 120 毫秒的计时器，
等 180 毫秒。第一次按指定条件取，第二次放开窗口和种类，均限 WM_TIMER。随后撤掉计时器，再取两次看有无残留。
只对题里自己的回调调用 DispatchMessageW。两种位数各跑一次，七行输出相同，均为 bad=0、quick=1。下表 0 表示没取到。
最后一次均为 0，次数按 1 号、2 号列出。

| 首次筛选 | 旧版前三次 | 改后前三次 | 回调次数旧 → 新 |
| --- | --- | --- | --- |
| 默认 | 1 2 0 | 1 2 0 | 1,1 → 1,1 |
| PM_QS_POSTMESSAGE | 1 2 0 | 1 2 0 | 1,1 → 1,1 |
| 只筛计时器，仅设一个 | 1 1 0 | 1 0 0 | 2,0 → 1,0 |
| 只筛计时器，设两个 | 1 1 0 | 1 2 0 | 2,0 → 1,1 |
| 同上，指定父窗 | 1 1 0 | 1 2 0 | 2,0 → 1,1 |
| 指定父窗，仅设一个，另投 9 号 | 1 9 1 | 1 9 0 | 2,0 → 1,0 |
| 仅设一个，首次只看 | 1 1 0 | 1 1 0 | 1,0 → 1,0 |

两种位数改前后 [probe_queue](../../tools/nt-answers/w_queue.h) 各 9/9、[probe_focus](../../tools/nt-answers/w_focus.h) 各 29/29，
均逐行对上 Windows 2025。[childfilter.c](../../tools/nt-answers/childfilter.c) 四行也逐字不变，仍待真机。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未测跨进程和实屏。

单独把 QS_TIMER 放在高字的效果、同时到点时谁先来见[补问](questions-for-windows.md#self-a-013b133)。
这里不改变哪些筛选能取到消息，也不规定真机计时器顺序。未复现程序崩溃或文件丢失。
