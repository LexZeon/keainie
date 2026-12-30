# 装载测试的外部判据

依据为[LoadLibraryW](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryw)、[GetProcAddress](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-getprocaddress)、[notdll](../../../tools/nt-answers/notdll/windows-2025.tsv)。

## 程序怎样问，应该看到什么

传已知模块名，然后用精确拼写和不存在的名字分别查导出。已装模块仍可查，缺导出返回 NULL 并立即记错误。

空文件普通装入失败 193，作为数据文件失败 1006。不要用内部表的版本、项数或内存位置代替查导出。

## 验收

本文件四项为互操作检查。[notdll.c](../../../tools/nt-answers/notdll.c) 提供负例。

新增的 [text.c](../../../tools/nt-answers/clean/text.c) 的 load、again、kept 三段分别记录是否能装、能查、释放一个引用后仍能查。
