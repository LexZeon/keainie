# 动态装库和本机名缓冲区

依据为[net](../../../tools/nt-answers/net/windows-2025.tsv)、[notdll](../../../tools/nt-answers/notdll/windows-2025.tsv)、[gethostname](https://learn.microsoft.com/en-us/windows/win32/api/winsock/nf-winsock-gethostname)、[LoadLibraryW](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryw)。

## 程序怎样问，应该看到什么

普通加载成功得到模块句柄。初始化套接字库后给 gethostname 足量空间，成功返回 0，名字非空并以零结束。Net/hostname 为 e0 some=1。只比长度与终止符，名称不固定。

普通装库缺文件 126、空文件 193。gethostname 失败为 SOCKET_ERROR，读 WSAGetLastError，容量不足看 WSAEFAULT。宿主动态库是否驻留没有真机判据。

## 验收

H/unix_libraries.rs:182、191，[net.c](../../../tools/nt-answers/net.c)、[notdll.c](../../../tools/nt-answers/notdll.c)。

新增的 [devices.c](../../../tools/nt-answers/clean/devices.c) 比问到的长度与多一个结尾的位置，不输出名字。[text.c](../../../tools/nt-answers/clean/text.c) 核重复装载。
