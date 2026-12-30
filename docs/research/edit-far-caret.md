# 长行编辑框的滚动和选区（B221）

微软 [EM_SCROLLCARET](https://learn.microsoft.com/windows/win32/controls/em-scrollcaret) 要把插入符滚进视野。
标准编辑框答 [EM_POSFROMCHAR](https://learn.microsoft.com/windows/win32/controls/em-posfromchar) 时，横纵坐标各占一个 WORD。
[EM_CHARFROMPOS](https://learn.microsoft.com/windows/win32/controls/em-charfrompos) 能反过来问，插入符现在所在的点离哪个字最近。

在一行放一万个宽 8 像素的字。选到索引 9000 时，横坐标是 72000。原来在算该滚多少之前就取了低 16 位，只剩 6464。
于是滚过 6344 像素，插入符出现在 120。点到那里，命中的是索引 808。此时再按向下键，也落到下一行的第 808 列。
另一种情况是索引 4096。32768 被读成负数，明明该往右滚，结果还留在开头。

[补丁 0541](../../base/wine-patches/0541-edit-far-caret.patch) 改 user32 和 comctl32_v6 两份 edit.c。
从 ScriptStringCPtoX 取到的位置一直用 POINT 保存。画字、重画选区、横滚、按列换行、翻页、Home 和 End 都用同一对坐标。
组合输入位置也沿用这一对坐标，按 IMECHARPOSITION 交出客户区转屏幕后的点。只有答 EM_POSFROMCHAR 时打包。
因此原卷从外面看到的负数和回绕值可以保留，屏幕上的字、插入符和点中的字能相互对上。

## 大边距

[真 Windows 2025 的 scrollmargin](../../tools/nt-answers/edit/scrollmargin.windows-2025.txt) 两版 kind0 margins 30 9，
单行框宽 101，排版区宽 62。往左走到 33、32、31，首字横坐标依次为 −236、−236、−233。
原来分别为 −249、−241、−233。前两步目标已经落在左边距里，再按四分之一宽算会反向滚动。现在往左只允许减小滚动量。
原卷新增两行匹配，旧匹配均保留。多行框 kind1 和 kind2 零边距的四行还差一格，未改取整。

[hidden](../../tools/nt-answers/edit/hidden.windows-2025.txt) 的 single_auto 也差一个像素。
[margin](../../tools/nt-answers/edit/margin.windows-2025.txt) 的等宽字体高 −13，真机左右边距为 2、1，本机为 2、0。
在宽 60 的框里选到 14，本机首字为 −69，明确设 2、1 就变成 −70。保留本机字形度量，没在滚动公式里补这一点。

## 无头单屏实测

起点 4523d14e5，临时 Wine 源码先补齐 0536～0540，重编两库的两种位数作基线。
再在这份基线上用 patch -F0 回放 0541，逐文件 cmp 后重编。两轮都跑 [farcaret](../../tools/nt-answers/edit/farcaret.c)。
每轮 64 位和 32 位各 158 行，同轮两份逐字一致。下表各列按一种位数算，合并第五、第六版。
这些是本机一致性检查，[真机答案待收](questions-for-windows.md#self-a-037b221)。

| 检查 | 改前 | 改后 |
| --- | ---: | ---: |
| show 滚完反查，命中原来的索引 | 12/20 | 20/20 |
| show 在内存位图的第一行看到色差 | 18/20 | 20/20 |
| mark、reverse 选区两端正确，反查命中活动端，该侧画出选区底色 | 12/40 | 40/40 |
| 上下键和翻页换行后选区和命中都在原列 | 8/40 | 40/40 |
| back、home 回到开头 | 30/30 | 30/30 |
| 4100 行短字中滚到第 4096 行、在视野上方按 End、Home（行号从零起） | 2/6 | 6/6 |

~~~text
Far/v6_1_9000_show sel9000,9000 left-6344 caret120,0 hit808 ink1 mark0
Far/v6_1_9000_show sel9000,9000 left-6344 caret120,0 hit9000 ink1 mark0
Far/v6_1_9000_reverse sel8998,9000 left-6344 caret104,0 hit8998 ink1 mark1
~~~

24 道同进程原题，35 份，实得 5546，底 5546。题单把 scrollmargin 的 64 位下限从 30 提到 32。
另编 32 位，输出与 64 位逐字相同。hidden、caret、两份 scroll 都和改前一致。
around 传 0 在同进程跑，两种位数各 696 行，和基线一致，各对 664 行。
补题的 steps 两种位数各 444 行，逐字相同。以第五版高 −13、宽 77、无边框为例，从索引 15 跳到 5，
本机首字在 −24，插入符在 16。scrollmargin 真机卷是 −16 和 24。不同字号和宽度的分界还要看补题答案。

## 沙盒外复验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
未验证进程间交接、实屏和实际组合输入。下面在备有 Wine、rt 和 night-tools 的验收副本根运行，会重编并替换两库。
包含需另起子进程的 around 原卷，另外在一次性 Windows 桌面按[问题单](questions-for-windows.md#self-a-037b221)留卷。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1 SMALL_STRICT=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/farcaret.XXXXXX")
export KEAINIE_HOME="$w/home" TMPDIR="$w"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${w:?}"' EXIT
bash night-tools/dll.sh user32 comctl32_v6
bash night-tools/small.sh edit/around.c edit/break.c edit/breakansi.c edit/breakclass.c edit/breakproc.c edit/breakwalk.c edit/caret.c edit/changeseen.c edit/ends.c edit/hidden.c edit/items.c edit/lines.c edit/marginfont.c edit/marks.c edit/pairs.c edit/rect.c edit/relayout.c edit/scroll.c edit/scrollmargin.c edit/sequence.c edit/slash.c edit/softbreaks.c edit/undo.c edit/unit.c edit/wrap.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 41 || bad != 0)}'
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/edit/farcaret.c -lgdi32 -o "$w/$a.exe"
    for mode in far steps; do
        args=()
        if [ "$mode" = steps ]; then args=(steps); fi
        (cd "$KEAINIE_HOME" && timeout --foreground 45 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$w/$a.exe" "${args[@]}") |
            tr -d '\r' > "$w/$mode-$a.txt"
    done
done
cmp "$w/far-x86_64.txt" "$w/far-i686.txt"
cmp "$w/steps-x86_64.txt" "$w/steps-i686.txt"
test "$(grep -c '^Step/' "$w/steps-x86_64.txt")" = 444
awk '
/^Far\// {
    n++
    split($1, key, "_")
    k=key[3]+0
    op=key[4]
    if (op=="sel" || op=="below") next
    if (op=="show" && $6!="ink1") bad++
    if ((op=="mark" || op=="reverse") && $7!="mark1") bad++
    if (op=="down" || op=="next") k+=10002
    if (op=="back" || op=="home") k=0
    if (op=="reverse") k-=2
    if (op=="end") k=k*4+2
    if (op=="above") k=k*4
    if (op=="visible") k=k*4+1
    if ($5!="hit" k) bad++
    if (op=="mark" && $2!="sel" (k-2) "," k) bad++
    if (op=="reverse" && $2!="sel" k "," (k+2)) bad++
    if (op!="mark" && op!="reverse" && $2!="sel" k "," k) bad++
}
END {print n, bad+0; exit (n!=158 || bad!=0)}' "$w/far-x86_64.txt"
~~~
