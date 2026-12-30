# 挂起子进程及结束通知

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[startup](../../../tools/nt-answers/startup/windows-2025.tsv)。

## 程序怎样问，应该看到什么

CreateProcess/suspended 以挂起方式开子程序，退出码先为 0x103，零时等待 0x102，首次恢复返回 1，随后等待 0、退出 0x12345600。after_exit 再等仍 0，主线程和进程都答 0x23456700。

bad_directory 报 267，missing_exe 报 2。startup 的 full、no_flags 都看到 300 字节参数。不要按低 8 位比较退出码。

## 验收

现有测试包括 [q_spawn.h](../../../tools/nt-answers/q_spawn.h)、[startup.c](../../../tools/nt-answers/startup.c)、文件内 launch_survives_the_channel_exactly。

新增的 [core.c](../../../tools/nt-answers/clean/core.c) 在单进程先验线程挂起和退出。[messages.c](../../../tools/nt-answers/clean/messages.c) 的 child 模式另问主线程两次计数和优先级，需跨进程。
