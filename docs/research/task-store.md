# 两个线程同时写计划任务（B207）

2026-12-28。微软 [TASK_CREATION](https://learn.microsoft.com/windows/win32/api/taskschd/ne-taskschd-task_creation) 区分创建和更新。
[IRegisteredTask::Enabled](https://learn.microsoft.com/windows/win32/api/taskschd/nf-taskschd-iregisteredtask-put_enabled) 改启停，
[ITaskFolder::DeleteFolder](https://learn.microsoft.com/windows/win32/api/taskschd/nf-taskschd-itaskfolder-deletefolder) 删文件夹。
按 [ADR 0368](../adr/0368-local-tasks.md)，底座把每个任务的 XML 存成一个值。前一轮[服务题](services.md)只测过先后写。
这次复查 0607，按这份存法核对已经答成功的写入有没有消失。没拿到真 Windows 的[并发答卷](questions-for-windows.md#self-c-009b207)。

## 三次写丢在哪里

[taskrace.c](../../tools/nt-answers/taskrace.c) 通过 COM 进入 taskschd。两个线程在同一多线程单元中，每轮新建一个目录，
同时动里头的 One，等两边都返回再用 GetTask 重新读 XML。首个动作的参数是 first，另一份轮换 other、longer、new。
下表为定稿每组跑 12 轮，记录错了几轮。两次都用本目录的 Wine 树重编两种位数，第二次从 0610 回放件编。
并发次序不固定，不能拿比例估算用户遇到的概率。

| 题 | 要核对的结果 | x86_64 改前 → 改后 | i686 改前 → 改后 |
|---|---|---|---|
| 0 同名创建 | 仅一边成功，读回成功的那一份 | 2 → 0 | 11 → 0 |
| 1 更新动作、禁用 | 两边都成功，读回新动作。最后是否启用取决于次序 | 10 → 0 | 3 → 0 |
| 2 创建、删空目录 | 仅一边成功。创建成功要读得回，删除成功要读不到 | 0 → 0 | 0 → 0 |

改前 x86_64 首轮。saved 为 1 读到 first，2 读到另一份，0 没读到这两份中的任一份。

~~~text
Pair/0.0	main=00000000 other=00000000 read=00000000 saved=2
Pair/1.0	main=00000000 other=00000000 read=00000000 saved=1
Pair/2.0	main=80070003 other=00000000 read=80070003 saved=0
~~~

- 原来先查有没有再写，两个创建都能看到空位，都答成功，后写的盖掉前一份。
- 禁用先取旧定义，在内存里改开关，再写回整份。这期间别人已换了动作，禁用却把旧动作也写了回来。两份同样长也会错。
- 普通轮次里删空目录先做完了。另在两版的 task_delete 查空并关闭子键后、删键前临时加一行
  `if (!err && !values && !children) Sleep(25);`，参数固定为 first 和 other。
  改前两种位数各 12/12 轮答 `main=00000000 other=00000000 read=80070003 saved=0`，创建和删目录都成功，任务消失。
  改后同一停点各 0/12 错。停点未放进补丁。

## 怎么写

[0610](../../base/wine-patches/0610-taskschd-store.patch) 按微软
[CreateMutexW](https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-createmutexw)、
[WaitForSingleObject](https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-waitforsingleobject)
用环境内同名的互斥体串行写任务库。拿到后才开父键，查重和写值、查空和删键各一次做完。建目录、删任务也守同一把锁。
前一个持有者退出也重新开键。等五秒仍拿不到就报超时，不在没拿到时继续写。

启停保留读出的原文，锁外解析 XML、改设置和生成新 XML。锁内核对当前值的类型、长度和所有字节。
已删就报错，不重建。内容有变就放锁重读，最多试四次，仍冲突就报重试。登记触发和 COM 调用都在锁外。
五秒和四次是底座给等待和重做设的上限。没有改变任务格式，没有给列举加快照保证。旧版或直接改注册表的程序不参与互斥。

## 验证范围

在本地已带 0607 的三份文件上用 `patch -F0 -p1` 回放 0610，和改后逐字节相同。另在副本上倒序撤下 0610、0607，再正序回放，五份文件都一致。用 make -j3 编 taskschd.dll，去调试信息换进 rt。
[services.sh](../../base/tests/services.sh) 的同进程题两种位数都过，另一次定稿对照也过。摘脚本里的 x86_64 输出。

~~~text
Order/diamond=DBCA cycle=1059 missing=1075
Task/disabled	1 state=1
Task/hidden	0/1
Task/after	0
Pair/0.0	main=00000000 other=800700b7 read=00000000 saved=2
Pair/0	bad=0/12
Pair/1.0	main=00000000 other=00000000 read=00000000 saved=2
Pair/1	bad=0/12
Pair/2.0	main=80070003 other=00000000 read=80070003 saved=0
Pair/2	bad=0/12
~~~

沙盒报 `底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`。
只验了单进程双线程。跑题时暂将卷和字体探测限在工作树内，HOME 指到测试目录，之后还原代码、重编宿主。
没有跑真实任务动作，没验两进程同时登记、不同位数混用、持有者强退或 Windows 的具体错误码。

## 沙盒外复测

在配备 night-tools、Wine 构建树、rt 和两种 MinGW 的验收副本根目录运行。
dll.sh 会重新准备源码、按号打补丁、换入 rt。第一遍按正常卷和字体验同进程三组各 0/12 错，
第二遍验原有的服务进程、任务运行和登记触发。两进程同时写同名任务仍须另验。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/task-store.XXXXXX")
trap 'rm -rf "$work"' EXIT
export KEAINIE_HOME="$work" TMPDIR="$work"
bash night-tools/dll.sh taskschd
(cd base && cargo build --locked -j 3 -p base-host --target x86_64-apple-darwin)
bash base/tests/services.sh
bash base/tests/services.sh --process
~~~

## 登记到还没有的文件夹（2026-12-29 验收）

schtasks /tn 和 RegisterTask 都收「文件夹\任务名」，文件夹还没有时一起建好（Wine 自带的 schtasks 测试在真 Windows 上就是这么答的）。
0607 起登记时只找不建，答 80070003，安装包放进自己公司文件夹的任务全登记不上。现在登记这一路会建，查询、删除、只更新仍不建。
[taskrough.c](../../tools/nt-answers/taskrough.c) 的 folder、folder_deep 改前 hr=80070003，改后成功、读得回、删得掉。
并发题的第 2 组跟着改：空目录先被删掉时，登记会重新建好，所以登记总该成功、读得回，删目录成不成都行。
