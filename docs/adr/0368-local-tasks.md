# 0368　任务计划在底座环境内登记

2026-12-28，试做，B207。

## 依据

微软公开的 [ITaskService](https://learn.microsoft.com/windows/win32/api/taskschd/nn-taskschd-itaskservice)、
[ITaskFolder](https://learn.microsoft.com/windows/win32/api/taskschd/nn-taskschd-itaskfolder) 和
[RegistrationTrigger](https://learn.microsoft.com/windows/win32/taskschd/registrationtrigger)
把连接、登记、触发和运行分成不同的操作。底座没有持续开机的系统，服务管理器是按需开的，最后一个普通程序退出后也会收场。
原来的 taskschd 依赖 Schedule 服务和本地 RPC，动作和触发器都没有保存在定义里。

## 决定

仅在底座的 taskschd 里实现本地当前用户的任务库。每个环境的 `HKCU\Software\Keainie\Tasks` 下，
子键是文件夹，值名是任务名，值是任务定义 XML。沿用底座注册表的持久化，两种位数用同一个视图。
读集合时取名字快照，读单项时重新取定义。登记、更新先生成副本，成功写入后才检查登记触发器。
触发用这次的副本，按需运行用重新打开的定义。都只在 Windows 环境内启动单个 Exec。不给 Mac 装定时器或登录项。

## 后果

没有导入 schedsvc 的旧文件，直接走调度 RPC 的调用也看不到这里的任务。用户名、密码、其他会话、提权和远端调度不在这一版的范围内。
每日触发条件可以保存和读回，尚无常驻计时执行。新旧版本之间、并发创建同名任务和真实进程运行要另验，见[实测](../research/services.md)。

## 后来（2026-12-28，0610）

据微软 TASK_CREATION、IRegisteredTask::Enabled 和[同名登记实测](../research/task-store.md)，
两种位数在环境内共用一个命名互斥体，查重和写入、查空和删除分别一起做。启停在锁外读定义和改设置，
写前在锁内比对原文，变了就放锁重读。登记触发仍在放锁后做。登记格式没改，旧库和直接改注册表的程序不会等这把锁。

## 后来（2026-12-29，验收）

原来碰到带用户名、最高权限、登录或定时触发的定义就答没做，安装包登记计划任务常带这些，装到一半报错。以前虽然不会触发，登记是成功的。
现在这样的任务照样登记、列得出、读得回，写了谁、要多高的权限、每个触发器的原文都存着，只是到点、登录时不会自己跑，按需运行仍以当前用户跑。
别的用户的密码不收也不存。没做的触发器不出现在 ITriggerCollection 里，Count 只数认得全的那些。
[taskrough.c](../../tools/nt-answers/taskrough.c) 有十五题，改前十一题答 80004001。
