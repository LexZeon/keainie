# 0390　安装器按登记的文件查占用者

2026-12-29，试做，B208。接 [0244](0244-shared-table-between-base-processes.md)、[0398](0398-open-room.md)。

## 依据

微软 [RmRegisterResources](https://learn.microsoft.com/windows/win32/api/restartmanager/nf-restartmanager-rmregisterresources)
可多次登记文件和进程。[RmGetList](https://learn.microsoft.com/windows/win32/api/restartmanager/nf-restartmanager-rmgetlist)
列出使用这些资源的程序和服务，表短报 ERROR_MORE_DATA，登记目录则报 ERROR_ACCESS_DENIED。
[RM_UNIQUE_PROCESS](https://learn.microsoft.com/windows/win32/api/restartmanager/ns-restartmanager-rm_unique_process)
用进程号和创建时间共同认人。[endsession.c](../../tools/nt-answers/endsession.c) 也是这样登记子进程的。

## 决定

- 补丁 0639 的会话限发起进程。每批登记复制好名字和身份后一次接到表头。列举时在锁里给表头加一次引用，放锁再读文件、问进程和填调用方的表。
  登记和结束不会使正在读的链失效。最后一个读者从头逐段释放，登记很多次也不递归。
- 增加一条仅供底座和这份库对接的 NtQuerySystemInformationEx 扩展，号 0x4b524d01。输入为无终止符的 UTF-16 NT 路径，
  输出为连续的进程号、起时低字、起时高字，每项 12 字节，无指针。WOW64 原样传递。短表只写所需字节数。
  这不是 Windows 公开的类号。两库和宿主要配套更新。不借用真机只问过长度的文件第 47 类。
- 查时才从环境盘符找文件，不再开一个 Windows 文件句柄。按登记用的文件号查各进程的普通项和续表。
  检查进程槽锁、槽主和起时。活着的旧进程有漏记标志、无法取得表或匹配者身份不可靠时报告失败，防止误报无人占用。
  不增共享表字段，不改打开、关闭和删除路径。
- 明确登记的进程与文件查出的进程按同一身份去重，填表前再查 GetProcessTimes。未能识别具体类型时填 RmUnknownApp。
  文件和进程逐一查，期间名单还能变。安装器真正换文件时仍须处理共享冲突。

## 范围

最初只列普通文件打开名和明确登记的进程。没有接服务、跨进程加入会话、关停和恢复。只映射着映像的进程可能没有打开名。
[实测和外验](../research/restart-file-users.md)区分已跑的同进程题、两份共享表映射和未跑的真父子程序。

## 后来（2026-12-29，B208）

真机 deleting.c 的映像关掉普通句柄后仍会挡删除。据 RmGetList，查询时再按原文件号找共享表里的映像持有者。
[装卸实测](../research/restart-images.md)核对了两种位数、硬链接和仅剩视图的情况。沿用第 11 版表和 0639 的接口。
