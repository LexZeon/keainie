# 读时间的一致性

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[GetTickCount64](https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-gettickcount64)。

## 程序怎样问，应该看到什么

GetTickCount64 给启动以来的毫秒数，不设失败码。[q_misc3.h](../../../tools/nt-answers/q_misc3.h) 按无符号差小于 200 比 NtGetTickCount 与 GetTickCount。NtQuerySystemTime/same_as_file_time 为 1。

NtQuerySystemTime/null 为 C0000005。NtQueryPerformanceCounter 可省频率。空计数指针答 C0000005 且频率不写。偏 1 或 2 字节答 80000002，偏 4 字节成功。频率 0x989680 是该机观测。

[SharedTime](../../../tools/nt-answers/windows/windows-2025.tsv#L1489-L1493) 和[题面](../../../tools/nt-answers/probe.c#L560-L597)给出了比较方法。低 32 位与 GetTickCount 连比最多三次，至少一次相同。中断时间换算成毫秒后与 GetTickCount64 相差不超过 32 ms。不含休眠的读数应为正且不超过先读的中断时间加 320000 个 100 ns。样本最小步长 10～16 ms，最大步长不足 100 ms，这些是该题容差。

## 验收

H/shared_time.rs:63、81、105 及 NtQueryPerformanceCounter/never_back。

新增的 [core.c](../../../tools/nt-answers/clean/core.c) 跨普通等待和可提醒等待比两次毫秒值。允许同值，不从采样推断内部更新时间顺序。
