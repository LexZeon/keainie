# 进程初始化与依赖缺失

依据为[start](../../../tools/nt-answers/start/windows-2025.tsv)、[startup](../../../tools/nt-answers/startup/windows-2025.tsv)、[windows](../../../tools/nt-answers/windows/windows-2025.tsv)。

## 程序怎样问，应该看到什么

start/sizes 三项均为 1，flags 已规范化，当前目录句柄可用。Startup/full 传标题和 300 字节附加信息，子进程看到原长、校验 9004af8c。孙进程 full_grand 回默认。

空标题与未传标题分开，empty_title 为空，none 为自身名。CreateProcess/bad_directory 失败 267。运行时缺内部资源的处理没有真机对应。

## 验收

现有测试包括 [start.c](../../../tools/nt-answers/start.c)、[startup.c](../../../tools/nt-answers/startup.c)、H/run_exe.rs。

新增的 [text.c](../../../tools/nt-answers/clean/text.c) 对照初始化后可用的系统导出和语言转换。删除宿主资源的失败路径只做宿主测试。
