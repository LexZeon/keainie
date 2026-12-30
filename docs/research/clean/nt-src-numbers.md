# 调用导出函数后能看到什么

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)。

## 程序怎样问，应该看到什么

按导出名调用，NtClose/ok 为 0，twice 和 null 为 C0000008。NtSetEvent/manual_unset 成功返回前值 0，再设前值 1。用不同参数数目和输出区分入口。

给信号量作事件答 C0000024。bad_previous 为 C0000005 且事件仍未置位。调用号、指令字节、导出顺序与 OS 版本间的固定对应均不在验收范围。

[devices.c](../../../tools/nt-answers/clean/devices.c) 用刚创建的事件测一次关与立即再关，期间不创建新句柄。[system.c](../../../tools/nt-answers/clean/system.c) 则在同一个导出上比较不同信息类、不同长度的写回和尾部。按 [interrupt 和 time_adjustment](../../../tools/nt-answers/windows/windows-2025.tsv#L1411-L1420) 分开判。

## 验收

本文件 82 行、N/wine_ntdll.rs 和 H/low.rs 检查内部格式。[q_close.h](../../../tools/nt-answers/q_close.h)、[q_event.h](../../../tools/nt-answers/q_event.h) 才校验输出。

新增的 [text.c](../../../tools/nt-answers/clean/text.c) 重开模块，查存在和不存在的导出，释放一次后再查。[core.c](../../../tools/nt-answers/clean/core.c) 在等待、APC 及返回后复查身份。
