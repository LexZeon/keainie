# 测试库该产生哪些可见副作用

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[MultiByteToWideChar](https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-multibytetowidechar)。

## 程序怎样问，应该看到什么

传未置位的手动事件，NtSetEvent/manual_unset 回前值 0、置位，再设前值 1。NtWaitForSingleObject/manual_set 立即成功仍置位，auto_set 第二次等为 0x102。

NtClose 首次 0，再关 C0000008。UTF-8 末字符不完整且要求严格时转换答 0，查 ERROR_NO_UNICODE_TRANSLATION。调试日志文本没有可比的 Windows 输出。

## 验收

H/unix_libraries.rs:191 调测试库。[q_event.h](../../../tools/nt-answers/q_event.h)、[q_wait.h](../../../tools/nt-answers/q_wait.h)、[q_close.h](../../../tools/nt-answers/q_close.h) 提供状态。

新增的 [text.c](../../../tools/nt-answers/clean/text.c) 对照坏字符和短目标。[core.c](../../../tools/nt-answers/clean/core.c) 在等待前后核身份。另用 [devices.c](../../../tools/nt-answers/clean/devices.c) 核自动与手动事件。
