# MSI 留底在原处被改写（B208，2026-12-29）

微软 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation) 说明删除文件时怎样留底，
取消时恢复，提交后清理。[Server 2025 的 M10 keep](../../tools/milestones/install/keep.windows-2025.txt)
第一段取消答 1602，a.txt 回到 user a，solo.ini 回到 user。第十七段同卷、另有一个共享读写删的读者，装成答 3010，读者手里仍是旧稿。
以下只给底座自己的日志补保护。Windows 上通过另一个名字改字以后怎么回滚，尚待[真机答卷](questions-for-windows.md#self-c-046b208)。

## 没换名也会串稿

[0793](msi-backup.md) 用卷号和文件号识别留底。[0796](msi-target.md) 和 [0797](msi-ini.md)
另查安装目标。普通文件移到 C:\Config.Msi 以后，装前建的另一个硬链接仍能改这份文件。配置留底是复制出来的，
也可能在原处被改。[真机基本信息题](../../tools/nt-answers/windows/windows-2025.tsv#L2217)的 basic_nomtime_then_write 说明写过后修改时间可以不变。

[回归题](../../base/tests/msi-backup-content.c) 只在有标记的新 C 盘上跑。按微软
[MsiSetExternalUIW](https://learn.microsoft.com/windows/win32/api/msi/nf-msi-msisetexternaluiw)，
看到 solo.ini 写好才在消息里动手。从硬链接写 a.txt 的旧稿，另改 solo.ini 的留底。写后设回修改时间，关柄重读，核对两份正文和时间。
取消时旧库把改过的普通文件移回安装目录，又把改过的配置抄回去。提交时两份留底都被删，普通文件的另一名还在，配置的改稿没有了。

## 何时准许动留底

[0801](../../base/wine-patches/0801-msi-backup-content.patch) 在 msi.dll 的安装日志中加入 32 字节摘要，使用运行时已有的 bcrypt.dll。
依据微软 [CreateFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew)、
[ReadFile](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-readfile)、
[BCryptHashData](https://learn.microsoft.com/windows/win32/api/bcrypt/nf-bcrypt-bcrypthashdata) 和
[真机 hash_SHA256](../../tools/nt-answers/crypt/windows-2025.tsv#L9)。

- 移走或复制前，从同一把读柄取原文件号和默认流 SHA-256，读柄一直留到操作结束，只共享读和删除。先查长度，按 16 KiB 分块读完再查长度。开不了或读不全就先报失败。原件已有写者也会挡住这一步。
- 同卷改名先核文件号。复制出来的另有文件号，在改原件前还要核对副本正文。还原、清理、登记重启操作前重新核对留底。关柄前不共享写，按柄改名和删除。读完把位置拨回开头，恢复配置时从这把柄重读。
- 内容变过、无法读全或有写者就保留留底，继续处理其余记录。这样取消后安装位置可能还是包里的文件，旧稿须从留底或已有的另一名找回。原有文件只读位的变化不算正文变化。
- 不缓存文件全文。代价是额外读盘，正常同卷提交也要在移动前和删除前各读一次（2026-12-30 起不读了，见[后来](#后来同卷改名的不读正文)）。只比默认流，不能阻止 Mac 直接改写、通过映射写入、核对以后再换名，或重启登记以后再改。没有测断电、实际双卷和大型安装包。

## 本机复测

起点 119987a07。工作目录里的 Wine 有未合入的普通安装目标回滚代码。用本地留存的 0797 日志严格回放 0799，
与 041 的定稿逐字节相同，media.c 和 msipriv.h 也用该额外改动前的版本。原有本地 Makefile.in 已含 bcrypt。
0801 的两个文件均从仓库对应版本用 patch -F0 回放，cmp 与编译文件相同。make -j 3 编两种位数的 msi.dll，去调试信息换进 rt。
两种调用者用同一份自制 x64 包。无头、单显示器，临时把卷缓存、卷时间和字体查找限在树内。

在 [installs.sh](../../base/tests/installs.sh) 的 --backup-content 下，ready 表示等到了写入且干预成功，slots 查两处留底的内容、去留和总数，
targets 查安装目录的两份正文，other 查 b.txt 和 a.txt 的另一名。pending=2 表示没有查到重启换件值。两边改前七组各错六组，摘录如下。

~~~text
unchanged code=1602 ready=1 slots=1 targets=1 other=1 pending=2
equal code=1602 ready=1 slots=0 targets=0 other=1 pending=2
tail code=1602 ready=1 slots=0 targets=0 other=1 pending=2
held-commit code=0 ready=1 slots=0 targets=1 other=1 pending=2
commit code=0 ready=1 slots=0 targets=1 other=1 pending=2
~~~

equal 等长改末字节，empty 截为零，tail 只改普通文件第 32770 字节和配置末字节。held 和 held-commit 在留底之后一直持有允许读写删的写柄，只影响普通文件。
unchanged 不改稿。另加 zero 和 reader 两个对照，分别在装前准备零字节文件和持有允许读写删的只读柄。

改后两种位数各九组，逐行相同。

~~~text
unchanged code=1602 ready=1 slots=1 targets=1 other=1 pending=2
equal code=1602 ready=1 slots=1 targets=1 other=1 pending=2
empty code=1602 ready=1 slots=1 targets=1 other=1 pending=2
tail code=1602 ready=1 slots=1 targets=1 other=1 pending=2
held code=1602 ready=1 slots=1 targets=1 other=1 pending=2
held-commit code=0 ready=1 slots=1 targets=1 other=1 pending=2
commit code=0 ready=1 slots=1 targets=1 other=1 pending=2
zero code=1602 ready=1 slots=1 targets=1 other=1 pending=2
reader code=3010 ready=1 slots=1 targets=1 other=1 pending=2
~~~

原有的留底换名三组、安装目标换名四组、ini 八组两种位数均过。按脚本归一后两边各答
`M10 expected 208 行相同`、`M10 fixed 25 行相同`。按文档另做的变体各答 `M10 conditions 20 行相同`。

[msialias.c](../../tools/nt-answers/msialias.c) 的额外两组只改用户自建的别名。两种位数在底座都答如下，原名仍是安装稿，另一名读到改稿。原先只设只读的两组也跑过，取消答 original=1 alias=1，提交答 original=0 alias=1。

~~~text
edit-cancel code=1602 marked=1 error=0 original=0 alias=1
  原名：「package 1」
  另一名：「user !」
edit-commit code=0 marked=1 error=0 original=0 alias=1
  原名：「package 1」
  另一名：「user !」
~~~

## 沙盒外复跑

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。以上都是同一进程里的安装和改稿。
临时的宿主限制和本地 Wine 源码已还原。完整补丁串、另一进程持有读写柄、跨卷移动、登记到重启之间再次换名和真 Windows 均未验。
在配好原始 Wine、rt 和 night-tools 的独立 Mac 验收树根复跑下列同进程题。整段只过语法和 ShellCheck。
另在一次性 Windows 环境按[问题单](questions-for-windows.md#self-c-046b208)取答。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_NIGHT_TMPDIR
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/msi046.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
bash night-tools/dll.sh msi
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
for group in backup-content backup target ini keep conditions; do
    bash base/tests/installs.sh "--$group"
done
~~~

## 后来，同卷改名的不读正文

升级和卸载时每个旧文件都这样读两遍、算两遍 SHA-256，Rosetta 下每秒两百多兆，卸一个几十吉的软件要多等几分钟。
同卷移过去的就是原件，移完记下长度、改动时间和 [ChangeTime](https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_basic_info)，
核对时再比一次。底座的 ChangeTime 是 Mac 的状态改动时间，正文一动它就变，程序用 SetFileTime 改不回去，所以上面九组改稿照样认得出。
只改只读位、加减硬链接也会动 ChangeTime，所以这两样也记着，它们变了就只看长度和改动时间；
这几分钟里既改了等长的正文、又改回时间、还动了只读位或硬链接的，认不出来。复制出来的留底（ini、有人占着的、跨卷的）仍算摘要。

摘要也不用 SHA-256 了。这里只要认出有没有人改过，不防谁伪造，换成四路各八字节的乘加，每步可逆，改一处必变，快六倍多。
装的时候新文件仍要算一遍，撤销时认它有没有被改过。bcrypt.dll 不再引入。

[msicost.c](../../tools/nt-answers/msicost.c) 装、卸一份 400 兆的文件，单位毫秒。

| 调用者 | 只复制 | 装，改前 → 改后 | 卸，改前 → 改后 |
| --- | --- | --- | --- |
| x86_64 | 238 | 2082 → 676 | 3742 → 212 |
| i686 | 222 | 3512 → 690 | 6539 → 161 |
