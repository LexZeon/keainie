# 横滚后删字通知里的重选和撤销（B221）

真 Windows 2025 的 [nested 答卷](../../tools/nt-answers/edit/nested.windows-2025.txt) 同时记录父窗口收到的通知、
每一步的字数和选区、操作结果、再撤销两次后的文字。下列差异都来自这一份答卷。
[题目](../../tools/nt-answers/edit/nested.c) 的 delscroll 把 60 点宽的框滚到第 14 格，再把插入点移回第 3 格，按 Delete。
初始文字为 `hello big world`。400、300、601、501 分别是更新、改变、横滚和超限。圆括号标出回调里的通知，点是回调动作结束。

## 第五版单行框

第一次删字后剩下 `helo big world`。父窗口在更新或改变时重选，真机等改变通知返回，再删新选区。
比如 sel14 在更新时选中位置 1 到 4 的 `elo`，第一轮改变时仍能读到这三个字，第二轮更新时才消失。
对照前后两行，撤销恢复的文字和选区也不同。

~~~text
v5 line delscroll 1 sel14: 400:14,3,3 . 300:14,1,4 =1 "helo big world" 1,4 m1 u1 n1 | undo "hello big world" 3,4 m1 u1 n1 | undo "helo big world" 3,3 m1 u1 n1
v5 line delscroll 1 sel14: 400:14,3,3 . 300:14,1,4 400:11,1,1 300:11,1,1 =1 "h big world" 1,1 m1 u1 n1 | undo "helo big world" 1,4 m1 u1 n1 | undo "h big world" 1,1 m1 u1 n1
~~~

| 回调动作 | Delete 结束时 | 再撤销一次 |
|---|---|---|
| sel14、反选 sel41 | h big world | helo big world，选 1 到 4 |
| copy，选前两字并复制 | lo big world | helo big world，选 0 到 2 |
| undo，恢复刚删的 l 并选中它 | helo big world | hello big world，选 3 到 4 |

[0546](../../base/wine-patches/0546-edit-delete-selection.patch) 在 user32 的按键处理里记住改字次数、位置和被删的字，
不跨通知保留缓冲区指针。回调后重读选区，正文只改过一次时沿用清除选区的操作，再检查只读。
若多改了一次，只在插入记录为一个字、原位置又选中了原字时继续。这个判断用可见结果识别撤销，
不能区分程序另行插入同一个字再选中的情况。销毁、只挪光标和整段换成新正文后不追加删除。
第二轮通知里再选也不会形成循环。只处理第五版已横滚的单行框、没有原选区且没按修饰键的 Delete。
backscroll、clear、第六版单行和多行的对照保留原处理。

## 第六版多行框

同一题的 delscroll 1 undo 和 backscroll 1 undo，父窗口在更新时撤销删除。第五版先横滚，再放回旧字。
第六版横滚时已能看到恢复的 15 个字。下列两行是第六版改动前后。

~~~text
v6 multi delscroll 1 undo: 400:14,3,3 (601:14,3,3 (400:15,4,4 (300:15,4,4 . 300:15,3,4 =1 "hello big world" 3,4 m1 u1 n1 | undo "helo big world" 3,3 m1 u1 n1 | undo "hello big world" 3,4 m1 u1 n1
v6 multi delscroll 1 undo: 400:14,3,3 (400:15,4,4 (601:15,4,4 (300:15,4,4 . 300:15,3,4 =1 "hello big world" 3,4 m1 u1 n1 | undo "helo big world" 3,3 m1 u1 n1 | undo "hello big world" 3,4 m1 u1 n1
~~~

comctl32_v6 的撤销分两步。撤销输入要先选中准备删的字，保留这一步的滚动，依据是 typescroll 1 undo。
恢复删除的字时只设插入位置，交给插字更新和最后选区定位去滚。undo 2 size 在第一步后缩窄窗口，也少了一次过早的横滚。
sendfull 2、3 size 受字数上限约束，旧字没放回去，在第二次超限通知后才按选区滚。

## 同进程实测

从 e4fcdce37 开始。备份工作目录里的 Wine 缓存和 rt，给两份 edit.c 补齐 0536～0545，作为改动前的底座。
新补丁以 `patch -F0 -p1` 回放，两份源码均与改动稿逐字相同。前后都用 `make -j3` 重编两个库的两种位数，去掉调试信息后换入 rt。
单屏、无窗口。用 [nested.c](../../tools/nt-answers/edit/nested.c) 的 PART=1～4 分段，分别传 0、2320、4640、6960 在同进程跑。
对照原卷，先核每行题号和次序，再比整行。两种位数各自改动 13 行，原来对上的行全部保留。

| 部分 | 64 位 | 32 位 |
|---|---|---|
| 第五版单行 | 2302 → 2310 | 2302 → 2310 |
| 第五版多行 | 2293 → 2293 | 2293 → 2293 |
| 第六版单行 | 2310 → 2310 | 2310 → 2310 |
| 第六版多行 | 2288 → 2293 | 2288 → 2293 |
| 整卷 | 9193 → 9206/9280 | 9193 → 9206/9280 |
| delselect 分卷 | 851 → 864/864 | 851 → 864/864 |

分卷只传 delselect，取前 3 条通知的删字、退格和清除，对照多行撤销、缩窄和限长回退。
两种位数的分卷各与整卷对应行逐字相同。[小题下限](../../tools/nt-answers/small.txt) 增列分卷，上调第 1、4 段。
整卷还差 74 行，其中 57 行是真机崩溃。其他差异含粘贴超限时销毁、多行删字时销毁和竖滚通知。

## 回调和边界

- [deleteagain.c](../../tools/nt-answers/edit/deleteagain.c) 两种位数都用 MinGW-w64 的 `-std=c11 -Wall -Wextra -Werror -O1 -static` 编过。
  all 两种位数各 192 行，改动前后各自逐字一致。前后有 16 格变化，均在第五版横滚后、按键前没有选区的组。
  只读、换字后重选都没有追加删除，第二次选区仍保留，第二轮通知里销毁成功各 4 次。
- 例如底座的 Del/48，先滚到 14 再选 3，按键前首字在 −9，插入点在 15，已经滚回来一部分。
  Del/52 整段换字后是 `=1 replacement/1,4/u0`，两个撤销也都保留 replacement。
  补题不涉及系统剪贴板。真实 Windows 在没横滚、原先有选区、连续重选、换正文等情况下的处理还要采样。
- vertical 首次输出截短了行尾，扩充记录缓冲区后重编重跑，恢复出来的文字核全。两种位数各 16 行一致。
  Vert/0 和 Vert/8 中底座第五版先把首行号从 3 改到 0，第六版先报文字已恢复再竖滚。
  滚动共用一条路径，竖滚还没有真机答卷，不能凭此确认顺序正确。
- [nestedanywhere](../../tools/nt-answers/edit/nestedanywhere.c) 直接传组号 0、1、2、3、8、9、10、11 和种子 1、2。
  两种位数合计 32 次，每次 1500 步，均答 `0 wrong`，含允许销毁的组。
- small.sh 单份串行并检查退出状态。caret、changeseen、comboitem、ends、hidden、limit、relayout、scroll、scrollmargin、sequence、undo，
  按份数、实得、下限、未过底份数汇总为 `18 2861 2861 0`。
- Wine 源文件两份、对象文件四份、未剥离的库四份和 rt 四份均还原，与开始时的备份逐字相同。

## 沙盒外复验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
带子进程的原跑法和 notifyd 在验收副本里验。以下从备有 night-tools、Wine 构建缓存和 rt 的副本根运行，会重打补丁、替换两个库。
Windows 另跑[补问](questions-for-windows.md#self-a-042b221)。实屏没有测。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/delselect.XXXXXX")
export KEAINIE_HOME="$w/home" TMPDIR="$w"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${w:?}"' EXIT
for a in x86_64 aarch64; do
    (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-host --lib -- pasteboard:: --test-threads=1)
done
bash night-tools/dll.sh user32 comctl32_v6
bash night-tools/small.sh edit/nested.c edit/nestedanywhere.c edit/nestedrandom.c edit/sequence.c edit/undo.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 23 || bad != 0)}'
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/edit/deleteagain.c -luser32 -lgdi32 -o "$w/$a.exe"
    for mode in all vertical; do
        (cd "$KEAINIE_HOME" && timeout --foreground 50 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$w/$a.exe" "$mode") |
            tr -d '\r' > "$w/$a-$mode"
    done
    test "$(wc -l < "$w/$a-all")" -eq 192
    test "$(wc -l < "$w/$a-vertical")" -eq 16
done
for mode in all vertical; do
    cmp "$w/x86_64-$mode" "$w/i686-$mode"
    cat "$w/x86_64-$mode"
done
~~~
