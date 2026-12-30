# 库版本测试的界限

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[GetProcAddress](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-getprocaddress)。

## 程序怎样问，应该看到什么

按名查可用导出，然后测可区分的行为。NtClose/ok 为 0，twice 为 C0000008。NtQueryPerformanceCounter/no_frequency 成功并写计数，空计数指针 C0000005。

缺导出时查址返回 NULL。某一版私有入口的数量、编号连续与否没有通用 Windows 答案。不得据此解析系统文件。

[devices.c](../../../tools/nt-answers/clean/devices.c) 在无调试器的进程中按名取 NtClose，分别关手动与自动事件，立即复关。[system.c](../../../tools/nt-answers/clean/system.c) 按名取 NtQuerySystemInformation，以长度边界排除误调其他入口。

## 验收

本文件 every_number_has_one_name 仅适用于指定构建。总卷 [q_close.h](../../../tools/nt-answers/q_close.h) 等按行为判。

新增的 [graphics.c](../../../tools/nt-answers/clean/graphics.c) 对系统模块只用公开查名 API，核存在和缺名，不读代码。
