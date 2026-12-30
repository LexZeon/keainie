# 图形库名字的可查性

依据为[GetProcAddress](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-getprocaddress)、[LoadLibraryW](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryw)。

## 程序怎样问，应该看到什么

仅对成功打开的模块问名字。GetProcAddress 成功得导出地址，查不到返回 NULL，失败立即记错误。按名字查时拼写和大小写须与导出相同。

区分模块不存在、缺导出、设备不提供功能。Windows 装载文档不能规定实例或设备的扩展集合，不能给私有表的长度、次序或缺项赋值。

## 验收

可对照 [vktri.c](../../../tools/nt-answers/vktri.c):55 起的装载检查，以及 host/src/vulkan.rs:782、802 的内部测试。

新增的 [graphics.c](../../../tools/nt-answers/clean/graphics.c) 以 vkGetInstanceProcAddr、改大小写、虚构名三组比较。设备层仍待真机卷。
