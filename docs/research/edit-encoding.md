# 多行编辑框用哪种编码交出文字（B221）

[真机 breakclass](../../tools/nt-answers/edit/breakclass.windows-2025.txt) 给同一块内存写入 UTF-16 的 `hi x` 和结尾的零。
按窄串读，第一个 h 后面就是零，长度为 1。按宽串读，长度为 4。
取回文字句柄和断词回调也能区分，开头的 ab 分别是 `61 62` 和 `61 00 62 00`。

| 登记和取地址 | 建窗口 | IsWindowUnicode | 断词和取回的头四字节 | 换入后长度 |
|---|---|---:|---|---:|
| A | A | 0 | 61 62 63 78 | 1 |
| A | W | 0 | 61 00 62 00 | 4 |
| W | A | 1 | 61 62 63 78 | 1 |
| W | W | 1 | 61 00 62 00 | 4 |

四组各用 CallWindowProcA、W 转交一次，答案相同。[breakansi](../../tools/nt-answers/edit/breakansi.windows-2025.txt)
还分别换了设置断词函数、写进文字的 A/W 版本，以及取回另一版窗口过程再装回去，普通框的回调仍看建窗版本。

## 做法

底座一直把建窗版本记在 `Window.made_ansi`。程序登记自己的类，IsWindowUnicode 看当前过程，
两者可能不同。原先 user32 在 WM_NCCREATE 按过程判断整个编辑框要用哪种字，导致换入的文字被截成一个字，
反过来也可能把一对窄字符当作一个宽字符。

[0539](../../base/wine-patches/0539-user32-edit-encoding.patch) 让第五版多行框在 WM_NCCREATE 查一次建窗记录，
三处共用这个选择，分别是断词回调、EM_GETHANDLE 和 EM_SETHANDLE。边距仍按原来的办法算。
单行框、第六版、消息转码和 IsWindowUnicode 的回答都不变。

[宿主约定](../../base/crates/host/src/wine.rs) 在 Wine 的 NtUserCallHwnd 里单独用 0x4b454449（KEDI）。
这是底座与补丁之间的约定，不是 Windows 编号。只查本进程，A 答 1，W 答 2，找不到答 0。
旧底座答 0 或未识别的值时沿用原判定。窗口锁内只读标记，回到 user32 后才会有断词回调。
宿主单测在两张模拟窗口表中各自问，分别验证刚登记、换过程后、别的表和销毁后。

## 两种位数实测

从 2f899e991 起。工作区缓存的两份 edit.c 缺 0536～0538，先按顺序补上，重编 user32、comctl32_v6 的两种位数。
在这份基线的副本上用 `patch -F0` 回放 0539，和实际编译的 user32/edit.c 逐字相同。无头、单屏、en-US 串行跑。

| 题 | 原宿主原库 | 原宿主加 0539 | 新宿主加 0539 |
|---|---:|---:|---:|
| breakclass 全卷 64 位 | 8/18 | 未跑 | 14/18 |
| breakclass matched 64 位 | 6/10 | 6/10 | 10/10 |
| breakclass matched 32 位 | 6/10 | 6/10 | 10/10 |
| breakansi 64 位、32 位 | 各 16/16 | 未跑 | 各 16/16 |

[原题](../../tools/nt-answers/edit/breakclass.c) 加参数 matched，只问两个普通框和表中八种组合。
两种位数都与原来 64 位真机卷的这十行逐行相同，32 位没有独立真机卷。原宿主加补丁时提示子号没做，输出与原库相同。
改后两轮全卷输出相同，原先对上的八行都保留。除了表中新对的四行，regW infoA makeA 两行原来 set 4，现在 set 1。
这两行把宽串当窄串转交，真机与底座都只收到第一个 a，不代表转交保住了完整内容。

剩下 regA infoW 的四行，程序把窄串直接交给宽版地址。makeA 两行真机没有建起来，底座建起来了。
makeW 两行回调和文字句柄的头四字节已相同，真机问 2、1、5、4，底座问 3、2。
这几行涉及错版读串，没有据此改建窗失败条件或断词位置。

[补题](../../tools/nt-answers/edit/bufferclass.c) 再用相反版本装一层窗口过程，分别用 A、W 发消息。
两种位数各 33 行逐字相同。下列是底座的输出，真机答案[待收](questions-for-windows.md#self-a-035b221)。
第五版用 W 建的框，换入后改首字仍保留后面的 `i x`。第六版全是宽字，尚未核实。

~~~text
Buffer/v5_AW_1A unicode=1 word=4/25/61006200 get=6100620063007800e900 set=4 edit=5/00410042006900200078
Buffer/v5_WA_1W unicode=0 word=4/25/61626378 get=61626378e92064656620 set=1 edit=2/00410042
~~~

[题单](../../tools/nt-answers/small.txt) 下方命令的 39 个跑法共匹配 18318 行，均达到下限。
其中 36 个相邻跑法共 18284 行，包括 procways 两份的 5593、5356 行，breakproc 两份各 366 行和 margin 的 300 行。
分数按行计，matched 另计，与全卷有重叠。

另用 [nestedanywhere](../../tools/nt-answers/edit/nestedanywhere.c) 的参数 2～5 各配种子 1～4，
逐次直接跑第五版多行框，覆盖 A 和 W、允许和禁止中途销毁。每次 1500 步，限 45 秒。
两种位数合计 32 组，对照的是文字、句柄、行表、选区一致的内部检查，全部答 `0 wrong`，没有当作真机答案。

## 沙盒外复验

本机报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
只跑同进程题。宿主单测用两张表模拟进程边界，没跑跨进程窗口。没看实屏。
在备好 night-tools、Wine 和 rt 的干净验收副本根跑，重编后检查 39 个分数和补题的两份输出。
另在 Windows 上按问题单补答。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/edit-encoding.XXXXXX")
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${work:?}"' EXIT
bash night-tools/dll.sh user32 comctl32_v6
bash night-tools/small.sh edit/breakclass.c edit/breakansi.c edit/breakproc.c edit/breakwalk.c edit/changeseen.c edit/relayout.c edit/sequence.c edit/lines.c edit/wrap.c edit/caret.c edit/scroll.c edit/undo.c edit/margin.c ansiproc.c ansitext.c ansimap.c ansiold.c ansilayer.c winproc.c procinner.c procways.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 39 || bad != 0)}'
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/edit/bufferclass.c -luser32 -o "$work/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 45 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe") | tr -d '\r' | tee "$work/$a.txt"
    test "$(grep -c '^Buffer/' "$work/$a.txt")" = 32
done
cmp "$work/x86_64.txt" "$work/i686.txt"
~~~
