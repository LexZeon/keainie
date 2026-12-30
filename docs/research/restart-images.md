# 装入 DLL 后，安装器还能查到谁在用吗（B208）

微软 [RmGetList](https://learn.microsoft.com/windows/win32/api/restartmanager/nf-restartmanager-rmgetlist)
要列出正在使用登记资源的程序和服务。[Server 2025 删除卷](../../tools/nt-answers/deleting.windows-2025.txt)
第 10～13 行，只有普通数据映射时可以删掉原名，只剩 SEC_IMAGE 的区段句柄时仍答 5。
底座[已经登记映像持有者](held-image.md)，但 [0639](restart-file-users.md) 只查普通打开名和显式登记的进程。
装载者关掉文件句柄，安装器就查不到它，真要删文件却可能失败。

## 一次查询怎么做

- [ADR 0390](../adr/0390-restart-file-users.md) 用查询时的设备号和文件号，硬链接的几个名字合起来算。
  [file_users](../../base/crates/host/src/shared/opens.rs) 先查打开名和续表，再查映像。
  装载时先有打开名，登记映像后才关文件。如果倒过来查，可能在登记前查映像、关文件后查打开名，两次都查空。
- 文件记录的槽位可以复用。在表锁里查种类 9，把同一文件的持有位和对应进程槽的主人一起取出来。
  放锁后按槽号和主人去重。核对槽锁和 [RM_UNIQUE_PROCESS](https://learn.microsoft.com/windows/win32/api/restartmanager/ns-restartmanager-rm_unique_process)
  所需的进程号、创建时间，再回看主人。拿不到表锁或活槽身份对不上，返回查询失败，不交空名单。
- 不改共享表格式和库间协议。沿用 [映像区段的寿命](../../base/crates/nt/src/section.rs)，视图留着区段，映像缓存不算持有者。
  查询不会打开待查的 Windows 文件，也不关程序。改名和程序退出仍可能与查询交错，换件时仍要处理共享冲突。

## 同进程实测

[rmfiles.c](../../tools/nt-answers/rmfiles.c) 用 [自制 DLL](../../tools/nt-answers/rmimage.c)，先登记原名。
按微软 [LoadLibraryW](https://learn.microsoft.com/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryw)、
[FreeLibrary](https://learn.microsoft.com/windows/win32/api/libloaderapi/nf-libloaderapi-freelibrary) 经硬链接装两次、分两次卸载。
另用 [CreateFileMappingW](https://learn.microsoft.com/windows/win32/api/memoryapi/nf-memoryapi-createfilemappingw)
和 MapViewOfFile 分开问只留区段、只留视图。每次先问表长，再给两项，看实际列出几人、进程号和起时是否相符。

从 9344f5abd 的宿主开始，配本地 rt，客体测试临时把卷缓存、建卷时间和字体目录限定在工作树内，已还原。
x86_64 和 i686 原有文件题都过。首轮前后对照各 11 行映像题，两种位数都只改了下表中从 0 到 1 的四行。
数字是完整查询的 count。后加三行只跑新版。这里列的是底座回归，删除卷没有问过 Restart Manager。

| 时点 | 改前 | 改后 |
| --- | ---: | ---: |
| 未装入、完全卸载、撤映像视图后 | 0 | 0 |
| loaded、retained，装两次和卸掉一次 | 0 | 1 |
| both，另开普通句柄 | 1 | 1 |
| image-section、image-view，只留映像区段或视图 | 0 | 1 |
| 普通数据映射的区段、视图和撤掉后 | 0 | 0 |
| 直接装入原名、单独登记主程序 | — | 1 |
| 卸载直接装入的 DLL | — | 0 |

~~~text
loaded short=0 need=0 count=0 reason=0 full=0 need=0 count=0 reason=0
loaded short=234 need=1 count=0 reason=16 full=0 need=1 count=1 reason=16 pid=1 start=1 name=1 type=0 status=1 restart=0
unloaded short=0 need=0 count=0 reason=0 full=0 need=0 count=0 reason=0
~~~

共享表单测用不同的打开分别持有槽锁，核对打开名交给映像、同号异卷、同卷换号、起时不符、主人为零、槽锁放开和复用。
另把同一份映像记到第 0、1、511 槽，核对三人都在候选里。前两项新测试改前都得到 Some([])，改后通过。
两种 Mac 架构各过 opens、image_use、restart_file_users 共 31 项，NT 的 image 和 section 共 9 项。
默认忽略的三项中，image_record_exhaustion 用独立空家再跑，各过一次。未跑两项手动计时。
宿主两个目标全目标 Clippy 禁警告、两工作区格式、脚本语法和 ShellCheck 通过。

## 外验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没有测真父子和实际升级。
只剩普通数据映射、不可执行映像、Mac 原生程序的占用不在这次范围。旧版宿主不登记映像时仍可能漏报。
[真机题](questions-for-windows.md#self-c-037b208)另问按名与硬链接、区段与视图的取舍。

在有本地 rt 和两套 MinGW 的独立验收树根运行，先确认同一环境没有旧版在跑。
第一组同进程，第二组另由子进程加载，查 loaded-child 的 pid 与 start 都是 1，退出后查 unloaded-child 为空。
以下组合命令只检查语法和 ShellCheck。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/rmimages.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
bash base/tests/installs.sh --rmfiles
bash base/tests/installs.sh --rm-pair
)
~~~
