# 进程信息、线程槽及映像比较

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[gstls](../../../tools/nt-answers/gstls/windows-2025.tsv)、[narrow](../../../tools/nt-answers/narrow/windows-2025.tsv)。

## 程序怎样问，应该看到什么

NtQueryInformationThread/times 返回长度 0x20，times_short 为 C0000004，长度仍 a5a5a5a5。GsTls/freed_elsewhere_get 为 0，kept 为 546。Narrow/stopped_set 后再运行，cx=99、dx=4321。

NtAreMappedFilesTheSame 同映像成功，两映像 C00000D4，第二项堆地址 C0000018，未映射 C0000141。不能把同文件的数据视图当同映像。

NtQuerySystemInformationEx 的 core_need 长度不够，答 C0000004 且需要量非零。给足后返回长度等于需要量、可走完记录、处理器数量相符。cache_need 同样报短，足量后至少一条且层级和行大小检查通过。见[总卷](../../../tools/nt-answers/windows/windows-2025.tsv#L1616-L1621)。

## 验收

现有测试包括 [q_thread.h](../../../tools/nt-answers/q_thread.h)、[gstls.c](../../../tools/nt-answers/gstls.c)、[narrow.c](../../../tools/nt-answers/narrow.c)、总卷 NtAreMappedFilesTheSame。

新增的 [core.c](../../../tools/nt-answers/clean/core.c) 对照线程私有值。[text.c](../../../tools/nt-answers/clean/text.c) 只看重开的模块是否仍可查，映像关系仍以原生卷单独判。
