# 可选图形库的可用范围

依据为[LoadLibraryW](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryw)、[GetProcAddress](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-getprocaddress)、[notdll](../../../tools/nt-answers/notdll/windows-2025.tsv)。

## 程序怎样问，应该看到什么

仅规定 Windows 装库边界。指定模块不存在时 LoadLibraryW 失败返回 NULL，立即取错误。若安装了库，成功的句柄供查导出。记录位数和是否有运行时。

NotDll/missing_0 的 126 是普通缺库对照。没有真机卷证明特定系统必须随附 Vulkan、哪种设备可用、创建实例或提交应返回哪个值。不能把装库成功等同于设备可用。

## 验收

本文件末尾单测只验对接。[vktri.c](../../../tools/nt-answers/vktri.c) 有设备和画面题，未见同名已收真机卷。

新增的 [graphics.c](../../../tools/nt-answers/clean/graphics.c) 仅查系统目录中的库与导出。另收 [vktri.c](../../../tools/nt-answers/vktri.c) 的 device 和默认组，保留无设备的失败结果。
