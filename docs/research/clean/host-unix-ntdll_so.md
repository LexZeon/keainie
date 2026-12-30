# 字符、错误码和事件的外部对照

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[SetLastError](https://learn.microsoft.com/en-us/windows/win32/api/errhandlingapi/nf-errhandlingapi-setlasterror)、[MultiByteToWideChar](https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-multibytetowidechar)、[TlsGetValue](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-tlsgetvalue)。

## 程序怎样问，应该看到什么

SetLastError 的值属于本线程。合法空槽 TlsGetValue 清错。NtSetEvent/no_previous 仍置位。UTF-8 明确给字节数时，只处理给定字节，未包含终止符时不要求附加零。

无效事件句柄 C0000008。目标不足返回 0，错误 ERROR_INSUFFICIENT_BUFFER。输出日志开关和宿主字符串的内部规范化不可按 Win32 API 直接推导。

## 验收

H/unix_libraries.rs:191、334。总卷 NtSetEvent、NtClose。

新增的 [text.c](../../../tools/nt-answers/clean/text.c) 末尾留哨兵，[core.c](../../../tools/nt-answers/clean/core.c) 在子线程先设错再读零。[devices.c](../../../tools/nt-answers/clean/devices.c) 补事件状态变化。
