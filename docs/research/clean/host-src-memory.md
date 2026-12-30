# 访问错误和算术错误的分类

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[bits](../../../tools/nt-answers/bits/windows-2025.tsv)。

## 程序怎样问，应该看到什么

exception/read_reserved、write_readonly、call_no_execute 报 C0000005，记录读 0、写 1、执行 8 和地址，write_readonly_after 仍只读且值 0。除数为零 C0000094，商溢出 C0000095，Bits 的负数两题同样区分。

非法指令 C000001D，特权指令 C0000096，断点 80000003。stack_overflow 的写触发 C00000FD，进入一次，线程退出 77。不能据此要求宿主故障类型与来宾错误一一对应。

## 验收

现有测试包括 [q_exception.h](../../../tools/nt-answers/q_exception.h)、[bits.c](../../../tools/nt-answers/bits.c)、H/stack.rs。

新增的 [exception.c](../../../tools/nt-answers/clean/exception.c) 加软件抛出、可继续的对照，记录参数和返回。硬件分类仍由原卷验证。
