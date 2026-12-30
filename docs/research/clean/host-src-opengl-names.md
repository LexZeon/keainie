# 区分模块导出和上下文扩展

依据为[wglGetProcAddress](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-wglgetprocaddress)、[GetProcAddress](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-getprocaddress)。

## 程序怎样问，应该看到什么

给已装模块及导出名，GetProcAddress 按精确拼写查，成功得地址。wglGetProcAddress 问的是当前呈现上下文可用的扩展，成功得到可用地址。

无当前上下文，后者返回 NULL，立即取错误。不能因此判模块未装，也不能要求每个驱动都有同一批扩展。无公开依据指定内部顺序。

## 验收

H/opengl.rs:886 是无上下文对照，[wgl.c](../../../tools/nt-answers/wgl.c) 覆盖有上下文绘制。

新增的 [dispatch.c](../../../tools/nt-answers/clean/dispatch.c) 无上下文查名字，[graphics.c](../../../tools/nt-answers/clean/graphics.c) 按完整名、大小写变体、缺名问导出，不调用未知地址。
