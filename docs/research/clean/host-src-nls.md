# 默认语言和字符转换

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[MultiByteToWideChar](https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-multibytetowidechar)。

## 程序怎样问，应该看到什么

英文卷 NtQueryDefaultLocale/user 和 system 均成功且 LCID 0x409，NtQueryDefaultUILanguage/query 与公开查询一致。MultiByteToWideChar 给 UTF-8 字节，容量 0 时问 UTF-16 单元数，源长 -1 包括结尾零。

语言查询空指针 C0000005。输入长度 0 转换失败。短输出报 ERROR_INSUFFICIENT_BUFFER。严格模式坏序列报 ERROR_NO_UNICODE_TRANSLATION。未公开的资源编号和缺表错误不可据此填写。

## 验收

现有测试包括 [q_locale.h](../../../tools/nt-answers/q_locale.h)、H/nls.rs，文件内 328、369、382、397 行试损坏或不完整数据。

新增的 [text.c](../../../tools/nt-answers/clean/text.c) 比补充平面字符的显式长度与 -1，截断末字节分别问严格与默认模式。
