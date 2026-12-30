# 线程创建参数错误的编号

依据为[threads](../../../tools/nt-answers/threads/windows-2025.tsv)、[threads32](../../../tools/nt-answers/threads32/windows-2025.tsv)。

## 程序怎样问，应该看到什么

Threads/quiet_0_0 创建后等待成功、退出 1，进入及退出通知各 1。quiet_1_2 退出 2、两种通知均 0。

标志 0x20 在 64 位为进入 0、退出 1。32 位两者 0，题面主动抹去退出码。旧题地址约束为 0，无法证明非零时哪种状态算错。

## 验收

现有测试包括 [threads.c](../../../tools/nt-answers/threads.c) 的 quietly，不能把内存分配题 [zerobits.c](../../../tools/nt-answers/zerobits.c) 的状态当线程答案。

新增的 [zero.c](../../../tools/nt-answers/clean/zero.c) 逐次只变 ZeroBits，核状态、句柄是否被改、等待和退出码。收卷前不指定某一档必须报错。
