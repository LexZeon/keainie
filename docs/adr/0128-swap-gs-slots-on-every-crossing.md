# 0128：每次进出 Windows 代码，都把 gs 里的三格换过去、换回来

- 状态：草稿（2026-12-12，自主决定；下面「还没跑」的测完才算采用）；改掉 [ADR 0119](0119-own-base.md) 补充里「底座要自己换算时间」那一条
- 起因：顾问提醒，`gs:0x60` 里留着 PEB 的线程退出时，系统可能去 `free` 它

## 依据的事实
- 苹果公开的源码（apple-oss-distributions）：Libc 的 `stdtime/FreeBSD/localtime.c` 第一次在线程里调用 `localtime` 时，给 12 号格（`gs:0x60`）登记析构函数 `free`，
  对整个进程有效；libpthread 的 `src/pthread_tsd.c` 在线程退出时清理这些格子，值不是空、又登记过析构函数的就调用它。
- 所以只要有一条线程调用过 `localtime`，任何线程带着 PEB 退出，整个进程就会被终止。
- 实测：故意不恢复的线程退出时进程被终止，崩溃报告里是 `pthread_exit → _pthread_tsd_cleanup → malloc_report → abort`；恢复过的 100 条线程都正常退出。
- 反过来，在写着 PEB 的线程上调用 `localtime`，它把 PEB 当成自己的内存来写（测试里有这个对照）。

## 决定
1. `Thread::windows` 进去时存下系统的三个原值、写上 Windows 的；返回或者 panic 时恢复。
2. Windows 代码调回 Mac 这边时用 `Thread::mac`：先换回系统的原值，做完再换成 Windows 的。这样 Mac 这边什么系统函数都能用，不必记住哪些会碰 `localtime`。
   Wine 的做法是进来时写一次、以后不换，再把 `localtime` 换成自己的；我们不照搬，因为苹果的框架内部也可能调用它。
3. 写进 gs 的值以线程数据块里记的为准，每次进去时重新读。
4. 以后 Windows 线程结束走的路（`NtTerminateThread` 这类）也必须先经过恢复，不能直接 `pthread_exit`。

## 还没跑
- 每次换进换出多花多少时间；真的 ntdll.dll 里读写 LastError 的测试；「不恢复、但没人调用过 localtime 就没事」的对照。

## 什么数据出现就改主意
- 换进换出的时间在系统调用多的程序里占到 1% 以上：只换 `0x60` 这一格（另外两格系统不用）。
