# 安装器查文件占用者（B208）

微软 [RmStartSession](https://learn.microsoft.com/windows/win32/api/restartmanager/nf-restartmanager-rmstartsession)、
[RmRegisterResources](https://learn.microsoft.com/windows/win32/api/restartmanager/nf-restartmanager-rmregisterresources) 和
[RmGetList](https://learn.microsoft.com/windows/win32/api/restartmanager/nf-restartmanager-rmgetlist) 把登记资源和查当前使用者分成两步。
[安装调查](installs.md)发现后一步原来总说不需要表。[rmfiles.c](../../tools/nt-answers/rmfiles.c) 先关掉新文件，登记两次，再分别经硬链接和原名独占打开。
程序第一次只问几项，第二次给两个位置。pid 和 start 分别表示进程号和起时是否和 GetProcessTimes 取得的身份相符。

## 改前和改后

同一台 Mac、本地 rt，两种位数改前都答以下三行。reason 的 99 是调用方留下的数。

~~~text
sessions separate=0 keys=0
open short=0 need=0 count=0 reason=99 full=0 need=0 count=0 reason=99
explicit short=0 need=0 count=0 reason=99 full=0 need=0 count=0 reason=99
~~~

按 [ADR 0390](../adr/0390-restart-file-users.md)，[0639](../../base/wine-patches/0639-restart-file-users.patch) 取打开名表的主人，
复用已有的设备号、文件号、槽锁和起时。查名字时不去试开一个 Windows 文件。WOW64 不改记录宽度。
以下为定稿输出节选。18 行同进程结果两种位数相同，额外的并发题另计。只作底座回归，没当作 Windows 答卷。

~~~text
sessions separate=1 keys=1
open short=234 need=1 count=0 reason=16 full=0 need=1 count=1 reason=16 pid=1 start=1 name=1 type=0 status=1 restart=0
duplicate short=234 need=1 count=0 reason=16 full=0 need=1 count=1 reason=16 pid=1 start=1 name=1 type=0 status=1 restart=0
released short=0 need=0 count=0 reason=0 full=0 need=0 count=0 reason=0
wrongtime short=0 need=0 count=0 reason=0 full=0 need=0 count=0 reason=0
combined short=234 need=1 count=0 reason=16 full=0 need=1 count=1 reason=16 pid=1 start=1 name=1 type=0 status=1 restart=0
directory short=5 need=99 count=0 reason=99 full=5 need=99 count=2 reason=99
~~~

- [RM_UNIQUE_PROCESS](https://learn.microsoft.com/windows/win32/api/restartmanager/ns-restartmanager-rm_unique_process) 要两项身份同时相符。故意把起时的最低位取反，名单里没有这个进程。
  恢复起时，再经文件和进程两条路登记同一个人，只出一条。另一会话仍为空。解除最后一个复制句柄后，文件不再报占用。
- [RM_REBOOT_REASON](https://learn.microsoft.com/windows/win32/api/restartmanager/ne-restartmanager-rm_reboot_reason) 的 16 表示发起程序自己在名单里。
  未分类的程序给 RmUnknownApp，名称用映像末段。只有本进程能查补丁 0633 的重启登记。没有做实际重启。
- 加 KEAINIE_RM_TEST 时两条线程做 32 回。一边查同一进程的 32 路文件登记和一份进程登记，另一边结束后立即起空会话。
  64 位 `reuse old=32 ended=0`，32 位 `reuse old=31 ended=1`。读到原名单或报句柄失效，没有成功读到空名单。调度不固定。
- 双架构宿主各过 33 项，另跳过手动计时，NT 各过 8 项。两映射核对普通项、续表、同号异卷、起时不符、旧版漏记、槽锁放开和复用。
  两工作区 fmt、双架构全目标 Clippy 禁警告、ShellCheck 通过。用本树 wine/src 改前两文件回放 0639，和实编文件逐字节相同。
  以 make -j3 编 rstrtmgr 两种位数和 x86_64 的 wow64.dll，去调试信息换进 rt。未重放整串补丁。
- installs.sh --quick 两种位数都答 `M10 scopes 76 行相同`，两次开门都读到 new，AppxFactory 缺 appxpackaging.h 跳过。
  小题两种位数各 deleting 18/18、firmware 27/27、linkroot 139/139、rename 95/95。

## 还不确定的

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没跑真实父子程序。
未测外盘、真实安装器、系统目录重定向和 Windows 上[新题](questions-for-windows.md#self-c-026b208)的逐项结果。
一份打开名也不剩的映像后来[按原文件号补上](restart-images.md)。仅有普通数据映射的进程和 Mac 原生程序仍不在这张表里。服务名登记答不支持。
会话上限只在发起进程内计，不能从别的进程加入，没实现窗口分类、按服务名查和实际关停恢复。
不能用空名单保证覆盖一定成功。

## 沙盒外复测

在带配套 rt、wine 和 night-tools 的独立验收树根重放补丁，增加 pair。子进程独占，父进程列举，子进程收到事件后自己退出。
child 行应当对上子进程的进程号和起时，gone 行应当恢复为空。脚本的组合命令只检查语法。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/rmfiles.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir -p "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
bash night-tools/dll.sh rstrtmgr wow64
(cd base && cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host)
bash base/tests/installs.sh --rmfiles
bash base/tests/installs.sh --rm-pair
bash base/tests/installs.sh --quick
~~~
