# MSI 装、修、卸时保留用户的环境变量（B137⑨）

微软 [Environment Table](https://learn.microsoft.com/windows/win32/msi/environment-table) 把动作写在名字前面，把要保留的原值写成 `[~]`。
[WriteEnvironmentStrings](https://learn.microsoft.com/windows/win32/msi/writeenvironmentstrings-action) 和
[RemoveEnvironmentStrings](https://learn.microsoft.com/windows/win32/msi/removeenvironmentstrings-action) 分别在部件安装、移除时执行。
[M10 的包](../../tools/milestones/install/msi.c) 用 `=-*NIENIE_MSI` 写 `[INSTALLDIR]`。
[Windows Server 2025 静默原卷](../../tools/milestones/install/msi-silent.windows-2025.txt) 的 135、401、535 行起，
两个视图里装完和修完都是目录，卸完都答 2。原卷没有问用户后来把值改了会怎样。

## 哪些值会丢

[新题](../../tools/nt-answers/msienv.c) 复用 M10 的 keep 包，只加 Environment 表和两个动作。
所有名字都带题目的前缀，不动 Path。表中 Changed 和 Middle 在修完后都由题改成 `lib;bin;tools`。
前者原来只写普通值 bin，后者明确用 `[~];bin` 向列表添加一段。旧库卸载时把两者中间的 bin 都取走了。
旧库装完、修完、卸完均答 0，单看返回码看不出来。

| 原题输出节选，省略变量名前缀 | 改前 | 0788 |
| --- | --- | --- |
| installed Keep，+ 只在缺值时写 | 1 [package] | 1 [user] |
| installed Other，! 要删 old，现值是 new | 1 [old] | 1 [new] |
| installed Match，! 要删 old，现值是 old | 1 [old] | - |
| installed First，在原来不存在的列表前加一段 | 1 [bin;] | 1 [bin] |
| removed List，从末尾撤一段 | 2 [%TEMP%;binary;] | 2 [%TEMP%;binary] |
| removed Middle，从中间撤一段 | 1 [lib;tools] | 1 [lib;tools] |
| removed Changed，用户已替换普通值 | 1 [lib;tools] | 1 [lib;bin;tools] |
| removed Full，普通值本身含分号 | 1 [one;two] | - |
| removed Stay，=* 写机器变量，未指定卸时删 | - | 1 [package] |

1 是 REG_SZ，2 是 REG_EXPAND_SZ，短横线表示没有这个值。测试核对原字串、种类和含结尾零的大小。
[0788](../../base/wine-patches/0788-msi-environment.patch) 让装卸共用取值和匹配。先分动作与机器范围，普通值整串比，只有标明保留旧值的列表才按段找。
撤末段时带走前面的分号，撤首段或中段带走后面的分号。修复时找到相同段就不重加。
按 [RegQueryValueExW](https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regqueryvalueexw) 的说明多留一个宽字符，
读回再核对类型和长度，保留未展开的原文。登记读写仍经过 0019 的回滚记录，关键以后才通知外部界面。

## 实测

在本地已打好前序补丁的 wine/src 上，用 make -j3 编 msi.dll 两种位数，去调试信息后换进 rt。
0788 单独从改前 action.c 用 patch -F0 回放，cmp 与实编文件相同。没有跑整串补丁。
两种位数指调用者和 msi.dll，包都是 x64。cycle 改前逐行各对 27/48，改后 48/48。
这是按文档写的回归预期，真机新题[待答](questions-for-windows.md#self-c-027b137)。
据 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation)，
abort 等删掉原值、添加机器变量、改过列表后才取消，cancel 等卸载已经删掉 b.txt 才取消。两组都要实际发出取消并答 1602。
两种位数各得以下输出。

~~~text
M10 environment abort 16 行相同
M10 environment cycle 48 行相同
M10 environment cancel 48 行相同
M10 fixed 25 行相同
M10 conditions 20 行相同
M10 scopes 76 行相同
~~~

另测重开换文件，两次都读到 new。AppxFactory 缺 appxpackaging.h 跳过。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
没验跨进程、桌面通知、外部实际安装器或安装时另一个程序同时改值。大小写差别、重复段、其他分隔符、非法前缀组合和空属性展开待真机核实。
根和 base 格式、两架构全目标 Clippy 禁警告、ShellCheck 通过。两架构各过 NT 启动和注册表 46 项、宿主登记 3 项。
宿主 run 模块只编 x86_64，安装后 Path 另过 1 项。短写题故意打出「注册表的账本追加失败：write zero」。

## 沙盒外复验

在有 rt、wine、night-tools 和两套 MinGW 的独立验收树根执行，保留足够的空缓存空间。组合命令只做语法和 ShellCheck 检查。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/msienv.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
bash night-tools/dll.sh msi
(cd base && cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host)
bash base/tests/installs.sh --environment
bash base/tests/installs.sh --conditions
bash base/tests/installs.sh --quick
bash base/tests/installs.sh --keep
~~~
