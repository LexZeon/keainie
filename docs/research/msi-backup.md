# 安装器怎样认出自己留的旧文件（B137⑥、B208）

微软 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation)
说明安装器会为删除的文件留副本，失败时恢复，安装成功后清掉副本。
[Windows Server 2025 的 keep 第一段](../../tools/milestones/install/keep.windows-2025.txt#L1)中，
用户已经有 a.txt、b.txt 和两份 ini。等包写完再取消，答 1602，四份都回到安装前的内容。

[0019](../../base/wine-patches/0019-msi-install-for-everyone-and-repair.patch) 在 C 盘 Config.Msi 里留底，
普通文件先移走，准备在原处改写的 ini 则复制一份。两种都只记了留底的名字。
如果把留底移开，在原处给另一份只读文件添一个硬链接，撤销时安装器会把那份文件当作用户的原稿。
正常提交时它会解除只读再删掉占名的链接，连另一个名字的只读位也变了。

## 核对留底

[0793](../../base/wine-patches/0793-msi-backup.patch) 改 msi.dll 的 journal.c。

- 据 [FILE_ID_INFO](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_id_info) 和
  [FileByHandle/ex_id](../adr/0294-file-information-by-handle.md)，同卷改名前记卷号和文件号，
  用 FILE_FLAG_OPEN_REPARSE_POINT 认链接本身。跨盘移动和复制用
  [CopyProgressRoutine](https://learn.microsoft.com/windows/win32/api/winbase/nc-winbase-lpprogress_routine)
  给的写入句柄记目标号。留底后立即核一次，使用前再核。
- 移动前先留够记录和名字的空间。改名不覆盖，复制只新建。重名换号，失败只清理从写句柄取到号、再开仍相符的残稿。
  查属性失败时只把缺文件和缺路径记作新建，避免撤销时把查不到的旧件当新件删。
- 据 [SetFileInformationByHandle](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfileinformationbyhandle)
  和[真机第 64 类](../adr/0249-dispose-on-close.md)，改名还原和删除各用核过的同一把句柄。
  清理时只对这个名字忽略只读。原地改的 ini 先复制写回，保留已有链接。跨卷或改不了名时也走复制，
  复制期间留着不共享写入和删除的读句柄。给下次启动登记换件或删除前也核对。
- 留底缺失、身份变了或查不清就跳过，继续处理其余记录。被移到别处的旧文件不会自动找回，
  对应位置可能仍是安装包的新内容。这是底座处理自己临时文件的选择。没有在 Windows 上换动系统安装器的临时文件。

## 怎样验证

[底座回归](../../base/tests/msi-backup.c) 复用 [M10 自制包](../../tools/milestones/install/keep.c)。
[脚本](../../base/tests/installs.sh)为每一组另建带标记的空 C 盘。看到 solo.ini 已有新版才移走 a.txt 和 solo.ini 两份留底。
cancel 和 commit 换入只读文件的硬链接，分别取消和完成安装。missing 只移走就取消。
saved 查移走的原稿，slots 查两个旧名字，guest 查占名文件的原名和只读位，targets 查两个安装目标，other 查 b.txt。
另查 b.txt 的另一个名字、two.ini 和剩下的留底数。提交前特意从另一个名字把 b.txt 旧稿设成只读。

从 b0d45a6ec 的工作树开始。初编 base-host x86_64 用 14.20 秒。
对本地已打过前序补丁的 wine/src 单独回放 0793，patch -F0 和 cmp 通过。用 make -j 3 编 msi.dll 两种位数，去调试信息换进 rt。
跑客体时临时把宿主卷缓存、卷时间和字体目录限于本工作树，宿主源码已还原。调用者和 msi.dll 各测 64 位和 32 位，包本身是 x64。
旧库和新库两种位数各得到以下输出。后三项是复现后加的检查，旧库首轮没有问。

~~~text
cancel code=1602 moved=1 saved=1 slots=0 guest=0 targets=0 other=1
commit code=0 moved=1 saved=1 slots=0 guest=0 targets=1 other=1
missing code=1602 moved=1 saved=1 slots=1 guest=1 targets=1 other=1

cancel code=1602 moved=1 saved=1 slots=1 guest=1 targets=1 other=1 linked=1 ini=1 clean=1
commit code=0 moved=1 saved=1 slots=1 guest=1 targets=1 other=1 linked=1 ini=1 clean=1
missing code=1602 moved=1 saved=1 slots=1 guest=1 targets=1 other=1 linked=1 ini=1 clean=1
~~~

[安装回归](../../base/tests/installs.sh)的 --keep 两种位数各对上原卷 208 行，包括升级、卸载和修复途中取消。
--conditions 的原卷和变体分别各对上 25、20 行。
另编 [msialias.c](../../tools/nt-answers/msialias.c)，只从 b.txt 的另一名设只读。以下是两种位数在底座上各自的输出。
取消时两名都回到原文件，未保留中途设置的只读位。提交时 b.txt 是新文件，另一名仍指向只读旧件。

~~~text
cancel code=1602 marked=1 error=0 original=1 alias=1
  原名：「user b」
  另一名：「user b」
commit code=0 marked=1 error=0 original=0 alias=1
  原名：「package 1」
  另一名：「user b」 只读
卸：答 0
~~~

## 还要验什么

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验同进程。
没有在真 Windows 上跑[硬链接补题](questions-for-windows.md#self-c-032b137⑥)。没有测真实跨卷、跨进程、断电和重开后才执行的换件。
同一文件被原地改写、文件号复用以及登记延后处理以后再换名，单靠登记时的身份不能判断。
复制写回时的共享限制也拦不住 Mac 程序在最后核对后换名。普通安装目标被换走、只按路径记下的新建项和多包事务不在本轮内。

在有 rt、wine、night-tools 的独立集成树根跑。下面的组合命令只检查语法和 ShellCheck，整串重打补丁要用工作树外的原始源码。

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
bash base/tests/installs.sh --backup
bash base/tests/installs.sh --keep
bash base/tests/installs.sh --conditions
~~~
