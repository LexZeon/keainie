# 主线程与消息的归属

依据为[threadid](../../../tools/nt-answers/threadid/windows-2025.txt)、[window](../../../tools/nt-answers/window/windows-2025.tsv)、[PostThreadMessageW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-postthreadmessagew)。

## 程序怎样问，应该看到什么

向已有队列的线程投消息，成功非零，取消息的线程应能看到参数。threadid 的 proc_for_another_thread、after_send 均 1 1。Window/hook_other_thread 在接收方记录到 401、7、8 及返回 77。

无队列或无效线程号返回 0，错误 ERROR_INVALID_THREAD_ID。投递成功不代表过程已经执行。宿主线程个数、身份和轮询方法均不可从这些结果推定。

## 验收

H/main_thread.rs 为宿主约束。[threadid.c](../../../tools/nt-answers/threadid.c)、[window.c](../../../tools/nt-answers/window.c) 给外部结果。

新增的 [dispatch.c](../../../tools/nt-answers/clean/dispatch.c) 用自己的队列区分只看、取走、再取。[messages.c](../../../tools/nt-answers/clean/messages.c) 对照跨线程前后的线程号。
