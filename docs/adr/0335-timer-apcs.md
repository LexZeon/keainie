# 0335 可等待计时器的完成例程由设它的线程等

- 状态：试做
- 日期：2026-12-27
- 相关：[0292](0292-waitable-timers.md)、[0333](0333-wake-one.md)

## 依据

微软公开文档 [SetWaitableTimer](https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-setwaitabletimer)、
[TimerAPCProc](https://learn.microsoft.com/windows/win32/api/synchapi/nc-synchapi-ptimerapcroutine)、
[CancelWaitableTimer](https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-cancelwaitabletimer)
说明，设计时器的线程在可以被叫醒地等着时执行完成例程。上一次还排着的，周期到了也不再排一份。
重设和取消都撤回没跑的，取消不清除已经触发的信号。带完成例程的计时器在线程退出时取消。

## 决定

1. 沿用 0292 等的人自己看钟的办法。设了完成例程的才在这条线程的 APC 队列里另外记下一份到期时间和周期。
   这样另一条线程拿走自动重置计时器的信号，不会把完成例程也拿走。不加线程。
2. 看队列和排普通调用前，先把已到期的按时间放进去。用计时器对象的地址标记，哪怕函数和参数都一样，也不会撤掉普通调用或别的计时器。
   能被叫醒的等待同时拿到下一次到期时间，和原来该醒的时刻取早的。没有这种计时器时，空队列照旧只读计数。
3. 计时器弱引用线程，队列持有计时器。重设、取消先锁计时器，再从队列撤。退出时先拿出登记、放开队列锁，
   再按设定的轮次取消，避免取消别的线程刚设的那一次。用户函数仍由原来的 APC 分派器在系统调用返回时执行。

## 待核对

[真机题](../../tools/nt-answers/timerapc.c) 问取过信号、取消、重设、错过周期、只等 SleepEx 和传入过去的绝对时刻六种情况。
错过周期时取哪一拍的时间、绝对时刻已过时给的时间还要看真机答案。

## 实测

在这台 Mac 上交替跑改动前和改动后的 x86_64 release，各 5 轮，每轮对同一个对象做 500 万次，
用 `black_box` 保留输入和结果。每次耗时的中位数，空 APC 队列的 `is_empty` 从 1.410 到 0.605 纳秒，
已触发、手动重置事件的 `take` 从 1.819 到 1.833 纳秒。这里只量了两处，没量完整的系统调用。
