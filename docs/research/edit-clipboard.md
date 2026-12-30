# 剪贴板回调销毁编辑框（B221）

真 Windows 2025 的 [edit/around 64 位](../../tools/nt-answers/edit/around.windows-2025.txt)和
[32 位](../../tools/nt-answers/edit/around.windows-2025-32.txt) 先把 OLD 放上剪贴板，再让编辑框剪切 big。
原主人收到 WM_DESTROYCLIPBOARD 时销毁编辑框。能跑完的 cut destroy 都没有读回 OLD。
[Window/clip_left_open](../../tools/nt-answers/window/windows-2025.tsv) 另问打开窗口消失后再清空，答 1418，别的窗口能打开。
按微软 EmptyClipboard、WM_DESTROYCLIPBOARD、CloseClipboard，清空会通知原主人，关闭会让别的窗口能用剪贴板。

## 两个容易混的窗口

剪切时父窗口是旧内容的主人，编辑框是这次打开剪贴板的窗口。
原来先通知父窗口，再清空。中途编辑框被销毁，底座替它关上了剪贴板。回来再清空已经太迟，旧文字仍能粘回。
现在 [NT](../../base/crates/nt/src/clipboard.rs) 在打开记录里标出正在等答复的清空操作。
若打开窗口这时消失，同一把锁里就清掉旧内容、撤掉所有者、关上剪贴板。普通销毁仍保留已交付的内容。
清空编号随打开记录一起失效，防止旧回调误清重开后的新数据。
[宿主](../../base/crates/host/src/calls/clipboard.rs) 放锁后才发消息、发布内容和通知监听者。

[补丁 0538](../../base/wine-patches/0538-edit-clipboard.patch) 让两版控件在回调中销毁后停止操作剪贴板，避免重复关闭。
剪切和延迟粘贴要分开。下表按原卷记录父窗口收到的 EN_UPDATE、EN_CHANGE，两条总按此顺序来。7 是原控件号。

| 回调中销毁 | 第五版单行 | 第五版多行 | 第六版单行 | 第六版多行 |
|---|---|---|---|---|
| 清空时剪切 | 两条，7 | 32 位两条，7。64 位真机崩溃 | 无 | 无 |
| 延迟交字时粘贴 | 两条，7 | 无 | 两条，0 | 无 |

第五版多行剪切的 64 位真机行是 `crash c0000374`。底座按 32 位答卷发通知，两种位数都正常返回，64 位该行不计分。

## 无头单屏实测

起点 03a54e063。工作目录 Wine 缓存缺 0536、0537，先在两份 edit.c 上补齐，重编两种位数的 user32、comctl32_v6 做基线。
在同一基线上用 patch -F0 回放 0538，两份源文件与编译用的逐字相同。
[around.c](../../tools/nt-answers/edit/around.c) 传 0 跑同进程整卷，新参数 clipboard 只跑原卷的 cut、paste、pasteclip。
每个阶段单跑的 72 行都和本阶段整卷抽出的逐行一致。下表各列先 64 位再 32 位。

| 同进程题 | 改前 | 只改底座 | 加 0538 |
|---|---:|---:|---:|
| clipboard，72 行 | 64 / 64 | 66 / 66 | 69 / 70 |
| 0，696 行 | 659 / 658 | 661 / 660 | 664 / 664 |

两种位数各有六行变化，按答案里每行的出现次数核对，原先匹配的行全部保留。
[题单](../../tools/nt-answers/small.txt) 给独跑各加一个下限。无参数的整卷会开子进程，下限没改。
剩下两版单行 paste sel 都有差异。延迟交字期间改选后该怎样撤销，仍等 [latepaste](questions-for-windows.md#gap-ab221)。

[补题](../../tools/nt-answers/edit/clipgone.c) 直接清空、复制、剪切、粘贴各四种操作，设置不同的控件号 23。
两种位数各 16 行，逐字一致。回调里销毁、重开、放 NEW，原操作返回后仍能读回 NEW。以下仅为底座观察。
直接清空的返回值、错误码、各时点的序号和所有者[等真机回答](questions-for-windows.md#self-a-034b221)。

~~~text
Gone/empty_1 in=ep/4/+0 destroy=1 gone=--/0/+1 ret=0/1418 out=--/0/+1 text=-
Gone/cut_2 in=ep/4/+0 destroy=1 gone=--/0/+1 reopen=1 new=1 again=oo/1/+3 400/23 300/23 ret=0/1418 out=oo/1/+3 text=new
~~~

[嵌套题](../../tools/nt-answers/edit/nestedanywhere.c) 直接传组号 1、3、5、9、11，每组种子 1、2。
覆盖允许销毁的两版单行、多行和第五版多行 ANSI。两种位数共 20 次，每次 1500 步，全部答 `0 wrong`。

整理题目后重跑两种位数的 0 和 clipboard，四份输出与上轮逐字一致。
下方命令中除 around 外的 20 份相邻题都达到原下限，合计 2586 行。
包括换字通知、撤销、滚动、折行、组合框、焦点和激活。

## 沙盒外复验

沙盒里底座报「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
x86_64 宿主测试 `other_programs_hear_what_is_said` 在 `Ears::new()` 取不到 notifyd，未测通进程间通知。
其余剪贴板测试两架构各过 NT 35、宿主 23，默认略过两个计时测试。没有动系统剪贴板。

在备好 Wine、rt 和 night-tools 的验收副本根运行。会重编并换入两库。检查两个架构都能收到通知，
无参数 around 的两份得分能否也到 664，单跑剪贴板能否保持 69、70。另在隔离 Windows 上跑问题单的命令。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/clipgone.XXXXXX")
export KEAINIE_HOME
trap 'rmdir "$KEAINIE_HOME"' EXIT
for arch in x86_64 aarch64; do
    (cd base && cargo test --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- clipboard:: pasteboard:: --test-threads=1)
done
bash night-tools/dll.sh user32 comctl32_v6
bash night-tools/small.sh edit/around.c edit/undo.c edit/changeseen.c edit/scroll.c edit/scrollmargin.c edit/ends.c edit/hidden.c edit/relayout.c edit/comboitem.c edit/caret.c edit/breakproc.c focusgone.c activating.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 26 || bad != 0)}'
~~~
