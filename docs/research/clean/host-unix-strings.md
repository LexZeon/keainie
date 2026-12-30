# 字符串长度、错误和大小写

依据为[widecase](../../../tools/nt-answers/widecase/windows-2025.tsv)、[MultiByteToWideChar](https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-multibytetowidechar)。

## 程序怎样问，应该看到什么

显式输入字节数与 -1 分开测。A 加一个补充平面字符，显式 5 字节得 3 个 UTF-16 单元，含终止零得 4。widecase 的 C 分组英文字母变小写 26 项摘要 26932d47，变大写 26 项 bfb4b047。

目标少一格报 ERROR_INSUFFICIENT_BUFFER。严格模式坏序列报 ERROR_NO_UNICODE_TRANSLATION。大小写摘要只约束 [widecase.c](../../../tools/nt-answers/widecase.c) 测的那一组，不能替代全部 Unicode 规则。

## 验收

现有测试包括 [widecase.c](../../../tools/nt-answers/widecase.c)、H/unix_libraries.rs、host/src/nls.rs 单元测试。

新增的 [text.c](../../../tools/nt-answers/clean/text.c) 截断多字节字符，比较默认与严格结果。只把公开转换当应用层判据。
