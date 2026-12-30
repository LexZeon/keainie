# 按 API 集契约装库

依据为[notdll](../../../tools/nt-answers/notdll/windows-2025.tsv)、[LoadLibraryW](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryw)、[GetProcAddress](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-getprocaddress)。

## 程序怎样问，应该看到什么

LoadLibraryW 成功得到可用于查导出的模块句柄，GetProcAddress 按导出名和大小写查询，成功得到地址。具体契约是否存在要按系统版本问。

失败都返回 NULL，立即读错误。NotDll/missing_0 为 126，missing_2 为 2，仅限普通缺文件对照，不能外推给缺契约。

[LoadLibraryExW](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryexw) 在本题只搜系统目录。普通加载的模块再次装入增加引用，释放其中一次后仍应能用剩余引用查询。契约名以实际测得的可用性为准，不能要求它和普通模块句柄相等。

## 验收

H/api_sets.rs:85、109、133、152 只看内部表与装库前提。[notdll.c](../../../tools/nt-answers/notdll.c) 看失败。

新增的 [text.c](../../../tools/nt-answers/clean/text.c) 以普通模块、同步契约、虚构契约、缺文件四组区分失败阶段，重开后释放一次再查 Sleep。
