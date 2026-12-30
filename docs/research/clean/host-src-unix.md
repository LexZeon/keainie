# 路径与线程错误的可见结果

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[GetFullPathNameW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfullpathnamew)、[SetLastError](https://learn.microsoft.com/en-us/windows/win32/api/errhandlingapi/nf-errhandlingapi-setlasterror)。

## 程序怎样问，应该看到什么

给相对文件名和容量，路径成功返回不含结尾零的长度，容量不足时返回含零的需求。调用线程 SetLastError 后立即 GetLastError 应取到同一值。

NtOpenFile/missing 返回 C0000034。不要把路径规范化成功当打开成功。内部调试输出和宿主函数编号没有对应 Windows 状态。

## 验收

H/unix_calls.rs:40、68 只验对接，[q_open.h](../../../tools/nt-answers/q_open.h) 验真正的打开结果。

新增的 [text.c](../../../tools/nt-answers/clean/text.c) 比长度边界。[core.c](../../../tools/nt-answers/clean/core.c) 在新线程先置 777，读合法空 TLS 后查清零。
