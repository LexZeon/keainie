# 停服务前列出依赖项（B207，2026-12-29）

微软 [EnumDependentServicesW](https://learn.microsoft.com/windows/win32/api/winsvc/nf-winsvc-enumdependentservicesw)、
[EnumDependentServicesA](https://learn.microsoft.com/windows/win32/api/winsvc/nf-winsvc-enumdependentservicesa) 和
[Stopping a Service](https://learn.microsoft.com/windows/win32/services/stopping-a-service) 说明了为什么要先查。
安装器要停一项服务时，仍有活动服务依赖它，ControlService 会拒绝。安装器需要依次找出该先停的服务。

旧清单（用 `tools/wine-checks/stubs.py` 生成）第 82、83、1971 行是 advapi32 的 A、W 和 sechost 的 W，W 是同一个实现。
[0606](services.md) 已经检查拒停，两个枚举入口却都直接答成功、零项。[gap](gap.md) 的 service.c 两卷在沙盒中未跑，
按底估差 11、13 行，原卷没问依赖枚举。这次没有改原题或抬底。

## 0787 做了什么

- [补丁](../../base/wine-patches/0787-service-dependents.patch)沿用 Wine 的 svcctl.idl 第 13 个接口号。服务管理器先验
  SERVICE_ENUMERATE_DEPENDENTS。按 [CreateServiceW](https://learn.microsoft.com/windows/win32/api/winsvc/nf-winsvc-createservicew)
  区分组名和服务名，枚举和拒停共用按服务名逐项比较的函数。名字不分大小写，重复登记的名字只算一项。
- 只列直接写了这项服务名的记录。若 B 和 C 都依赖 A，C 还依赖 B，查 A 应先列 C 再列 B。
  在服务库锁内用显式栈排逆序，退栈时按活动、停止或全部筛选。沿用 EnumServicesStatus 的状态分类和服务库的显示名。
  锁内只构造快照，不发控制、不等进程。直接项很多时排序可能要两两比较。
- RPC 用现有的两个 32 位偏移和 SERVICE_STATUS，后接宽字符串。回传前清零未用部分。
  客户端校验每个偏移和终止符，按本机指针宽度重算。A 版从 W 版取整批，按
  [WideCharToMultiByte](https://learn.microsoft.com/windows/win32/api/stringapiset/nf-stringapiset-widechartomultibyte) 算当前代码页字节数。
  内部先取 4096 字节，不够再取，上限 128 KiB，给 64 KiB 的 ANSI 结果留出宽名空间。两次查询之间登记可能变，最终只用同一批数据。
- 目前不足时答 ERROR_MORE_DATA 和整批所需字节。未扩展组和间接依赖。能装下一部分时是否填部分项、无先后关系时的次序、默认显示名和失败时改哪些输出，等[第 77 题](questions-for-windows.md#self-c-024b207)。内部上限以外的大小不保证能换算成调用方的长度。

## 同进程实测

在改前和换过五个产物的 rt 中，用空服务句柄、SERVICE_STATE_ALL、零缓冲，先把计数设成 42。
两种位数实调导出入口，改前后各摘一组。这里的计数只记录观察值。

~~~text
W/null ok=1 error=0 count=0
A/null ok=1 error=0 count=0
W/null ok=0 error=6 count=42
A/null ok=0 error=6 count=42
~~~

[服务题](../../base/tests/service-dependents.py)从本地打过补丁的 Wine 源码取管理器、权限检查和客户端函数，
在一个进程内直接把宽版请求交给管理器，跳过 RPC 传输和异常映射。逐字节给到刚好装下，核对显示名、名字、状态、检查点和尾后哨兵。
逐字节截短内部答复，另把末项偏移指回表内。128 项都依赖根，除第一项外又各依赖上一项，逐项核对倒序。下表先 64 位后 32 位。

~~~text
Depend/wide order=CB short=114
Depend/ansi order=CB short=105
Depend/active=6 inactive=B empty=0 denied=5
Depend/truncated=90 cycle=1059 changed=0
Depend/chain=128 bytes=9728
Depend/wide order=CB short=90
Depend/ansi order=CB short=81
Depend/active=6 inactive=B empty=0 denied=5
Depend/truncated=90 cycle=1059 changed=0
Depend/chain=128 bytes=8192
~~~

在改前副本上用 patch -F0 回放 0787，三个文件和编译用的逐字相同。make -j3 编 64 位 services.exe 和两种位数的 sechost、advapi32。
[默认脚本](../../base/tests/services.sh)退出 0。两种位数都见到 `Order/diamond=DBCA cycle=1059 missing=1075`、
`Recovery/flag=1 queue=2 clear=1`、Task/after 为 0、三组 Pair 各 bad=0/12。
根和 base 格式、双架构全目标 Clippy 禁警告均过，base-host 的 services::tests 每架构 4 项通过。

## 沙盒外复跑

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未试跨进程。
在有配套 night-tools、wine 和 rt 的独立验收副本根跑，target-cx 从空目录开始，留足测试家的空间。
下面重打整套补丁和跨进程部分只验脚本语法。dll.sh 只换库，管理器也要重编并换入。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME
KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/enum.XXXXXX")
trap 'rmdir "$KEAINIE_HOME"' EXIT
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
bash night-tools/dll.sh sechost advapi32
make -C wine/build -j3 programs/services/x86_64-windows/services.exe
f=rt/lib/wine/x86_64-windows/services.exe
x86_64-w64-mingw32-strip --strip-debug -o "$f.new" wine/build/programs/services/x86_64-windows/services.exe
mv "$f.new" "$f"
bash base/tests/services.sh
bash base/tests/services.sh --process
~~~

[svcconfig.c](../../tools/nt-answers/svcconfig.c) 要看到 Svc/enum 的 state 依次为 1、4、1，Svc/dependent 为 1051。
[svcenum.c](../../tools/nt-answers/svcenum.c) 只观察四项禁用服务，不启动它们。两份均已用两种位数加 -Werror 编过。
比较 Windows 原始输出后再定间接项和短答细节。
