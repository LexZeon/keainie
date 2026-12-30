# 进程刚启动时的低地址

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[threads](../../../tools/nt-answers/threads/windows-2025.tsv)、[sizes](../../../tools/nt-answers/sizes/windows-2025.tsv)。

## 程序怎样问，应该看到什么

NtAllocateVirtualMemory/first_64k 在 0x1000 指定保留一页答 C0000018。NtQueryVirtualMemory/null_address 查询零地址却成功，空闲、保护 1。查询为空闲不保证能在该处保留。

Threads/most 在这台 x64 系统报最高字节 0x7ffffffeffff，most_query 成，most_past 失败、错误 87。Sizes/end 是上界后一字节。不能把这个数套给 32 位，也不能由这些观测推出宿主必须空出多少。

### 最高地址的两个问题

[threads.c](../../../tools/nt-answers/threads.c#L28-L45) 先用 VirtualQuery 问最高字节及紧随其后的地址，再从后一地址试保留 64 KiB。三组查询均为前者成功、后者失败。下表最后一列只属于 VirtualAlloc。

| 程序 | 最高字节 | 越界保留时的 Win32 错误 |
|---|---|---|
| [普通 32 位](../../../tools/nt-answers/threads32/windows-2025.tsv#L1-L5) | 0x7ffeffff | 487 |
| [32 位可用大地址](../../../tools/nt-answers/threads-large/windows-2025.tsv#L1-L5) | 0xfffeffff | 487 |
| [64 位](../../../tools/nt-answers/threads/windows-2025.tsv#L1-L5) | 0x7ffffffeffff | 87 |

新题 limit 行的错误来自 [VirtualQuery](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualquery)，文档给出 ERROR_INVALID_PARAMETER。分别核对 core、fixed、large，不能把保留失败的 487 当成查询错误。

## 验收

H/low.rs:27 只验宿主自留区，真机边界看 [q_memory.h](../../../tools/nt-answers/q_memory.h)、[threads.c](../../../tools/nt-answers/threads.c)、[sizes.c](../../../tools/nt-answers/sizes.c)。

新增的 [core.c](../../../tools/nt-answers/clean/core.c) 用第 0、4～6 项分别查低页、4 GiB 两侧和常见映像位置。地址随机化会影响结果，只按位数与实际映像占用比较。
