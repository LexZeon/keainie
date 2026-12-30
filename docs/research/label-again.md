# 列表的改名通知里再改下一行（B139⑮）

微软《LVN_BEGINLABELEDIT》允许程序在开始通知里取得编辑框并装子类。《LVN_ENDLABELEDIT》由程序决定是否接受这一项的新文字。
《LVM_EDITLABEL》《LVM_GETEDITCONTROL》分别返回打开的编辑框和当前编辑框。《DestroyWindow》《WM_NCDESTROY》说明窗口何时收尾。
真 Windows 的 [ansiold](../../tools/nt-answers/ansiold/windows-2025.tsv) 中 Label 四行验过普通改名。
这些依据没有规定嵌套请求一定成功。[补题](questions-for-windows.md#self-a-009b139)另问真机。

## 旧框收尾时发生了什么

[0523](labelgone.md) 让编辑框外面的子类收到销毁通知。本轮复查它接回去的列表改名流程，发现两处旧问题。

- 第一行改为 x。程序在结束通知里打开第二行，拿到一扇仍存活的编辑框。外层通知一返回，列表就把当前编辑框和行号清了。第二行改为 y 再按回车，编辑框关了，列表没发第二次结束通知，文字仍是 b。
- 程序在通知里销毁列表，WM_NCDESTROY 会清掉窗口里那一格并释放列表数据。结束通知返回后，旧代码先往这块数据写三次，随后才检查窗口，程序拒绝改名时甚至不检查。开始通知返回允许时也会接着读旧数据，实测返回了已失效的句柄。未观察到崩溃，未用内存检查器。

[0524](../../base/wine-patches/0524-comctl32-list-edit-notify.patch) 先核对原列表的数据指针。列表还在，恢复进通知前的开关，只清与本次句柄相符的编辑记录。取字、调整位置和转焦点也可能回到程序里，回来再查。若只销毁了编辑框，连同已失效的引用一起清掉。保留原先决定能否打开编辑框的逻辑和接受、拒绝第一行的处理。

## 同进程实测

起点 61afa7a95。用工作目录已有的 0523 源码副本重放 0524，和改后文件 cmp 一致。用 make -j3 编 comctl32、comctl32_v6 各两种位数，去调试信息后换进 rt。每批单独建测试家，无头、单屏。
[新题](../../tools/nt-answers/labelagain.c)按默认版和第 6 版、32 和 64 位、LVM_EDITLABELA 和 W、拒绝和允许第一行各跑一次。每种情形 16 组，四份输出逐字相同。下表按底座回归条件计，未当作真机分数。

| 通知里的动作 | 观察条件 | 改前 | 初稿 | 最终 |
|---|---|---:|---:|---:|
| 结束时打开第二行 | 新框仍是当前框，两次结束通知，结果 ay 或 xy | 0 | 16 | 16 |
| 开始时只关编辑框 | 列表还在，返回空，查不到旧框，原文 ab | 8 | 0 | 16 |
| 开始时关列表 | 列表已销毁，返回空，无结束通知 | 8 | 16 | 16 |
| 结束时关列表 | 已收到一次结束通知，列表销毁后正常返回 | 16 | 16 | 16 |

初稿发现框不在就直接返回，连原来否决时会清掉的句柄都留下了。补测后改为只清同一个框。
以下每对先旧后新。second 三位依次为打开成功、外层返回后仍在、能从列表查到。left 是最后是否仍能查到编辑框。

~~~text
LabelAgain/W_next_1	acted=1 list=1 first=1 second=110 notify=2/1 left=0 rows=xb
LabelAgain/W_next_1	acted=1 list=1 first=1 second=111 notify=2/2 left=0 rows=xy
LabelAgain/A_edit_1	acted=1 list=1 first=1 second=000 notify=1/0 left=1 rows=ab
LabelAgain/A_edit_1	acted=1 list=1 first=0 second=000 notify=1/0 left=0 rows=ab
LabelAgain/W_begin_1	acted=1 list=0 first=1 second=000 notify=1/0 left=0 rows=--
LabelAgain/W_begin_1	acted=1 list=0 first=0 second=000 notify=1/0 left=0 rows=--
~~~

[旧题](labelgone.md)新旧原始输出逐字相同。两版两种位数 labelgone 各 48/48。按 small.sh 的方法去回车、逐行取交集，
ansiold 各 295（Label 各 4/4），procinner 64 位 380、32 位 372，ansilayer 各 288，低于登记的 289。18 行差异都在 [known](../../tools/nt-answers/ansilayer/known)，没改下限。

沙盒拒绝跨进程放句柄。未验跨进程、实屏、通知中删行或调序、树控件的嵌套改名。按 [labelgone 的命令](labelgone.md#在有-rtmingw-和夜间脚本的-mac-工作树复测)复测时保留 labelgone.rc，只把 labelgone.c 换成 labelagain.c。
