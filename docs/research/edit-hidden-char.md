# 隐藏单行编辑框打字时的横向位置（B221）

真 Windows 2025 的 [hidden](../../tools/nt-answers/edit/hidden.windows-2025.txt) 分别藏父窗口、藏编辑框和两者都藏。
[题目](../../tools/nt-answers/edit/hidden.c)在宽 60 的单行框里先选到末尾，用 EM_REPLACESEL 追加一段，
再用 WM_CHAR 打一个 x。每步用 EM_POSFROMCHAR 问第一个字在哪里。下表为首字的横坐标，单位为像素。

| 版本和状态 | 追加后 | 打字后 | EM_LINESCROLL 后 | 显式选开头并滚动 | 再选末尾并滚动 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 第五、六版可见 | −405 | −413 | −413 | 2 | −413 |
| 第五版三种隐藏 | −341 | −413 | −413 | 2 | −413 |
| 第六版三种隐藏 | −341 | −341 | −341 | 2 | −413 |

原来两版都按第五版处理。第六版多滚了 72 像素，超过一整框。
[0551](../../base/wine-patches/0551-edit-hidden-char.patch) 在第六版把 WM_CHAR 的普通字符与输入法结果、删除分开。
未获焦的单行框往空选区插字，在通知前和 EN_UPDATE 返回后都不可见，才略过这次跟滚。
判断存在本次调用里，通知中再打字各算各的。照常改字、记撤销、发通知。显式选择和滚动仍然有效。
原来 EM_REPLACESEL 的可见性检查保留。已有选区、已获焦、通知里才隐藏和第五版都沿用旧行为。

## 固定边距和默认边距分开测

[margin 的真机答案](../../tools/nt-answers/edit/margin.windows-2025.txt) 里 Courier New 高 −13、
cs1 W 的单行框边距是 2、1。本机默认右边距少 1，见[长行编辑框](edit-far-caret.md)。
给原题加 margins 参数，仅给单行框明设这对边距，仍用原卷计分。原题照跑，不改字形度量。

从 cf45016a1 起，先编 x86_64 调试宿主，单屏无头，用英语环境串行跑。随目录的 rt 比源码旧，
scrollmargin 初测 30/36。给本地 Wine 的两份 edit.c 顺序补上 0536～0550，重编两库两种位数，
复测回到 32/36。以此为改前。0551 用 patch -F0 回放，和预期源码用 cmp 对过，再编 comctl32_v6。

| 跑法 | 改前 64 / 32 位 | 改后 64 / 32 位 |
| --- | --- | --- |
| hidden 默认，共 24 行 | 16 / 16 | 16 / 16 |
| hidden margins，共 24 行 | 21 / 21 | 24 / 24 |

两种跑法各变了第六版三行，原来对的行都保留。默认边距下，原来 append 为 −340，type 为 −412，
现在两处均为 −340。它和真机的 −341 仍差一点。small.txt 保留默认跑法的下限，另列明设边距的跑法。

## 再显示时点到哪个字

原卷在显示之前又选过开头和末尾。新加的 steps 直接显示，先送入二十个空格，再打 X。
问 (10,5) 命中哪个字，用 WM_PRINTCLIENT 画到白底内存位图，数黑点。再发 EM_SCROLLCARET，问同样两件事。
以下为本机第六版、只藏父窗、不干预通知的改前与改后，尚无真机答案。

~~~text
HiddenChar/v6_1_0 focus0 before2 U2 C-109 type-109 n21 sel21-21 show-109 hit15 ink22 scroll-109 hit15 ink22 undo20 text1
HiddenChar/v6_1_0 focus0 before2 U2 C2 type2 n21 sel21-21 show2 hit1 ink0 scroll-109 hit15 ink22 undo20 text1
~~~

两次正文和选区一样。改后直接显示看到开头的空格，点中索引 1。显式滚到末尾后能看到 X，点中索引 15。
初版只在 EN_UPDATE 返回后查可见性，原来可见、在通知里才藏起来的对照组也变了。真机原卷没问到这种变化，
所以加了通知前的检查。焦点、选区、回调和直接显示的[补问](questions-for-windows.md#self-a-051b221)等真机。

两种位数各跑 64 组，同一轮逐字一致。改前和改后各有 8 组在更新通知中销毁，其余 56 组正文符合输入，
撤销后都是 20 个字。前后只变了第六版三种隐藏状态各三组（不干预、再隐藏、再打 Y）。
在通知里显示、显式滚动、销毁，以及打字前先要焦点或选末尾五格的对照组都没变。
这些是底座自检，没有拿来当真机答卷。

### 相邻题

同一位数改前后用 cmp 比去掉回车的输出，以下八份都逐字相同。表中是匹配真机的非空行数。
nested 用 -DPART=3 编，直接传 4640 跑第三段，2320 格里有 9 行未对上。sequence 改后直接传 0 从头跑。
这两份的跨进程续跑都留外验。

| 题 | 64 位 | 32 位 |
| --- | ---: | ---: |
| nested 第六版单行 | 2311 | 2311 |
| caret | 52 | 52 |
| changeseen | 138 | 138 |
| relayout | 16 | 16 |
| scroll | 16 | 16 |
| scrollmargin | 32 | 32 |
| sequence | 193 | 196 |
| undo | 64 | 60 |

## 沙盒外怎么复测

本轮报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
只验同进程编辑框，未验跨进程消息、真实桌面、实际应用。以下在有 night-tools、Wine 和 rt 的 Mac 验收副本根运行，会重打两库。
先复测四份下限，再比较 steps 两种位数的输出。Windows 的命令见上面的补问。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/hidden.XXXXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
bash night-tools/dll.sh user32 comctl32_v6
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -print -quit)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
SMALL_JOBS=1 SMALL_COUNT=1 SMALL_STRICT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/check" edit/hidden.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n!=4 || bad!=0)}'
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/edit/hidden.c -lgdi32 -luser32 -o "$d/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe" steps) | tr -d '\r' > "$d/$a.txt"
    test "$(wc -l < "$d/$a.txt")" -eq 64
done
cmp "$d/x86_64.txt" "$d/i686.txt"
cat "$d/x86_64.txt"
~~~
