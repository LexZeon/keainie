# 文件名筛选与续取

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[FindFirstFileW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-findfirstfilew)。

## 程序怎样问，应该看到什么

FindFirstFileW 给目录与模式，成功返回搜索句柄及首项。NtQueryDirectoryFile/c63_chain 有 B1.txt 和 B2.txt，两项步长 0x80。c63_one_short 回 80000005，写 0x7c，首名 A1.tx，再取仍是完整 A1.txt。

Win32 无匹配答 INVALID_HANDLE_VALUE、ERROR_FILE_NOT_FOUND。原生 miss 首次 C000000F，续查 80000006。不要读失败的 Win32 输出。`*.*`对无扩展名文件的结果待卷。

## 验收

现有测试包括 [q_listdir.h](../../../tools/nt-answers/q_listdir.h)、文件内 dos_wildcards_follow_the_documentation、mask_edges_count_utf16_units。

待答的 [askpack/patterns.c](../../../tools/nt-answers/askpack/patterns.c) 覆盖掩码，见 questions 第 07 题。[devices.c](../../../tools/nt-answers/clean/devices.c) 另在自建目录只放有、无扩展名两项查`*.*`。
