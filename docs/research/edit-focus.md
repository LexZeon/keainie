# 编辑框获焦时的上色和通知（B221）

真 Windows 2025 [64 位](../../tools/nt-answers/edit/around.windows-2025.txt)和 [32 位](../../tools/nt-answers/edit/around.windows-2025-32.txt)
的 `v6 line focuscolor` 都先有 color，后有 100/7（控件 7 的 EN_SETFOCUS）。父窗口在问颜色时选中 1 到 3，
这条通知里看到的就已经是 1 到 3。若在那时改字，先收到 400、300（EN_UPDATE、EN_CHANGE）。
第五版单行也一样。两版多行在这组操作里都不问颜色。这里的控件都可见。

[0537](../../base/wine-patches/0537-comctl32-edit-focus.patch) 改第六版编辑框。
原来只在通知以后请求重画，父窗口就错过了改字和选区的机会。
现在可见单行框标出选区后直接用已有的绘制过程画一次。临时取客户区 DC，用完交还，仍保留原来的主题边缘和后续重画。
问颜色时沿用 WM_CTLCOLOREDIT 和 WM_CTLCOLORSTATIC 选择规则。回来再看控件还在不在，按当时的行高、选区建插入符。
回调中已经销毁的，不给它建插入符，仍以保存的控件号通知父窗口。

## 核对

起点 cd3b27399。用工作目录现成的 Wine 源树和构建目录，make -j3 只重编 comctl32_v6 的两种位数。
对修改前的 edit.c 用 patch -F0 回放，和实际编译的文件 cmp 相同。无头、单屏、独立的测试家和剪贴板。
[around.c](../../tools/nt-answers/edit/around.c) 新增 focus 参数，只跑原来的三组焦点操作，既不动剪贴板，也不启动子进程。
按控件版本和单行、多行分四组。每组八种动作，分别在获焦、失焦、问颜色时试一次。单跑改前和原卷抽出的 96 行逐字一致。

| 同进程跑法 | 64 位改前 | 64 位改后 | 32 位改前 | 32 位改后 |
|---|---:|---:|---:|---:|
| focus，96 行 | 88 | 96 | 88 | 96 |
| 0，696 行 | 651 | 659 | 650 | 658 |

两种位数整卷各只有第六版单行 focuscolor 的八行变了。按原答案的重复次数比，原有匹配行没有丢。
[small.txt](../../tools/nt-answers/small.txt) 只给 focus 加两份 96 行下限。
整卷不给参数会开子进程，沙盒里报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，原下限保留。
剪贴板延迟交字时改选、单行横滚位置和真机本身崩溃的几行仍不同。
下面是两种位数相同的改后输出。

~~~text
v6 line focuscolor sel: color . 100/7:15,1,3,m0 focus edit caret edit =0 "hello big world" 1,3 m0 u0 n1
v6 line focuscolor away: color (200/7:15,0,0,m0 . 100/7:15,0,0,m0 focus other caret edit =0 "hello big world" 0,0 m0 u0 n1
v6 line focuscolor destroy: color (200/7:15,0,0,m0 . 100/7:0,0,0,m0 focus edit caret none =0 gone
~~~

[嵌套题](../../tools/nt-answers/edit/nestedanywhere.c) 直接给参数 8、9（第六版单行，8 不销毁，9 允许销毁），
每组跑种子 1 到 4，两种位数共 16 次，每次 1500 步，全部答 `0 wrong`。
[补题](questions-for-windows.md#self-a-033b221) 两种位数各 20 行，本机逐字一致。plain 在 EN_SETFOCUS 时读到父窗口给的颜色。
原卷 away 转给按钮，插入符留在原框。补题 other 转给另一个编辑框，本机也留在原框，是否该这样待真机回答。
隐藏、只读等分支和确切绘制时机也待核。没有把本机补题结果当真机答案。

## 相邻题和外验

按 [small.txt](../../tools/nt-answers/small.txt) 逐份核下限，以下 22 份合计 2965 行，均达原底。数字按 64、32 位列，只有一个数的是只跑 64 位。

| 题 | 行数 |
|---|---|
| activating、focusgone | 各 185、各 11 |
| edit/breakproc、changeseen、comboitem | 各 366、各 138、各 414 |
| edit/caret、ends、hidden、scrollmargin | 52、72、16、30 |
| edit/relayout、scroll | 各 16、各 16 |
| edit/sequence、undo | 188/191、64/60 |

在带 night-tools、Wine 和 rt 的验收副本根运行。第一步会换入两种位数的第六版公共控件。
脚本逐行检查达底，另看两份不带参数的 around 是否也能到 659、658。实屏再看键盘换焦点时选区和插入符是否留在前一框。
真机补题另见[问题单](questions-for-windows.md#self-a-033b221)。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
mkdir -p "$CARGO_TARGET_DIR"
KEAINIE_HOME=$(mktemp -d "$CARGO_TARGET_DIR/focus.XXXXXX")
export KEAINIE_HOME
trap 'rmdir "$KEAINIE_HOME"' EXIT
bash night-tools/dll.sh comctl32_v6
bash night-tools/small.sh edit/around.c focusgone.c activating.c edit/comboitem.c edit/ends.c edit/hidden.c edit/relayout.c edit/scroll.c edit/scrollmargin.c edit/undo.c edit/caret.c edit/changeseen.c edit/sequence.c edit/breakproc.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 26 || bad != 0)}'
~~~
