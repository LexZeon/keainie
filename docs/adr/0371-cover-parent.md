# 0371　覆盖改名时用同一份目录句柄核对、改名和登记

2026-12-29，已采用，B141⑭。接 [0254](0254-hard-links-and-delete-per-name.md)、[0375](0375-rename-parent.md)。

## 依据

Windows Server 2025 的 [Swap/rename_across](../../tools/nt-answers/swap/windows-2025.tsv) 按目录句柄改名，线程和进程组各错 0 次。
[link_then_rename](../../tools/nt-answers/windows/windows-2025.tsv) 改掉经句柄打开的那一项，另一项还在。
[并发存盘卷](../../tools/nt-answers/two-files/race.windows-2025.txt)的 MoveFileEx 和句柄两组都没丢正名、没读到半份。
这些答案没规定 Mac 在两次系统调用之间换目录该怎么办。

## 决定

按 Apple openat(2)、fstatat(2)、renameatx_np(2)，普通文件盖文件、目录盖空目录都在开着的父目录下核对和改名。
沿用程序给的句柄。两条整路径写的是同一父目录时只开一次，分开时先固定源，临近检查目标再固定目标。
刚开就改、没有固定文件号、打不开原稿留副本，也不退回按整路径覆盖。
认不准交回原循环。动手只改一次，沿用目标目录更新打开名，再释放临时句柄。

## 后果

[实测](../research/cover-parent.md)中，刚开就改多花约 2～4 微秒。父目录调换后，新目录的同名文件不再被搬走或盖掉。
目录打开失败可能让覆盖失败。这里没有消除单独换末段文件的空当，没改无目标的新名、只改大小写、目录盖文件和合并硬链接的处理。
