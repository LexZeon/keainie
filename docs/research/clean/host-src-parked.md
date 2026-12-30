# 取消未完成的接收

依据为[httpd](../../../tools/nt-answers/httpd/windows-2025.txt)、[httpd/small32.windows-2025.txt](../../../tools/nt-answers/httpd/small32.windows-2025.txt)、[httpqueue](../../../tools/nt-answers/httpqueue/windows-2025.tsv)。

## 程序怎样问，应该看到什么

httpd 的 cancelled 先异步接收，初答 997、0 字节，按这笔操作取消首次 1、再试 0。完成包 995、字节 0、状态 C0000120。

不要把同行的 258 认作第二次取消的固定错误，原题同一表达式里调用与取错，先后未定。已经收到再取消的 send 是 1229。httpqueue 的子进程关闭后父端仍可查 321。

## 验收

本文件 148、163、175 行及 [httpd.c](../../../tools/nt-answers/httpd.c):289。

新增的 [devices.c](../../../tools/nt-answers/clean/devices.c) 把取消与读错误分成两条语句，各自记录，区分同步返回、挂起、取消后等待结果。只在独立测试环境运行。
