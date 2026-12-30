# 路径解析和打开文件

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[GetFullPathNameW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfullpathnamew)。

## 程序怎样问，应该看到什么

GetFullPathNameW 对相对名给出完整路径及末段位置，成功长度不计终止符，空间不够所需长度计终止符。NtOpenFile/file 成功，状态块 0、信息 1。drive_root 成功。

只缺末名为 C0000034，缺盘 C000003A，relative_without_root 为 C000003B。missing_leaves 的句柄和状态块都不动。目录当文件 C00000BA，文件当目录 C0000103。拼出路径不等于文件已存在。

## 验收

现有测试包括 [q_open.h](../../../tools/nt-answers/q_open.h)、H/open_files.rs、H/unix_calls.rs。

新增的 [text.c](../../../tools/nt-answers/clean/text.c) 用带点和回退的相对路径，问长、差一、刚好，查最后一段并核越界哨兵。宿主路径字符串不做判据。
