# 构建后能否装入映像

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[notdll](../../../tools/nt-answers/notdll/windows-2025.tsv)。

## 程序怎样问，应该看到什么

给可执行文件路径、目录和启动参数。CreateProcess/ids 核进程号和主线程号，return 等待成功，退出码 0x12345600。成功启动后仍须满足低地址与共享页两份规格。

missing_exe 失败报 2，bad_directory 失败报 267。另以空文件普通装库报 193，切勿把启动失败和装库失败混为一类。编译命令、段名与链接开关均无 Windows 判据。

## 验收

H/run_exe.rs、H/low.rs。[q_spawn.h](../../../tools/nt-answers/q_spawn.h) 和 [notdll.c](../../../tools/nt-answers/notdll.c) 看程序入口能观察的结果。

新增的 [core.c](../../../tools/nt-answers/clean/core.c) 两种位数各从进程入口查地址和初始栈。fixed 与 core 只改编译条件，另比固定映像能否在首选基址启动。
