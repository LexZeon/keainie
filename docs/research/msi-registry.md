# 取消 MSI 时保留后来改的注册表值（B208）

微软 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation)
说明安装失败时撤回安装过程的改动。[Registry Table](https://learn.microsoft.com/windows/win32/msi/registry-table)
说明默认值、二进制值和卸载时删除整棵子树的写法。
[Windows Server 2025 的 M10 keep](../../tools/milestones/install/keep.windows-2025.txt)
第一段中途取消后，Mine 和默认值恢复为 user，两处 Fresh 消失。第六段中途取消卸载，安装写过的值还在。

原卷没有问别人在这期间修改的值。[新题](../../tools/nt-answers/msireg.c)另收[真机答案](questions-for-windows.md#self-c-041b208)。
底座先保护用户的改动。原先撤销只看写前的记录，原有的就覆盖，新建的就删。
卸载中删过整棵子树，也会把用户刚重建的同名值盖回去。

## 怎么撤

[0799](../../base/wine-patches/0799-msi-registry.patch) 只改 msi.dll 的 journal.c。沿用每个安装动作的撤销位置，逐笔倒着处理。

- 据 [RegQueryValueExW](https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regqueryvalueexw)，
  先问长度再读原值。零字节也保留一份有类型的记录。只有明确缺值才把旧值记作没有，读第二次出错或内存不够就放弃这一条。
- 据 [RegSetValueExW](https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regsetvalueexw)，
  成功后按传入的类型、长度和字节记新值。马上读回核对，合并视图记录的两边分别查。没变过、没写成和读不清的都不留撤销项。
  撤销时用同一把键查和改，仍和安装器写的一样才恢复或删除。不展开环境变量，不在第一个零处停。
- 据 [RegDeleteValueW](https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regdeletevaluew) 和
  [RegDeleteTreeW](https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regdeletetreew)，
  卸载删值和删树留下的旧值只在仍缺值时恢复。原来的删键记录先把键建回来，逐值核对时只打开，别的值照常恢复。
  不改注册表存盘格式。额外内存随所记新值的总字节数增加，提交和撤销后释放。

## 复现和回归

在 ec7390487 上用本地 Wine 构建树。工作树外的原始源码没读，没跑会复制那份源码的 dll.sh。
本地 wine/src 的普通文件回滚比仓库多一版。直接合用时 x86_64 的 keep 第 1 段 a.txt、b.txt 和第 10 段 b.txt
都留下 package 1。去掉 0799 复跑也差这三行，两个 diff 的内容行一致。未把本地多出的文件逻辑带进补丁。
下表用仓库 0019、0793、0796、0797 单独回放出的 journal.c 作基线。测试构建暂去掉 media.c 对额外日志接口的调用。
0799 用 patch -F0 打入，cmp 核对源文件。make -j 3 编两种位数的 msi.dll，去调试信息换进 rt。
客体测试时临时把卷缓存、卷时间和字体目录限在工作树。每个新题场景用独立的临时 C 盘。

[installs.sh](../../base/tests/installs.sh) 的 --registry 在 x86_64 和 i686 各装同一个 x64 自制包。
据 [MsiSetExternalUIW](https://learn.microsoft.com/windows/win32/api/msi/nf-msi-msisetexternaluiw)，
安装时看到配置已写、卸载时看到 b.txt 已删，再逐项查包确实写完或删完。两种位数分别得到相同输出。
先列改前两组失败行，再列改后五组。clean 和 restore 只查不改。edit 和 remove 改完取消，commit 改完提交。

~~~text
edit code=1602 reached=1 changed=1 mine=0 fresh=0 deep=0 type=0 deleted=0 controls=1 bytes=0 tree=1
remove code=1602 reached=1 changed=1 mine=0 fresh=0 deep=0 type=0 deleted=1 controls=1 bytes=0 tree=0

clean code=1602 reached=1 changed=1 mine=1 fresh=1 deep=1 type=1 deleted=1 controls=1 bytes=1 tree=1
edit code=1602 reached=1 changed=1 mine=1 fresh=1 deep=1 type=1 deleted=1 controls=1 bytes=1 tree=1
restore code=1602 reached=1 changed=1 mine=1 fresh=1 deep=1 type=1 deleted=1 controls=1 bytes=1 tree=1
remove code=1602 reached=1 changed=1 mine=1 fresh=1 deep=1 type=1 deleted=1 controls=1 bytes=1 tree=1
commit code=0 reached=1 changed=1 mine=1 fresh=1 deep=1 type=1 deleted=1 controls=1 bytes=1 tree=1
~~~

mine 从另一种大小写写入等长文字，fresh 把新值改成零字节，deep 在新建子键中写二进制，
type 只把默认值从 REG_SZ 改为 REG_EXPAND_SZ。deleted 在安装时删掉刚写好的已有值。
bytes 把 00 00 01 00 FE 的最后一字节换成 FF。tree 只在卸载时查，重建刚删的子树，改其中一个值，
另一个应恢复。controls 核对原来是零字节和含零二进制的两项。旧库两种取消各丢六项，未干预的对照都通过。

两边各有以下输出。scopes 包括原组和四种双用途选择，每组各 76 行。
conditions 和 environment 用原脚本按文档列的预期，与真机原卷分开。

~~~text
M10 expected 208 行相同
M10 fixed 25 行相同
M10 conditions 20 行相同
M10 environment abort 16 行相同
M10 environment cycle 48 行相同
M10 environment cancel 48 行相同
M10 scopes 76 行相同
~~~

根工作区和 base 的格式、双架构全目标 Clippy 禁警告、安装脚本 ShellCheck 通过。
base-nt 的 registry:: 两边各 `80 passed; 0 failed`。base-host 的 calls::keys:: 在 x86_64 过 6、aarch64 过 5，
复制父键一题只编 x86_64。另用独立的家跑 failed_drive_record_does_not_notify，各过 1。
真机版新题另印原始类型和字节，两种位数已编，未在真 Windows 运行。测试家已清，宿主和本地 Wine 源码已还原，rt 留下验过的两份 msi.dll。

## 边界和外验

比完到落笔之间仍可改值。用户又写入完全相同的类型和内容时分不出来。同一值有冲突时保留整个现值，不逐段合并，
也不替用户保存被跳过的旧值。未验证断电、内存不足、真实软件、合并视图两边同时写或在安装中另开进程修改。
交给其他接口登记整棵树、延后换件和外部自定义动作不在本次保护范围。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只测同进程。

在有原始 Wine 构建树、rt 和 night-tools 的独立 Mac 验收树根重放全串。组合命令只检查语法和 ShellCheck。
如合入其他文件回滚补丁，留意 keep 第 1、10 段的三个文件差异。真 Windows 另按[问题单](questions-for-windows.md#self-c-041b208)取答。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/msi-registry.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
bash night-tools/dll.sh msi
(cd base && cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host)
for group in registry keep conditions environment dual; do
    bash base/tests/installs.sh "--$group"
done
~~~
