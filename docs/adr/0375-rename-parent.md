# 0375　只给新名字也要留住父目录

2026-12-27，已采用，B141⑳。接 [0241](0241-first-real-programs-lua-sqlite.md)、[0254](0254-hard-links-and-delete-per-name.md)。

## 依据

真 Windows Server 2025 [原生卷](../../tools/nt-answers/windows/windows-2025.tsv)和 [32 位卷](../../tools/nt-answers/windows32/windows-2025.tsv)
的 `rename_simple_name`、`link_simple_name` 在源旁边给出新名字。目录句柄指向的目录改了名，操作仍跟着目录，
见 [swap](../../tools/nt-answers/swap/windows-2025.tsv) 的 rename、rename_across 和 hard_link。三种组合另有[补题](../research/questions-for-windows.md#self-d-001b141)，尚无新答卷。

## 决定

- 只给一段名字时，按账上认出的源打开父目录，从里面核对源，再沿用明给目录句柄的查找。经哪个硬链接名开的能认出来时，要认准那一项。只读打开没记名字时沿用 0254 的规矩。
- 目标按目录句柄给出时，源可能按整条路径打开。改名能用原目录句柄就用，同目录也能借目标的。否则用 Mac 的 `openat` 打开源父目录，全程不跟路径上的符号链接。用目录和末段核对，再交给 `renameatx_np`、`linkat`。对不上就重新找，次数有上限。
- 临时打开的目录只留到这次操作结束。平常打开文件不多留一个描述符。只改一次名，不为了纠错再搬一次。

## 还差什么

固定目录后，Mac 上别的程序仍能单独换掉末段文件。两头都按完整路径的 MoveFileEx 和外接盘上的备份替换另见 B141⑭⑰。
[复现和复测](../research/rename-parent.md)。
