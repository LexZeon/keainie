# 多行编辑框删行后怎样补齐末页（B221）

真 Windows 2025 的 [nested 答卷](../../tools/nt-answers/edit/nested.windows-2025.txt) 有两种进入竖滚回调的办法。
[原题](../../tools/nt-answers/edit/nested.c) 给多行框放六行字，每页能放两行。scrollcaret 选到末尾，要求看到插入符。
linescroll 只向下滚两行。父窗口在第一次竖滚中选中开头的 `one\r\n`，发 WM_CLEAR。
下列是第五版控件的通知段，第六版次序相同。602 是竖滚，400 是更新，300 是改变。
冒号后是字数、选区起点、终点。左括号标记回调内收到的通知，点表示回调动作完成。

~~~text
v5 multi scrollcaret 1 clear5: 602:32,32,32 (602:27,0,0 (400:27,0,0 (602:27,0,0 (300:27,0,0 .
v5 multi linescroll 1 clear5: 602:32,6,9 (400:27,0,0 (602:27,0,0 (300:27,0,0 .
~~~

滚到底后删首行，更新前后各有一次竖滚。只滚两行再删，更新后才有竖滚。
[around](../../tools/nt-answers/edit/around.windows-2025.txt) 的 unseen back 和 unseen delete 也滚到底，
再到开头附近删一个字，没少一行，次序是 400、602、300。三个例子中最后一次竖滚都让选区可见。

## 改动

[0548](../../base/wine-patches/0548-edit-last-page.patch) 改 user32 和 comctl32_v6 两份 edit.c。
多行框删字并重排以后，用现有行数减去一页能放的行数，最小取零。首行比它大才往上滚。
这时父窗口已经能读到删后的文字和选区。滚动条或竖滚通知里销毁窗口，就停下这次操作。
旧重画区以滚动前的首行为原点，移动后让更新重画整个客户区。更新返回后再按当前选区跟滚。
普通删字、替换的删除阶段和撤销插入都走同一处。整段 WM_SETTEXT、单行框和插字路径不变。

## 单屏无头复测

起点 40f55516d。x86_64 调试版底座，临时 Wine 源码补齐 0536～0547，重编两库的 64 和 32 位版本作基线。
再用 `patch -F0` 回放 0548，两个文件都和生成补丁时的副本逐字一致。先试整卷直跑，55 秒超时，
随后都按原题 PART=1～4 分编，依次传 0、2320、4640、6960，每批在同一进程跑 2320 格。
[题单](../../tools/nt-answers/small.txt) 增加 vertical，只取两版多行框的 scrollcaret、linescroll，共 464 行。
按原顺序比对正文、选区、通知和两次撤销。两种位数共用同一份真机卷。带子进程的原题保留旧下限。

| nested 每种位数 | 改前 | 改后 | 行数 |
|---|---:|---:|---:|
| vertical | 462 | 464 | 464 |
| 第五版单行 | 2311 | 2311 | 2320 |
| 第五版多行 | 2306 | 2307 | 2320 |
| 第六版单行 | 2311 | 2311 | 2320 |
| 第六版多行 | 2293 | 2294 | 2320 |

两种位数各 9221→9223/9280。按位置逐行比较，只变了两版的 scrollcaret 1 clear5，原匹配全保留。
余下 57 行真机记的是 crash，底座有正常输出。两轮的分卷都与相应整卷抽出的行逐字一致。

## 首行和选区的补题

[新题 lastpage](../../tools/nt-answers/edit/lastpage.c) 直接清除选区，记录每次通知时的首行 y、行数 n、字数 l 和选区。
原答卷只给了通知次序，以下首行、回调动作和控件重建结果都是底座实测，[待真机核对](questions-for-windows.md#self-a-044b221)。

~~~text
Page/66 v5 view2 cut1 mode0 y4,n6,l32,0-5 400 y4,n5,l27,0-0 602 y0,n5,l27,0-0 . 300 y0,n5,l27,0-0 = y0,n5,l27,0-0 [two..three..four..five..six] undo y0,n6,l32,0-5 [one..two..three..four..five..six]
Page/66 v5 view2 cut1 mode0 y4,n6,l32,0-5 602 y3,n5,l27,0-0 . 400 y3,n5,l27,0-0 602 y0,n5,l27,0-0 300 y0,n5,l27,0-0 = y0,n5,l27,0-0 [two..three..four..five..six] undo y0,n6,l32,0-5 [one..two..three..four..five..six]
Page/67 v5 view2 cut1 mode1 y4,n6,l32,0-5 602 y3,n5,l27,0-0 . 400 y3,n5,l27,27-27 300 y3,n5,l27,27-27 = y3,n5,l27,27-27 [two..three..four..five..six] undo y0,n6,l32,0-5 [one..two..three..four..five..six]
Page/71 v5 view2 cut1 mode5 y4,n6,l32,0-5 602 y3,n5,l27,0-0 . = gone new y0,n1,l5,0-0 [fresh]
~~~

- 第 66 格首行从 4 退到 3，再跟随选区回到 0。第 67 格父窗口在第一次竖滚里选到末尾，首行留在 3。
  第 71 格父窗口销毁原框，再以相同编号建框。原操作返回，新框仍是 fresh。
- 每种位数 240 格，分别比较改前改后输出。40 个不干预的对照中，24 个要提前滚，余下 16 个不需要。40 个撤销后都恢复原文。
  算上回调里重选、换字、再删、撤销和销毁，更新时首行大于末页首行的次数各 150→0。两种位数各重建 38 次，新字都在。
- 146 格有变化，其中 144 格在外层删字后就要滚。另两格是 27、147，开始只滚两行，先删末行，
  更新后跟随选区滚到第 3 行（从零起）。这次竖滚里再清掉首行，新的末页从 2 开始。只有内层更新前需要补滚。

[scroll](../../tools/nt-answers/edit/scroll.windows-2025.txt) 的 multi_none 还有四行差异。
不自动竖滚时连按五次向下、End、两次退格，真机插入符回到 (8,32)，底座仍在框外。
补题 keys 在底座记录到第 5 次向下选区在 39，End 到 67，两次退格后为 65，删的是末行最后两个字。
原卷没记真机每步的选区，不能判定是向下还是 End 停得不同。未改键盘处理。keys 每种位数 120 行，改前改后相同。

## 相邻题和构建

- around 的 focus、full、clipboard 分卷，64 位各 96、62、71 行，32 位 96、70、72 行，均过底。
- nestedanywhere 的多行组 2、3、4、5、10、11，各取种子 1～4，两个位数共 48 批。
  每批 1500 步，均与 nestedanywhere.expected.txt 的相应行一致，答 `0 wrong`。
- breakproc、caret、changeseen、comboitem、ends、hidden、limit、relayout、scroll、scrollmargin、sequence、undo
  串行跑 20 份，按份数、实得、下限、未过底份数汇总为 `20 3641 3641 0`。Wine 和 rt 还原，14 件 cmp 与备份一致。
- 根和 base 的 `cargo fmt --all --check` 通过。底座分别以 x86_64-apple-darwin、aarch64-apple-darwin 跑
  `cargo clippy -j 3 --locked --all-targets --target <目标> -- -D warnings`，都通过。
  窗口、队列、绘制、键鼠、滚动等相关单测，NT 各 301，宿主 129、128，window_calls 各 6 通过。
  忽略四个手动计时项和独立盘符题。x86_64 的 windows 除 stage_*、idle_window、placement_cost 外均过。

~~~text
test result: ok. 59 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 29.02s
~~~

## 沙盒外复验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未测子进程续跑和实屏。
下列命令在有 night-tools、Wine 构建缓存和 rt 的一次性验收副本根执行，重打补丁，会换掉副本里的两个库。
竖滚分卷已计入 35 份。核对每一份都过底，再单独保存补题核对两种位数。

~~~bash
set -eo pipefail
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=3 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/page.XXXXXX")
export KEAINIE_HOME="$w/home" TMPDIR="$w"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${w:?}"' EXIT
bash night-tools/dll.sh user32 comctl32_v6
(cd base && cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$w/"
SMALL_JOBS=1 SMALL_STRICT=1 SMALL_COUNT=1 bash tools/nt-answers/small.sh "$w/keainie-base" "$PWD/rt" "$w/small" edit/{nested,nestedanywhere,around,scroll,scrollmargin,sequence,undo}.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 35 || bad != 0)}'
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/edit/lastpage.c -luser32 -lgdi32 -o "$w/$a.exe"
    for mode in all keys; do
        (cd "$KEAINIE_HOME" && timeout --foreground 55 "$w/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$w/$a.exe" "$mode") |
            tr -d '\r' > "$w/$a-$mode.txt"
    done
    test "$(wc -l < "$w/$a-all.txt")" -eq 240
    test "$(wc -l < "$w/$a-keys.txt")" -eq 120
done
for mode in all keys; do cmp "$w/x86_64-$mode.txt" "$w/i686-$mode.txt"; done
grep '^Page/66 ' "$w/x86_64-all.txt"
~~~
