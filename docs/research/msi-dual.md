# 双用途 MSI 给谁装（B208）

微软 [MSIINSTALLPERUSER](https://learn.microsoft.com/windows/win32/msi/msiinstallperuser) 和
[ALLUSERS](https://learn.microsoft.com/windows/win32/msi/allusers) 规定，只有 ALLUSERS 为 2 时才看 MSIINSTALLPERUSER。
后者为 1 时给自己装，ALLUSERS 清空。后者未设或清空时给所有人装，ALLUSERS 变成 1。
[Installation Context](https://learn.microsoft.com/windows/win32/msi/installation-context) 和
[Registry 表](https://learn.microsoft.com/windows/win32/msi/registry-table) 规定了两种安装范围下登记项和目录的去向。
本文的「所有人」只在同一个底座环境里。

## 为什么装成功了却写错地方

[六类安装包](installs.md)指出，打开包时就把 2 改成了 1。只改这一步仍会漏掉一种常用写法，包里写 ALLUSERS=2，命令行只给 MSIINSTALLPERUSER=1。
等处理命令行时已经分不出哪些包可以改选。[0608](../../base/wine-patches/0608-msi-dual-purpose.patch) 在打开包时记下双用途，安装时先还原 2，再照原顺序读命令行、变换表和补丁，算出这次的范围。

修复和卸载常常不给原命令行。按更新后的产品号查到已有登记时，ALLUSERS 也跟着登记改，再算外壳目录。
否则类和文件关联按已登记的范围找，Registry 表根为 -1 的值却按包里的默认值找，可能删错另一边。明写 HKLM 的项仍写 HKLM。

## 离线复现

在 71c891c30 的本地 Wine 源码上改。用本目录 wine/build 的 make -j3 编两种位数的 msi.dll，去调试信息后换进 rt。
首次生成 sql.y 的分析器有一处 reduce/reduce 冲突警告。定稿在改前的三个文件上用 `patch -F0 -p1` 回放，逐字节对上。未从上游重编整套。

[keep.c](../../tools/milestones/install/keep.c) 第十五段先给所有人装、卸，再给自己装、卸。包仍为 x64，调用者和 msi.dll 各跑两种位数。
改前 64 位原题 76 行全对。换成 dual，给自己装时返回 0，八项都去了 HKLM。摘录如下。

~~~text
装：答 0
  HKLM nieniekeep.key：「package 1」
  HKCU nieniekeep.key：没有这把键
  Root=-1 HKLM：0「all=1」
  Root=-1 HKCU：2「」
~~~

| 题 | 包里 ALLUSERS / MSIINSTALLPERUSER | 给所有人时的命令行 | 给自己时的命令行 |
| --- | --- | --- | --- |
| scopes 原题 | 1 / 未设 | 无 | `ALLUSERS=""` |
| dual | 2 / 未设 | 无 | `MSIINSTALLPERUSER=1` |
| dual-user | 2 / 1 | `MSIINSTALLPERUSER=""` | 无 |
| dual-command | 1 / 未设 | `MSIINSTALLPERUSER=1` | `ALLUSERS=2 MSIINSTALLPERUSER=1` |
| dual-fixed | 2 / 1 | `ALLUSERS=1` | `ALLUSERS=""` |

[脚本](../../base/tests/installs.sh) 每组同[第十五段真机答案](../../tools/milestones/install/keep.windows-2025.txt)比两边的类、文件关联、MIME 等 76 行。
后四组另在根 -1 写 `all=[ALLUSERS]`，按 [Formatted](https://learn.microsoft.com/windows/win32/msi/formatted) 查机器侧的 `all=1` 或用户侧的 `all=`。
删掉这个值，按 [REINSTALLMODE](https://learn.microsoft.com/windows/win32/msi/reinstallmode) 用 `REINSTALL=ALL REINSTALLMODE=mu` 修复后再查，最后查卸载后两边都没有。
额外检查有错才输出，脚本会因多出行而失败。这四组是从文档推导的检查，没拿到四组各自的真机答卷。

改后 `--dual` 和 `--keep` 均退出 0。x86_64、i686 各五次 `M10 scopes 76 行相同`，各八次删值修复通过。
第 1、3、6、8、10、14 段原题各位数均答 `M10 expected 208 行相同`。安装题的临时家已清。
为只读工作目录，临时让宿主只查本目录的卷和字体，HOME 也指向临时家，已还原重编。
沙盒报 `底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`，没跑跨进程题。
未验安装界面中途改选、实际变换表或补丁、目录实物、不同账号和第三方包。

## 沙盒外复测

在有 night-tools、配套 Wine 构建树和 rt 的验收副本根目录运行。编库的脚本会重新准备 Wine 源码并更新 rt。
先验系统卷和字体下的装卸，再验原卷和跨进程续装。新四组可在一次性 Windows 测试机用 MinGW 以 `-lmsi -ladvapi32` 编 keep.c，分别带上表的题名运行。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
work=$(mktemp -d "$CARGO_TARGET_DIR/dual.XXXXXX")
trap 'rm -rf "$work"' EXIT
export KEAINIE_HOME="$work" TMPDIR="$work"
bash night-tools/dll.sh msi
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
bash base/tests/installs.sh --dual
bash base/tests/installs.sh --keep
bash base/tests/installs.sh --process
~~~
