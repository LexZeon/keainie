# 线程身份、局部存储与换栈

依据为[gsid](../../../tools/nt-answers/gsid/windows-2025.txt)、[gstls](../../../tools/nt-answers/gstls/windows-2025.tsv)、[threadid](../../../tools/nt-answers/threadid/windows-2025.txt)、[threads](../../../tools/nt-answers/threads/windows-2025.tsv)、[threads32](../../../tools/nt-answers/threads32/windows-2025.tsv)、[ownstack](../../../tools/nt-answers/ownstack/windows-2025.txt)、[bits](../../../tools/nt-answers/bits/windows-2025.tsv)、[narrow](../../../tools/nt-answers/narrow/windows-2025.tsv)、[GetCurrentThreadStackLimits](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getcurrentthreadstacklimits)、[TlsGetValue](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-tlsgetvalue)、[NtCurrentTeb](https://learn.microsoft.com/en-us/windows/win32/api/winnt/nf-winnt-ntcurrentteb)。

## 程序怎样问，应该看到什么

threadid 的 main、in_handler、in_apc、in_proc、after_send 都答 1 1，八条并存线程可区分。GsTls/fresh 为 0。主线程设 273 后相邻槽仍 0，别的线程两槽初值都是 0，分别写 546、819 不动主线程。读回直接改的值为 1092。

释放后 freed、freed_elsewhere、taken_again_elsewhere 都为 0，kept 仍 546。ownstack 的「长到底」见 C00000FD，触点距开头 0x3000，低界距开头 0x1000。非溢出对照「没碰到保护页」前后低界不变。

### 从程序入口查到的初始状态

[64 位启动卷](../../../tools/nt-answers/windows/windows-2025.tsv#L585-L602)和[32 位启动卷](../../../tools/nt-answers/windows32/windows-2025.tsv#L583-L600)有相同的这些观测。

- TEB、PEB、启动参数所在页均提交、私有、读写。TEB 能指回自己，和 PEB 的分配基址相同。参数另分配，起点没有按页对齐。Peb/processors 和查询相符。
- 当前栈从低界到顶为一段读写区。相邻保护页长 0x1000、保护 0x104，与栈同一分配。栈的预留底部未提交。start_stack_grow 的低界移动 0x3000，异常处理器收到 0 次，下面仍有保护页。增长时不应将这次保护页触发交给应用。
- [gsid](../../../tools/nt-answers/gsid.c) 直接读进程号和线程号，和两个公开查询一一比，合计 0 处不同。[gsrace 的结果](../../../tools/nt-answers/gsrace/windows-2025.txt)为全部停下，两种读取各 0 次变化。[32 位单卷](../../../tools/nt-answers/narrow32/windows-2025.tsv#L6-L12)分别查主线程与新线程，自己的栈内位置与自身指针均成立。
- [新线程通知](../../../tools/nt-answers/threads/windows-2025.tsv#L38-L41)按 0、2、0x20、0 的标志顺序，进入和退出次数依次为 1/1、0/0、0/1、1/1。[32 位](../../../tools/nt-answers/threads32/windows-2025.tsv#L38-L41)第三组为 0/0，该组退出码不判。挂起后才运行另看 [bits](../../../tools/nt-answers/bits/windows-2025.tsv#L9-L10) 的原始参数和改后退出码。
- TlsGetValue 读合法零值，返回 NULL 且清掉旧错误。新线程的实际初始错误值不由该调用证明。GetCurrentThreadStackLimits 返回调用线程栈界限，不能拿它推断所有用户换入的栈都在原范围内。

## 验收

H/threads.rs、H/stack.rs、[gsrace.c](../../../tools/nt-answers/gsrace.c) 和各卷同名题。bits 的 fresh_registers 核参数，narrow 的 stack_thread 核 32 位栈。

新增的 [core.c](../../../tools/nt-answers/clean/core.c) 在主线程、挂起再启动的子线程、本线程 APC 里比身份和局部变量所在范围，先设错误 777 再读空槽。[zero.c](../../../tools/nt-answers/clean/zero.c) 另问新线程地址约束。
