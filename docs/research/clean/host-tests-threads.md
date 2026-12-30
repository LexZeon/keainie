# 线程测试该比哪些值

依据为[gstls](../../../tools/nt-answers/gstls/windows-2025.tsv)、[threadid](../../../tools/nt-answers/threadid/windows-2025.txt)、[threads](../../../tools/nt-answers/threads/windows-2025.tsv)、[NtCurrentTeb](https://learn.microsoft.com/en-us/windows/win32/api/winnt/nf-winnt-ntcurrentteb)、[GetCurrentThreadStackLimits](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getcurrentthreadstacklimits)、[TlsGetValue](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-tlsgetvalue)。

## 程序怎样问，应该看到什么

NtCurrentTeb 返回当前线程的数据块指针。比并存线程的身份、栈局部变量是否在限内、同一索引的线程私有值。Threads/clean 的 user、low、high、fls 均为 0。

TlsGetValue 返回零也可能成功，合法零值同看 ERROR_SUCCESS。threadid 的 APC 和异常前后结果相同。没有规定给内部字段预填特定地址。

## 验收

本文件 290 行只验旧组件需要的数据。外部核 [gstls.c](../../../tools/nt-answers/gstls.c)、[threadid.c](../../../tools/nt-answers/threadid.c)、[ownstack.c](../../../tools/nt-answers/ownstack.c)。

新增的 [core.c](../../../tools/nt-answers/clean/core.c) 父、子和 APC 交叉比身份、栈和错误，子线程返回高位非零退出码。
