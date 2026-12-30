# 多行编辑框的双向文字定位（B221）

[真 Windows 2025 的 breakproc](../../tools/nt-answers/edit/breakproc.windows-2025.txt) 把希伯来文、空格、拉丁字母和数字放在同一个多行编辑框里。
[原题](../../tools/nt-answers/edit/breakproc.c) 从第 0 个字起记录 24 个坐标，再从左往右每隔 6 点问一个字符索引。
两版控件在七种宽度下都能看到，逻辑上的第一个字和屏幕上最左边的字可以不同。

| 排版宽度 | 第 0 个字的横坐标，改前 → 改后 | 横坐标 0 命中的索引，改前 → 改后 |
| --- | ---: | ---: |
| 24、36、48、60 | 0 → 24 | 0 → 3 |
| 72、84 | 0 → 64 | 0 → 8 |
| 96 | 0 → 88 | 0 → 11 |

以 48 为例。第一行三个希伯来字母加空格，四个起点是 24、16、8、0。第二行从索引 4 起，起点在 32。
第三行混排，索引 11 的空格位置是 0，接着的拉丁字母在 24。从右往左这段的末尾与下一段的开头并不重合。
因此只在每行开头用首字前沿，行内保留前一字的后沿。

## 改动

[0540](../../base/wine-patches/0540-edit-bidi-edge.patch) 同时改 user32 和 comctl32_v6，依据是上面七组的 pos 和 from。

- EM_POSFROMCHAR 过去在行首问第 −1 个字的后沿，排版库报错后横坐标一直是初值 0。现在非空行用第 0 个字的前沿，空行不用查。缩进、滚动量和排版区的原点仍在最后一起算。
- EM_CHARFROMPOS 过去把最左一点也当作行外。现在排版区内扣完缩进和滚动量，横坐标正好为 0 也交给排版库。查询失败时沿用行首，避免读未写的索引。Home 原先借左边界取逻辑行首，改为向左再退一点，保留原有取法。
- 重排后，原来拿第一处改动所在行的首字位置当重画区的左界。首字移到右边后，这样会漏掉左边的字。现在从排版区左边算起，首行和后面的行合成一个矩形，至少覆盖改动的第一行。实际绘制仍用原来的排版原点。

## 实测

工作树起点 941d9fd9a。临时 Wine 目录缺 0536～0539，先按顺序补上，重编 user32、comctl32_v6 的两种位数作基线。
两种位数的 breakproc 都按同一份真机卷计，390 行非空，改前各对 366 行，改后各对 380 行。逐行核过旧匹配，没有少。
每种位数下，第五、第六版各修正 25 个坐标和 7 个命中。余下十行是插字后断词回调的记录，第五版 7 行、第六版 3 行。
折行位置相同，回调起止范围还等 [wordrange](questions-for-windows.md#gap-ab221)。两份验收下限都提到 380。

在单屏、无头环境下串行跑 25 题、41 个跑法，开启 SMALL_STRICT，合计 7203 行，底为 7176 行，逐份都过底。
多出的 27 行来自 around 的两份整卷，未计作这次的改进。另把补丁重新打到两份基线源码，逐字节比较和编译用的相同。

[补题 bidiedge](../../tools/nt-answers/edit/bidiedge.c) 两种位数各 48 行，输出一致。左边界平移到 5，混排首字也从 64 移到 69，
点在 5 仍是 8，Home 回到 0。换字后排版区左侧问的两个点都要重画。这里只看重画区，未核 Mac 窗口实际像素。

~~~text
Edge/v5_mixed_2 rect=5,72 lines=0:69,9:21, caret=69,0 hit=0,8,8, home=0 dirty=1,1 new=69
Edge/v6_blank_0 rect=0,48 lines=0:0,2:24,7:0,9:0, caret=0,0 hit=ffffffff,0,0, home=20002 dirty=1,1 new=8
~~~

补题还没有真 Windows 答案。单行框仍按旧规则取位置。带元音点的希伯来文首字在 0，阿拉伯文左边相邻两点的命中为 7 和 5。
不能拿两种位数相同当成真机依据。见[待问项](questions-for-windows.md#self-a-036b221)。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，没有验跨进程。

## 沙盒外复跑

在备好 night-tools、Wine 和 rt 的干净验收副本根执行。串行比对原题，再看补题。Windows 编法在待问项里。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
export SMALL_STRICT=1 SMALL_JOBS=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/bidiedge.XXXXXX")
export KEAINIE_HOME="$w/home" TMPDIR="$w"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${w:?}"' EXIT
bash night-tools/dll.sh user32 comctl32_v6
bash night-tools/small.sh edit/around.c edit/break.c edit/breakansi.c edit/breakclass.c edit/breakproc.c edit/breakwalk.c edit/caret.c edit/changeseen.c edit/ends.c edit/hidden.c edit/items.c edit/lines.c edit/marginfont.c edit/marks.c edit/pairs.c edit/rect.c edit/relayout.c edit/scroll.c edit/scrollmargin.c edit/sequence.c edit/slash.c edit/softbreaks.c edit/undo.c edit/unit.c edit/wrap.c |
 awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 41 || bad != 0)}'
for a in x86_64 i686; do
 "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/edit/bidiedge.c -lgdi32 -o "$w/$a.exe"
 (cd "$KEAINIE_HOME" && timeout --foreground 45 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$w/$a.exe") | tr -d '\r' > "$w/$a.txt"
 test "$(grep -c '^Edge/' "$w/$a.txt")" = 48
done
cmp "$w/x86_64.txt" "$w/i686.txt"
cat "$w/x86_64.txt"
~~~
