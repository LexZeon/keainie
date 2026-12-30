# 安装途中换了文件，撤销时怎么办（B208）

微软 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation) 说安装时记录做过的改动，
失败就倒过来撤销。[M10 keep 第一段](../../tools/milestones/install/keep.windows-2025.txt)里，取消以后用户原来的文件、ini 和登记项都还在。
[0793](msi-backup.md) 核对了安装器留在 Config.Msi 的备份。安装目录的另一头还按路径撤销。
如果安装到一半有人移走新版，在原处放上自己的稿，安装器会把新稿当成安装包的文件，删掉它或者用旧稿覆盖它。
如果换入的是另一个文件的硬链接，解除只读和写回 ini 还会影响另一个名字。

## 认哪一份

[0796](../../base/wine-patches/0796-msi-target.patch) 在 msi.dll 的日志里把安装目标和留底分开记。
以下是底座保护用户文件的做法。真机在安装途中遇到换名的取舍，[另列问题](questions-for-windows.md#self-c-035b208)。

- 据微软 [FILE_ID_INFO](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_id_info) 和
  [FileByHandle/ex_id](../adr/0294-file-information-by-handle.md)，比卷号和文件号。
  同一路径先卸后装时，写入记在最近一笔，撤销从后往前认。
- 据 [CopyProgressRoutine](https://learn.microsoft.com/windows/win32/api/winbase/nc-winbase-lpprogress_routine)
  和 [CreateFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew)，普通复制取首次进度的写句柄，解包取创建句柄。
  已有 ini 在复制留底前记原件，连续写之前核对。新建 ini、快捷方式和移动后的目标只能在操作完成后立即打开核对。
- 据 [SetFileInformationByHandle](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfileinformationbyhandle)
  和[真机 dispose_ex_ignore_readonly](../adr/0249-dispose-on-close.md)，撤销新建、改属性都用核过的句柄，只删这个名字。
  [MoveFiles](https://learn.microsoft.com/windows/win32/msi/movefiles-action) 移走的文件按句柄改回去，原处已有文件就停，不覆盖。
- 留底还原前再核对目标。原处空着就不许覆盖。原地写回 ini 时两头都不共享删除。
  目标换人、查不清或身份没记下来而原处有文件，就留下两份，继续撤销其他改动。
  还原失败后登记延后换件前也核对。正常提交只收自己的留底。

## 怎样复测

[题目](../../tools/nt-answers/msitarget.c)复用 M10 自制包，添加 MoveFile 表和 MoveFiles 动作。
[脚本](../../base/tests/installs.sh)每次建一个有标记的新 C 盘。收到安装进度且读到新版 ini 才换掉文件。
targets 从低位到高位是覆盖的 a.txt、新建的 d.txt、已有的 solo.ini、新建的 two.ini，f 表示四处都符合预期。
saved 查移走的四份新版，guest 查另一名的正文和只读位，other 查未换的 b.txt，move 查移动前后两头。
backups 核对冲突时留底的数量和三份原文，正常撤销和提交时查目录已空。pending=2 表示登记项中没有延后换名值。

- links 换入同一只读文件的硬链接，连 MoveFiles 移到的 out.txt 也移走换成链接，然后取消。
- plain 换入独立文件，同时在 MoveFiles 腾出的 in.txt 另存文件，再取消。
- missing 移走四份新版，原名留空，MoveFiles 的两头没有干预。取消后旧文件回位，新建项不补建。
- commit 和 links 换法相同，正常提交，检查移走的新版和占名文件还在。

## 实测

从 08311352e 的本地 Wine 树开始。用 patch -F0 在副本重放 0796，action.c、files.c、journal.c 和 msipriv.h 逐字节相同。
用 make -j 3 编两种位数的 msi.dll，去调试信息换进 rt。前后对照恢复前三份旧源码重编旧库，头文件多两条声明。
每次只起一个无头、单显示器的底座，跑客体时临时把宿主卷缓存、卷时间和字体目录限在树内，验证后恢复源码。
两种位数的调用者各装同一个 x64 包。以下先列旧库，再列新库，两种位数的输出一致。

~~~text
links code=1602 moved=1 saved=1 targets=0 guest=0 other=1 move=0
backups=0 pending=2
plain code=1602 moved=1 saved=1 targets=0 guest=1 other=1 move=0
backups=0 pending=2

links code=1602 moved=1 saved=1 targets=f guest=1 other=1 move=1
backups=1 pending=2
plain code=1602 moved=1 saved=1 targets=f guest=1 other=1 move=1
backups=1 pending=2
missing code=1602 moved=1 saved=1 targets=f guest=1 other=1 move=1
backups=1 pending=2
commit code=0 moved=1 saved=1 targets=f guest=1 other=1 move=1
backups=1 pending=2
~~~

旧库 missing、commit 也通过。新库两边另各过 0793 留底换名的取消、提交、留空三组。
原卷各答 M10 expected 208 行相同、M10 fixed 25 行相同，Transitive 条件变体各 20 行相同。

## 边界和外验

不追踪移到别处的新版。冲突时旧稿还在 Config.Msi 的 .rbf 文件里，原名处留后来存入的文件，没有自动合并和找回入口。
[0797](msi-ini.md) 补了 ini 写好后的原地改写。普通文件原地改写、文件号复用、按名登记前换人、还原前最后一次核对到改名或复制之间的 Mac 换件，以及登记重启后才换人，仍可能误认。
MoveFiles 按句柄改不回时保留现状，不再退回按名字强行复制。没有单独测解包、快捷方式、跨卷和断电。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验同进程。真 Windows 题两种位数已编，尚未问。

在有配套原始 Wine 树、rt 和 night-tools 的独立集成树根复测全串补丁和沙盒外安装。组合脚本仅检查语法和 ShellCheck。
真机另照[问题单](questions-for-windows.md#self-c-035b208)在一次性快照上问。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/msi-backup.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
bash night-tools/dll.sh msi
(cd base && cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host)
bash base/tests/installs.sh --target
bash base/tests/installs.sh --backup
bash base/tests/installs.sh --keep
bash base/tests/installs.sh --conditions
~~~
