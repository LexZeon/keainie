# 启动时的位数和环境

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[windows32](../../../tools/nt-answers/windows32/windows-2025.tsv)、[start](../../../tools/nt-answers/start/windows-2025.tsv)。

## 程序怎样问，应该看到什么

CreateProcess/env_self_processor_architecture 在 64 位进程是 AMD64，在该 32 位卷是 x86。env_self_processor_architew6432 分别缺省和 AMD64。Peb/processors 与系统查询相符。start 的命令行与映像名都留 2 字节余量，结尾为零。

env_default_agree 分别核对处理器数量、级别、修订、标识等关系。默认环境和当前环境须分开。缺目录创建失败 267。宿主盘符选择及具体厂商字符串无此卷依据。

## 验收

现有测试包括 [q_spawn.h](../../../tools/nt-answers/q_spawn.h)、[start.c](../../../tools/nt-answers/start.c)、本文件 595、622、800 行。

新增的 [system.c](../../../tools/nt-answers/clean/system.c) 仅输出位数与架构关系。[messages.c](../../../tools/nt-answers/clean/messages.c) 的 child 模式验父进程指定启动条件。
