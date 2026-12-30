# 异常记录、处理顺序和继续执行

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[bits](../../../tools/nt-answers/bits/windows-2025.tsv)。

## 程序怎样问，应该看到什么

exception/read_reserved、write_readonly、call_no_execute 各进处理器一次，代码 C0000005，参数两个，首项分别 0、1、8，第二项为触及地址。写失败后保护 2、值 0。delivery 中记录和现场在当前栈，改过的寄存器生效。

divide_by_zero 和 divide_overflow 分别 C0000094、C0000095，无参数。raise 两参数和 5，raise_too_many 只报 15 个。handler_order 为 BAC，continue_handler_stops 为 AC。不要把未使用的参数槽当输出。

[硬件与软件异常对照](../../../tools/nt-answers/windows/windows-2025.tsv#L1853-L1877)中 raise_too_many 的实际输入是 [20 个参数](../../../tools/nt-answers/q_exception.h#L332-L337)。新题问的是相邻的 15 与 16，不能把旧卷改名充当新答案。普通栈溢出触点距预留底部 0x3000，低界余 0x1000，线程退出 77。保底改为 20 KiB 后触点余 0x6000，低界仍余 0x1000。

## 验收

现有测试包括 [q_exception.h](../../../tools/nt-answers/q_exception.h)、[bits.c](../../../tools/nt-answers/bits.c)、文件内 305 行及末尾现场测试。

新增的 [exception.c](../../../tools/nt-answers/clean/exception.c) 比较零个、十五个、十六个参数进入处理器时的数量、末项与返回后线程身份。
