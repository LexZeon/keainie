# MSI 修复时重算部件条件（B137⑥）

微软 [Component 表](https://learn.microsoft.com/windows/win32/msi/component-table)规定，带 Transitive 位（64）的部件在重新安装时要重算条件。
条件从假变真要装上，从真变假要移除。[原题第十二段](../../tools/milestones/install/keep.windows-2025.txt)没有这一位。
Windows Server 2025 上，起初没装的空目录在修复时给了条件也不装，部件仍答 -7。起初装了的后来条件不成立也不拆，仍答 3。

## 原来漏在哪里

[0019](../../base/wine-patches/0019-msi-install-for-everyone-and-repair.patch) 已让带这一位的部件重新判断条件。条件变真时能补装。
变假时，计算文件大小那一步跳过停用的部件，没准备好要删除的路径。等到 RemoveRegistryValues、RemoveFiles、RemoveFolders 问它该做什么，又都得到「不用做」。
产品登记已经变了，实际的文件、值和空目录却还留着。条件没给时直接卸载也会漏。

[0609](../../base/wine-patches/0609-msi-transitive.patch) 只处理原来装在本地、这次条件不成立的非永久 Transitive 部件。
先用原有的安装目录登记算好目标路径。执行动作时，功能仍装在本地的，拆掉已经停用的部件。整项卸载的，沿用原有的其他产品占用检查。
仍由原来的动作管哪些目录是安装器建的、如何回滚。没有新加按路径删文件的代码。
首次未装、上轮已经停用、正在回滚时都不走新增的移除逻辑。没有改 ProcessComponents 对停用部件的登记格式。

## 对照

[keep.c](../../tools/milestones/install/keep.c) 的 transitive-off 和 transitive-on 把同一条件给 B（b.txt 和登记值 Switch）和 E（空目录），A 始终选中。
按 [REINSTALL](https://learn.microsoft.com/windows/win32/msi/reinstall)、[REINSTALLMODE](https://learn.microsoft.com/windows/win32/msi/reinstallmode) 用 ALL 和 omus 修复。
按 [MsiSetExternalUIW](https://learn.microsoft.com/windows/win32/api/msi/nf-msi-msisetexternaluiw) 在看到 b.txt 消失时取消，核对原文件和登记值。
前一组从条件不成立开始，补装后不给条件卸载。后一组从装好开始，移除时取消，再正式移除。在同一位置放入用户的文件和值，条件仍不成立再修一次，卸载后也要核对原文。
[脚本](../../base/tests/installs.sh) 分开比对普通题的原卷和变体按文档推导的预期。两种位数指调用者和 msi.dll，包本身是 x64。

最初把七次装卸串在一个进程里。改前 x86_64 普通题 25 行对上。变体退出 1，摘录如下。

~~~text
移除时取消：答 0（没等到取消的时候）
移除：答 0
  a=「package 1」 b=「package 1」 空=1 值=0「on」
卸：答 0
  a=没有 b=「package 1」 空=1 值=0「on」
~~~

改后连跑版两种位数都是 25 和 17 行相同，但每个进程最后几步等得久。两种位数合跑约 270 秒。
定稿分开从装了和没装两头问，增加卸载后用户原文的检查。普通题照旧核对完整第十二段。头一遍合跑约 17 秒。
这是按日志建立和最后写入时间算的测试用时，两次题目不同，不能当成安装器提速。

用分段题再验了一次。先用改前源码重编两份库，各跑一遍单个位数的脚本。再换成从补丁回放的源码重编，跑原脚本。两边改前都是普通题全对、变体差 5 行，改后两边都退出 0。

~~~text
M10 fixed 25 行相同
M10 conditions 20 行相同
~~~

改后每种位数另跑 `--keep` 得 `M10 expected 208 行相同`，跑 `--dual` 各五组 `M10 scopes 76 行相同`。
其中包括升级中途取消、用户已有文件的回滚、修复和安装范围。

[观察题](../../tools/nt-answers/msitransitive.c)另测启用、停用、再启用、不给条件卸载，逐次查 MsiQueryComponentStateW 和目录部件的登记。
底座两种位数的输出逐字相同。两个部件状态都是 3、-7、3，卸完查询答 1605。摘其中一次。

~~~text
停用：答 0
  B：答 0，状态 -7
  停用后：空 0，问部件答 0，状态 -7
    记着它：种类 1 2 字节「」
  a=「package 1」 b=没有 空=0 值=2「」
~~~

停用登记仍待[真机核对](questions-for-windows.md#self-c-008b137)。变体没有独立真机答卷。
未验多产品共用部件、永久部件、从源运行、程序集、按功能局部修复、安装界面改选、断电和第三方包。
沙盒报 `底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`。只核对同进程装卸，未验进程间传递。

## 沙盒外复测

在带 night-tools、配套 Wine 构建树和 rt 的验收副本根目录运行。dll.sh 会重备构建树源码、按号打补丁、更新 rt。
本轮只在现成的本地 Wine 树里用 make -j3 编 msi 的两种位数、去调试信息后换进 rt。
用改前的 action.c 单独回放 0609（patch -F0 -p1），和编译用的文件逐字节一致。
本轮 PE 题临时把宿主探测的卷和字体目录限在工作树内，HOME 也指向临时目录。下面用正常卷和字体，并另验跨进程续装。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
work=$(mktemp -d "$CARGO_TARGET_DIR/transitive.XXXXXX")
trap 'rm -rf "$work"' EXIT
export KEAINIE_HOME="$work" TMPDIR="$work"
bash night-tools/dll.sh msi
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
bash base/tests/installs.sh --conditions
bash base/tests/installs.sh --keep
bash base/tests/installs.sh --dual
bash base/tests/installs.sh --process
~~~
