# 转发调用的参数和输出

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[NtCurrentTeb](https://learn.microsoft.com/en-us/windows/win32/api/winnt/nf-winnt-ntcurrentteb)、[SetLastError](https://learn.microsoft.com/en-us/windows/win32/api/errhandlingapi/nf-errhandlingapi-setlasterror)。

## 程序怎样问，应该看到什么

NtCurrentTeb 给当前线程指针，SetLastError 不返回状态。NtSetEvent 可省前值，成功仍置位。NtQueryPerformanceCounter 可以省频率，计数仍写。NtAllocateVirtualMemory/one_byte 答长 0x1000、64 KiB 对齐、初值零。

事件只有查询权限答 C0000022，不写前值、不置位。频率地址只读时 C0000005，不写计数。分配长度零答 C000000D。其他调用逐项按总卷同名组核，不能统一把出错输出清零。

## 验收

H/unix_libraries.rs:182 查能否接住。[q_event.h](../../../tools/nt-answers/q_event.h)、[q_memory.h](../../../tools/nt-answers/q_memory.h) 和总卷查输出。

新增的 [devices.c](../../../tools/nt-answers/clean/devices.c) 加二次等待与重复关闭的可见结果。[core.c](../../../tools/nt-answers/clean/core.c) 比线程身份及局部存储读后的错误。
