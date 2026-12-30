# 请求队列的设备操作

依据为[httpd](../../../tools/nt-answers/httpd/windows-2025.txt)、[httpqueue](../../../tools/nt-answers/httpqueue/windows-2025.tsv)。

## 程序怎样问，应该看到什么

[httpd.c](../../../tools/nt-answers/httpd.c) 的 queue 用版本 1 新建答 0，版本 2 带 0x100 答 87，关假句柄答 6。named 既有同名答 183，指定打开已有答 0，关成功，按不存在名字打开答 2。

已经收下的请求取消成功，再发答 1229、0 字节。区别尚未完成的接收，见 parked 一页。以上只约束 HTTP API，对检索命中无需安排源码重写。

## 验收

现有测试包括 [httpd.c](../../../tools/nt-answers/httpd.c)、[httpqueue.c](../../../tools/nt-answers/httpqueue.c)。

新增的 [devices.c](../../../tools/nt-answers/clean/devices.c) 不监听端口，仅验坏标志、坏句柄及队列的关闭，网络收发仍用原题。
