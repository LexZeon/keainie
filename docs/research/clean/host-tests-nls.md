# 语言测试该怎样判错

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[MultiByteToWideChar](https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-multibytetowidechar)。

## 程序怎样问，应该看到什么

先分别问系统和用户默认区域，再问 UI 语言。英文机前两项为 409，后者只比较与公开结果相同。另给 UTF-8 串，用长度查询与实际转换交叉核对。

NtQueryDefaultLocale/bad_pointer 和 NtQueryDefaultUILanguage/null 均 C0000005。转换短一格返回 0，错误 ERROR_INSUFFICIENT_BUFFER。不可把内部种类和缺表错误当真机答案。

## 验收

本文件 155 行是内部预期。[q_locale.h](../../../tools/nt-answers/q_locale.h) 看外部调用。

新增的 [text.c](../../../tools/nt-answers/clean/text.c) 补长度单位、哨兵和截断。语言、地区与代码页需要分别标注。
