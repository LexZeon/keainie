# 服务与计划任务（B207）

## 改之前，哪些还答没做

按目录里的 Wine 源码和 [service.c 的真机答案](../../tools/nt-answers/service/windows-2025.tsv)清点。

- services.exe 的 ChangeServiceConfig2W 收到失败动作只记日志，标志不认，sechost 的 QueryServiceConfig2W 不认这两级。服务退出只报停。
- 延迟启动已有登记、回读和计时器。改配置没检查写盘结果。服务名依赖已分开存，改别的项会误清空，查询给空值，启动和停止都没看它。EnumDependentServicesW 是空桩。
- QueryServiceStatusEx 已能查进程号、状态和短缓冲。停着时进程号应为零。ControlService 已分派暂停、继续、询问和 128～255，拒绝未接受的控制时没回填状态，网络绑定判断会落进硬件变更。ControlServiceEx、部分通知和安全描述符另有空桩。
- taskschd 的 Connect 依赖 Schedule 和本地 RPC。登记、查找、列举和删除已发 RPC，但动作和触发器创建后集合没留，读写 XML 都是桩。已登记任务的 Enabled 写入只报成功，Run、RunEx、枚举器、结果和时间查询没做。schedsvc 的运行和计时也没做。

## 这轮的边界

- 微软 [ChangeServiceConfig2W](https://learn.microsoft.com/windows/win32/api/winsvc/nf-winsvc-changeserviceconfig2w)、
  [SERVICE_FAILURE_ACTIONS](https://learn.microsoft.com/windows/win32/api/winsvc/ns-winsvc-service_failure_actionsw)、
  [失败标志](https://learn.microsoft.com/windows/win32/api/winsvc/ns-winsvc-service_failure_actions_flag) 和
  [QueryServiceConfig2W](https://learn.microsoft.com/windows/win32/api/winsvc/nf-winsvc-queryserviceconfig2w)。
  0606 两端用同一份无指针的动作表，服务键中自用值 KeainieRecovery 保存它。服务管理器重开时才启用新设的非崩溃失败标志。
  收到异常退出或符合条件的停止报告后，按复位期和次数选择不做、重新启动服务或运行命令，排到原有完成端口线程。
  同名服务删了重建，旧动作不交给新服务。整机重启动作拒绝，不向 Mac 请求重启。
- 微软 [CreateServiceW](https://learn.microsoft.com/windows/win32/api/winsvc/nf-winsvc-createservicew)、
  [ChangeServiceConfigW](https://learn.microsoft.com/windows/win32/api/winsvc/nf-winsvc-changeserviceconfigw)、
  [延迟自启](https://learn.microsoft.com/windows/win32/api/winsvc/ns-winsvc-service_delayed_auto_start_info)。
  按服务名排依赖顺序，等待前置服务报运行中，已启动的跳过。改别的项时保留依赖，查配置还原多串。
  组依赖只存取，尚不按组找可启动的成员，当时还不能枚举依赖。后续 [0787](service-dependents.md) 接上按服务名列直接依赖。
- 微软 [ControlService](https://learn.microsoft.com/windows/win32/api/winsvc/nf-winsvc-controlservice)、
  [QueryServiceStatusEx](https://learn.microsoft.com/windows/win32/api/winsvc/nf-winsvc-queryservicestatusex) 和
  [32 位真机答卷](../../tools/nt-answers/service32/windows-2025.tsv)。
  活动依赖项拦停止，未接受的控制带回当前状态，重复控制不强杀进程。停着不报进程号。系统独占的控制码仍不能手发。
- 0607 见 [ADR 0368](../adr/0368-local-tasks.md)。微软 [Task Scheduler Schema](https://learn.microsoft.com/windows/win32/taskschd/task-scheduler-schema)、
  [RegisterTaskDefinition](https://learn.microsoft.com/windows/win32/api/taskschd/nf-taskschd-itaskfolder-registertaskdefinition)、
  [Run](https://learn.microsoft.com/windows/win32/api/taskschd/nf-taskschd-iregisteredtask-run)、
  [GetTasks](https://learn.microsoft.com/windows/win32/api/taskschd/nf-taskschd-itaskfolder-gettasks)。
  接本地 COM 早绑定接口，按名字或序号查询、隐藏过滤、IEnumVARIANT、启停和删除。只执行单个 Exec，支持空参数 Run 和默认参数 RunEx。
  不支持多动作串行执行、调度历史、运行实例管理、脚本迟绑定、登录触发和每日计时。注册对象的状态只分禁用和就绪，运行实例单独查进程。
  XML 只保留已实现的字段。尚未验证并发登记、跨进程重开和服务与任务在同一环境下的退出次序。

## 实测

改前 x86_64 的 `Task/ITriggerCollection_get_Count(triggers, &n) 80004001`。改后在本目录的 Wine 构建树用 make -j3 编 services.exe（64 位）、sechost.dll 和 taskschd.dll（各两位数），换进 rt。
按补丁在改前副本上回放，两个补丁各 5 个文件逐字节相同。没有从干净的上游树整编。

在根目录跑 `bash base/tests/services.sh`。每份题各用新环境，结束删除。
[同进程服务题](../../base/tests/services-unit.py)抽取补丁里的函数，用固定宽配置测 ANSI 转换，独立测依赖排队、状态、控制码、恢复配置及动作入队。
[计划任务题](../../tools/nt-answers/tasklocal.c)经 CoCreateInstance，local 模式跳过启动子进程。

| 题 | x86_64 | i686 |
| --- | --- | --- |
| Config/ansi（含两个依赖名和一个组名），短缓冲用例数 | 94，94 | 66，66 |
| Order/diamond，环，缺项 | DBCA，1059，1075 | DBCA，1059，1075 |
| Status/stopped，paused，自定义码个数 | 0，23，128 | 0，23，128 |
| Recovery/wide，ansi，拒绝截短记录数 | 90，77，66 | 70，57，66 |
| Recovery/flag，queue，clear | 1，2，1 | 1，2，1 |
| Task/list，daily，enabled | 1，3，0 | 1，3，0 |
| Task/enum 克隆与转义参数，hidden，after | 1 和 1，0/1，0 | 1 和 1，0/1，0 |

沙盒报 `别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`。
外验跑 `bash base/tests/services.sh --process`。任务题需出现 Task/run 和 Task/registration 各 1。
[服务题](../../tools/nt-answers/svcconfig.c)需见 Svc/dependent 1051、Svc/restart 1、Svc/stopped pid=0。
该题只测延迟标志存取，等待到点启动、恢复命令执行和跨服务管理器重开另验。已有 service.c 按两种位数对真机答卷，另见[问题](questions-for-windows.md#servicesb207)。

## 依赖随 Windows 自带的服务（2026-12-29 验收）

第三方服务常写着依赖 RpcSs、Tcpip、Afd、Dnscache。这些在 Windows 上总能起来，底座由 Mac 或别的部件顶着，环境里一个都没登记。
补上依赖检查以后，这样的服务全都答 1075，以前不看依赖反而起得来。现在随 Windows 自带的一份名单当作已经在运行；
程序自己登记了同名的照登记走，名单外的缺项仍答 1075。名单照微软公开的系统服务说明列，不含 IIS、MSMQ 这类要另装的。
[svcrough.c](../../tools/nt-answers/svcrough.c) 真登记、真开，改前 rpcss、tcpip_afd、network、sound 四题都是 start=1075，改后都在运行，missing 仍 1075。
