# 未连接的流式套接字

依据为[net](../../../tools/nt-answers/net/windows-2025.tsv)、[notconn](../../../tools/nt-answers/notconn/windows-2025.tsv)。

## 程序怎样问，应该看到什么

未启动套接字库时 Net/before_startup 见 10093。新建未连接 TCP，NC/tcp_fresh_recv、send、recv0、send0、peek 均 -1、10057。

同一状态 recvfrom 为 -1、10022。fionread 为 0、错误栏 0。Net/closed_twice 为 10038。不同取址方式不能一概而论。

## 验收

现有测试包括 [net.c](../../../tools/nt-answers/net.c)、[notconn.c](../../../tools/nt-answers/notconn.c)、[notconn/entry.c](../../../tools/nt-answers/notconn/entry.c) 和本模块单测。

新增的 [devices.c](../../../tools/nt-answers/clean/devices.c) 用未连接套接字对照关闭前后，未绑定、不连接、不发送。另见 questions 第 13 题。
