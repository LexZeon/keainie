# 回调前后的结果与线程身份

依据为[threadid](../../../tools/nt-answers/threadid/windows-2025.txt)、[window](../../../tools/nt-answers/window/windows-2025.tsv)、[nesting](../../../tools/nt-answers/nesting/windows-2025.tsv)。

## 程序怎样问，应该看到什么

threadid 在 in_proc、after_proc、after_send 的两个对照都为 1。Window/hook_send 的 401 携带 5 和 6，过程结果 77 出现在返回通知中。

Nesting/hooked 为深 31、返回 0、错误哨兵 dead。in_hook 同深返回 1。不能从返回值推出现场采用固定指令地址。

## 验收

H/user_callbacks.rs、H/low.rs、[threadid.c](../../../tools/nt-answers/threadid.c)。

新增的 [messages.c](../../../tools/nt-answers/clean/messages.c) 发送后查线程、返回值和回写结构。回调内部机器地址不作为验收常量。
