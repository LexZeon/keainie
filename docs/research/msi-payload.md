# MSI 写完普通文件后又有人改稿（B208，2026-12-29）

微软 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation) 说明安装失败时要撤销已做的改动。
[Server 2025 的 M10 keep](../../tools/milestones/install/keep.windows-2025.txt) 第一段里，安装中途取消答 1602，
a.txt 回到 user a，原来没有的 d.txt 消失。[0796](msi-target.md) 已能认出同名换件，[0797](msi-ini.md)
另查配置正文，[0801](msi-backup-content.md) 查 Config.Msi 里的留底。安装目录里的普通文件仍只按文件号认。
以下是底座防丢稿的办法。安装中途改稿时 Windows 怎么取舍，另见[真机问题](questions-for-windows.md#self-c-052b208)。

## 复现

[小题](../../tools/nt-answers/msipayload.c) 复用 M10 的第一版包，用散件和 CAB 各装一轮。
按微软 File Table、Media Table 和 FCICreate 做 CAB，压完移走散件，避免又从包旁复制。
按 MsiSetExternalUIW 等到 solo.ini 写好，再确认两份目标都是包里的内容。给 a.txt 添一个硬链接，从另一名改它，直接改新建的 d.txt。
[真机 basic_nomtime_then_write](../../tools/nt-answers/windows/windows-2025.tsv#L2217) 说明改过正文也可能不改时间。
题里写完设回原修改时间，关柄验证时间和正文。另留 b.txt 不干预，查有冲突时其余条目能否正常撤销。

- unchanged 不改，zero 是包内两份空文件。equal 只改第 9 字节，tail 只改第 32770 字节，empty 清空。
- busy 从另一名留着允许共享读写删的写柄，不改 d.txt。commit 和 equal 一样改，最后允许提交。
- 扩展两组。denied 留读柄，只共享读写。readonly 从另一名加只读，撤销后还查另一名的只读位。

从 22410e408 的 0801 起，x86_64 和 i686 各 14 组，ready 全为 1，各错 8 组。
两种装法都是 equal、tail、empty 还原了旧稿、删掉了新建文件，busy 也丢了安装位置的新版。
existing 查原名，alias 查另一名，created 查 d.txt，other 查 b.txt。backup 查留底数和旧稿原文，pending=2 是没有延后换件值。

~~~text
loose equal code=1602 ready=1 existing=0 alias=1 created=0 other=1
backup=0 pending=2
cab busy code=1602 ready=1 existing=0 alias=1 created=1 other=1
backup=0 pending=2
~~~

## 怎样核对

[0802](../../base/wine-patches/0802-msi-payload.patch) 只改 msi.dll。沿用 0801 的分块读、复查长度和
[真机 hash_SHA256](../../tools/nt-answers/crypt/windows-2025.tsv#L9) 对应的接口（2026-12-30 起换成[更快的摘要](msi-backup-content.md#后来同卷改名的不读正文)）。每笔另记 32 字节摘要和状态。

- 据微软 CopyProgressRoutine、SetFilePointerEx 和[本项目的复制进度](copy-progress.md)，散件在首块前拿实际源柄算摘要，再复位。
  回调里的目标柄只有写权。算不完就记不明，源柄复位不了就取消复制。
- 据微软 FDICopy，CAB 在创建目标时记待解包，收到 fdintCLOSE_FILE_INFO 才从独占读写柄取摘要。
  按卷号和文件号倒查这次解包的记录，不让日志指针跨回调。两种写法后来又写 ini 时仍以最后保存的配置为准。
- 据微软 CreateFileW、SetFileInformationByHandle 和 FILE_STANDARD_INFO，撤销新建时用同一柄查文件号、比正文和删名。
  恢复旧稿时先查留底，再核对目标。目标有写者、内容不符或无法确认时怎么办，见[后来](#后来先挪开再还原)。
  目标确实缺名只许新建。跨卷不能改名时，只对单名普通文件用核过内容的句柄写回。

本地 Wine 里有上一轮未合入的尝试。x86_64 未改稿也答
`loose unchanged code=1602 ready=1 existing=0 alias=1 created=1 other=0`。
为了不让写者进来，核对用的读柄一直开到恢复完成，这时普通改名会被自己的句柄挡住。
[Server 2025 的 POSIX 题](../../tools/nt-answers/two-files/posix.windows-2025.txt)
中 ren_1_open7 答 c0000022，ren_3_open7 和 ren_43_readonly 成功，ren_3_open3 答 c0000043。
所以同卷取消且目标还在时用 FileRenameInfoEx，允许替换打开但共享删除的名字，忽略只读位，不改动另一名的属性。

第一轮 x86_64 两种装法的改稿都保住了，额外两组中只有散件的只读别名错。

~~~text
loose readonly code=1602 ready=1 existing=1 alias=0 created=1 other=1
cab readonly code=1602 ready=1 existing=1 alias=1 created=1 other=1
~~~

散件复制成功后，安装器还把属性设成普通，并为这一步另记一笔。撤销顺序是先给安装稿改回属性，再放回旧稿。
这时用户新添的另一名也会丢掉只读位。定稿在复制成功后沿用原来的目录视图设置属性，这一步和复制一起记，
只在恢复原件后还原原件的属性。尝试复制前解除只读和其他独立改属性的操作仍照旧记。

## 定稿实测

临时把系统卷缓存、卷时间和字体查找限在工作目录，运行无头单显示器的宿主。测试结束恢复源码。
本地 Wine 工作树有未合入的改动，基线用留存的 0801 日志、原有的 media.c 和 msipriv.h，files.c 与 0796 定稿相同。
0802 用 patch -F0 回放，四个文件与编译用的逐一 cmp 相同。用 make -j 3 编两种位数，去掉调试信息，换入 rt。

[installs.sh](../../base/tests/installs.sh) 的 --payload 给每组一个有标记的新 C 盘，两种调用者装同样的 x64 包。
定稿各 18 组通过，按行比较输出相同。以下摘录每组的两行。

~~~text
loose unchanged code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
loose equal code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
loose readonly code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
cab tail code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
cab busy code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
cab denied code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
cab commit code=0 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
~~~

按脚本归一后，x86_64 和 i686 各答 `M10 expected 208 行相同`、`M10 fixed 25 行相同`，
Transitive 变体各答 `M10 conditions 20 行相同`。同一库再测安装目标换名 4 组、配置 8 组、留底改写 9 组和留底换名 3 组，
两边各 24 组通过。不加夹具宏的题两种位数均已编。外验脚本只查了语法和 ShellCheck，没在沙盒内重打整串补丁。

只核对默认流。散件要多读一遍源，CAB 多读一遍解出的文件，回滚时还要再读一遍目标，未量大型安装包耗时。
直接从 Mac 改写、映射写入、核对后再换名字仍有空当。跨卷原地写回中途失败可能只写了一部分，留底还在。
不能确认时安装目录可能同时有用户的新稿和安装器没能删掉的文件。旧稿在 Config.Msi 的 .rbf 文件里，不自动合并。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只测同进程。
未验真实双卷、跨进程占用、分卷 CAB、盘满、中途断电、重启后换件或 Windows 上的冲突处理。

## 外验

有配套原始 Wine、rt 和 night-tools 的独立 Mac 验收树，在根目录验整串补丁和沙盒外同进程题。
另在一次性 Windows 快照按[问题单](questions-for-windows.md#self-c-052b208)取答。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_NIGHT_TMPDIR
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/msi052.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
bash night-tools/dll.sh msi
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
for group in payload keep conditions target ini backup-content backup; do
    bash base/tests/installs.sh "--$group"
done
~~~

## 后来，先挪开再还原

上面定稿的实测里，equal、tail、empty、busy、denied 五组的 existing=1 是「现稿还在」，旧稿只留在隐藏的 Config.Msi。
2026-12-30 验收时改掉：装完以后被自定义动作或别的程序改过一笔、占着的文件，安装失败以后停在新版，其余文件回到旧版，
软件半新半旧，常常打不开，用户也不知道去 Config.Msi 找。微软说失败要回到装之前。

现在这种文件（还是安装器写的那一份，文件号没变）先改名成 Config.Msi 里「留底名.new」，再把旧稿放回原名，两份都不丢。
别人开着又不共享删除、挪不动的，登记成重启时先挪再还原。新建的文件装完被改过，也挪进去，安装目录不留残余。
换成了另一份文件的仍照 [0796](msi-target.md) 不碰。[msipayload.c](../../tools/nt-answers/msipayload.c)、[msilink.c](../../tools/nt-answers/msilink.c) 的期望跟着改，
existing 现在查旧稿，created 查新建的不在了，backup 查挪开的几份，denied 的 pending=0 是登记了重启时还原。另手工验过 denied 又改过正文的，
停掉环境再开，a.txt 是 user a，改稿在 .rbf.new。Windows 上的取舍仍没有答卷。
