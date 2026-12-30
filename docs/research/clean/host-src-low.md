# 共享页和相邻页

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[VirtualAlloc](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualalloc)。

## 程序怎样问，应该看到什么

[q_memory.h](../../../tools/nt-answers/q_memory.h) 的 shared_page 给当前进程地址 0x7ffe0000。查询成功，基址和分配基址都等于所问地址，长度 0x1000，已提交、私有，初始和当前保护均为只读。

改成读写或仍设只读都答 C0000045。试提交、撤提交、释放也答 C0000045，重复保留答 C0000018。shared_page_afterwards 全部字段不变。相邻页用途无据，不要求能调用或可读。

[64 位](../../../tools/nt-answers/windows/windows-2025.tsv#L157-L164)和[32 位](../../../tools/nt-answers/windows32/windows-2025.tsv#L157-L164)的共享页结果相同。[原题](../../../tools/nt-answers/q_memory.h#L265-L280)中基址均按相对共享页的偏移记，0 不表示地址零。

处理器特性另看 [Processor](../../../tools/nt-answers/windows/windows-2025.tsv#L1494-L1529) 和 [q_processor.h](../../../tools/nt-answers/q_processor.h)。逐号比较，其中 60、61 只检查没有超报，11 的 matches_cpuid 实测为 0，不能把所有项都断言为相等。该卷 64～127 均未声明支持。core 单问 64，不能以此覆盖整表。

## 验收

H/low.rs、H/shared_time.rs 看重复准备、保护、特性与时钟。[q_memory.h](../../../tools/nt-answers/q_memory.h) 另验失败后仍只读。

新增的 [core.c](../../../tools/nt-answers/clean/core.c) 的第 1～3 项用 VirtualQuery 问前、中、后三页，另在自有区域跨页提交、丢第二页再提交，第一页仍为 42、第二页归零。不得用中页答案推断相邻页。
