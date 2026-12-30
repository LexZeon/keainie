# 异步过程调用的触发和复用

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[specialapc](../../../tools/nt-answers/specialapc/windows-2025.tsv)、[fileapc](../../../tools/nt-answers/fileapc/windows-2025.txt)、[SleepEx](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-sleepex)。

## 程序怎样问，应该看到什么

普通异步调用排在本线程，进入可提醒等待时执行。APC2/普通 为 192、参数 9。fileapc 的首个异步写先返回，回调同线程、100 字节，SleepEx 返 192。

NtQueueApcThreadEx/reserve 成功，未用完再排 C00000F0，等到 0xc0、回调得 123。再用成功得 789。给 I/O 预留答 C0000024，坏句柄 C0000008。

## 验收

现有测试包括 [specialapc.c](../../../tools/nt-answers/specialapc.c)、[fileapc.c](../../../tools/nt-answers/fileapc.c)、H/queued_calls.rs、模块内测试。

新增的 [core.c](../../../tools/nt-answers/clean/core.c) 排本线程一次，先普通零时等、再可提醒等、再零时复查。回调核参数、身份、栈、TLS。
