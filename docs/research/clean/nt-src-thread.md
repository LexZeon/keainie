# 线程号和临界区所有者

依据为[threadid](../../../tools/nt-answers/threadid/windows-2025.txt)、[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[TryEnterCriticalSection](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-tryentercriticalsection)。

## 程序怎样问，应该看到什么

threadid 的 eight_threads 为 8 且 distinct=1，CreateProcess/ids 五项均 1。初始化的临界区空闲或仍由自己持有时 TryEnterCriticalSection 非零，每次成功需对应一次离开。

其他线程占用时立即返回 0，不用最后错误判定。样本中的编号对齐不能推出全系统的分配顺序、步长或永久不复用。

## 验收

现有测试包括 [threadid.c](../../../tools/nt-answers/threadid.c)、[q_spawn.h](../../../tools/nt-answers/q_spawn.h)、文件内 ids_are_different_nonzero_multiples_of_four。

新增的 [core.c](../../../tools/nt-answers/clean/core.c) 同线程重入后只退一次，子线程再试，父线程最后退出。
