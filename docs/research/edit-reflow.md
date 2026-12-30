# 多行编辑框插字后从哪行重排（B221）

真 Windows 2025 的 [sequence](../../tools/nt-answers/edit/sequence.windows-2025.txt) 和 [32 位卷](../../tools/nt-answers/edit/sequence.windows-2025-32.txt)
在每步之后都问文字、选区、修改标记、能否撤销、行数和父窗口收到的通知。第五、第六版的 sc4 r10 都有下面这三步。

| 操作 | 文本 | 真机行数 | 改前 | 改后 |
|---|---|---:|---:|---:|
| 用 EM_REPLACESEL 插入一个 LF | `\n` | 2 | 2 | 2 |
| 打 f | `\nf` | 2 | 1 | 2 |
| 打 d | `\nfd` | 2 | 1 | 2 |

s4 r12 不开自动滚动，末尾 LF 后打 g 也保留两行。sc4 r2 先输入 c 和回车，另插一个 LF 后为三行，撤销回两行。
第五版原来会把它当成整串里的 CRLF 加 LF，只剩两行。
[ends](../../tools/nt-answers/edit/ends.windows-2025.txt) 的 s1 和 s7 则是一次设入整串，`a\nb` 只有一行，`ab\ncd\n` 只有两行。

[0542](../../base/wine-patches/0542-edit-reflow.patch) 改 user32 和 comctl32_v6 的行表更新。
原来每次改字都会退到前一行再排，末尾 LF 后多了字，就把它当成行内的 LF。
现在纯插入时保留前面已经由 LF 结束的行。第五版也保留已有的 CRLF 行。删除、改变排版宽度和重设全文仍走原路。

## 自定义断词

[breakproc](../../tools/nt-answers/edit/breakproc.c) 先排好一段话，在索引 5 插 x。
[真机卷](../../tools/nt-answers/edit/breakproc.windows-2025.txt) 的 proc_word_40 原行首是 0、5、9、14、19、24。
插入后变成 0、5、10、15、20、25。旧的 9 加一恰好就是新的 10，原来排到这里就复用了后面几行。
但程序拿到的是改过的全文，后面每个折点都可能受这一个 x 影响。

- 排版宽 40，前一行正好排满。第五版从插字这行开始问，第六版还问前一行。proc_never、here、far、back2 也有同样的版本差异。
- 两版在 40、64、88 三种宽度下都继续问到这一段的最后一个折点。现在纯插入且程序指定断词函数时，遇到自动折行就继续往下排。没有自定义断词的仍可提前复用。
- [nestedanywhere](../../tools/nt-answers/edit/nestedanywhere.c) 的断词回调里可能换字或销毁窗口。连续两次问分隔符再问词首，每次回来先核对行表是否已被重建。丢弃旧排版时，也不再拿旧位置继续问。

## 无头单屏实测

起点 3ab29f7ab。工作目录的 Wine 缓存先补 0536～0541。按原顺序用 patch -F0 回放，0542 的两份 edit.c 和修改稿逐字相同。
前后各重编两种位数的 user32、comctl32_v6，换进 rt 后串行测。下表按原卷非空行的出现次数计，改前匹配的行全部保留。

| 题 | 64 位 | 32 位 |
|---|---:|---:|
| breakproc | 380 → 390/390 | 380 → 390/390 |
| sequence 参数 0 | 188 → 193/196 | 191 → 196/196 |
| ends | 72/78 | 72/78 |
| lines | 943/960 | 943/960 |
| around 参数 0 | 664/696 | 664/696 |

breakproc 两种位数、sequence 32 位用 cmp 逐字对上真机。sequence 64 位剩三行是第五版 s44 r11、sc4 r5、sc4 r11，
真机记录为 `crash c0000005`，底座都跑完。ends、lines、around 的输出改前后逐字一致。

proc_word 在宽 40、64、88 插字时，改前两版分别调用 4、6、3 次。改后第五版为 10、12、6 次，第六版为 12、12、6 次。
这些次数逐项对上真机。长段落里自定义断词函数的开销可能增加，未量实际应用延迟。

正式题单在无头、单屏、SMALL_JOBS=1 和 SMALL_STRICT=1 下串行跑编辑框 24 题、35 个跑法。
合计 5576 行，底 5576。sequence 走原题的启动方式，输出和传 0 时逐字一致。
[small.txt](../../tools/nt-answers/small.txt) 只提高 breakproc 和 sequence 两种位数的四处下限，合计 30 行。

## 补题和界限

[reflow](../../tools/nt-answers/edit/reflow.c) 两种位数各 66 行，[wordrange](../../tools/nt-answers/edit/wordrange.c) 各 24 行。
两题在改前、改后分别对两种位数做 cmp，均一致。以下只算本机观察，真机另见[问题单](questions-for-windows.md#self-a-038b221)。

- End 分步输入的 20 组，插 LF 后再打 xy，行数保持的从 2 组到 20 组。再撤销两次时可能重新合行。如 End/5_1_1_1 分步输入后两行，重做后只有一行。重做的分组未改。
- Word 让后面的折点随第 5 个位置的字改变。单段逐行比较插字和重设全文，两版共 6 组从 0 组一致到 6 组一致。带第二段的 6 组前后都不一致。本次只处理段内，跨段待答。
- Reset 首次收到分隔符查询就把全文改成 ok。改前又问了两次，位置和长度都是 2，改后没有续问。两版都保留 ok。

## 沙盒外复验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
在带有 night-tools、Wine 构建目录和 rt 的验收副本根运行，重编替换两库。
另在隔离 Windows 桌面按问题单取真机卷。未验实屏、真实输入法和跨进程。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/reflow.XXXXXX")
export KEAINIE_HOME="$w/home" TMPDIR="$w"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${w:?}"' EXIT
bash night-tools/dll.sh user32 comctl32_v6
bash night-tools/small.sh edit/around.c edit/breakproc.c edit/ends.c edit/lines.c edit/relayout.c edit/sequence.c edit/wrap.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 16 || bad != 0)}'
for test in reflow wordrange; do
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/edit/$test.c" -lgdi32 -o "$w/$a.exe"
        (cd "$KEAINIE_HOME" && timeout --foreground 45 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$w/$a.exe") |
            tr -d '\r' > "$w/$test-$a.txt"
    done
    cmp "$w/$test-x86_64.txt" "$w/$test-i686.txt"
    cat "$w/$test-x86_64.txt"
done
~~~
