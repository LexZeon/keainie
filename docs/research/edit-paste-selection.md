# 单行编辑框延迟粘贴时改选（B221）

真 Windows 2025 的 [64 位](../../tools/nt-answers/edit/around.windows-2025.txt)和
[32 位](../../tools/nt-answers/edit/around.windows-2025-32.txt)答卷里，
[around.c](../../tools/nt-answers/edit/around.c) 的 paste sel 先选中 `hello big world` 里的 `big`。
剪贴板主人收到 WM_RENDERFORMAT 后把选区改成 1～3，即 `el`，再交出 `LATE`。第五、第六版答法相同。

| 控件 | 换掉的字 | 完成时全文 | 插入点 | 父窗口所见 |
|---|---|---|---:|---|
| 单行 | big | `helLATElo  world` | 7 | 更新、改变各一次，长度 16 |
| 多行 | el | `hLATElo big world` | 5 | 两对通知，长度先 13 再 17 |

原先两种控件都删了 `el`。[0543](../../base/wine-patches/0543-edit-paste-selection.patch) 把要删的范围和插入点分开。
单行框取剪贴板数据前记下原选区和文字改写次数，只存数字。回来时仍有选区且文字没重写，才沿用原选区。
选区变了就按微软 EM_SETSEL 的活动端插字，位置按删完后的长度限制。仍在关闭剪贴板后一起通知。
若中途换了全文，哪怕同样长也不用旧下标。原卷 paste text 得到 `LATEchanged text`。
剪贴板没有交来数据、窗口中途销毁、多行框、原来或回来时只有插入点的情况都沿用旧处理。

## 无头单屏实测

起点 a7b71c567。缓存里的 user32 和 comctl32_v6 先补 0536～0542。两种位数用同一底座，改前后分别编这两个库。
在此基线上以 patch -F0 重放 0543，两份 edit.c 同编译用的逐字一致。
每行按原卷出现次数计分。整卷传 0 在同进程跑。两种位数都只改变了上述两版的 line paste sel，两行都对上。
改后单跑 clipboard 与从各自整卷中抽出的 72 行逐字相同。

| 题 | 64 位改前 → 改后 | 32 位改前 → 改后 |
|---|---:|---:|
| around 传 0，696 行 | 664 → 666 | 664 → 666 |
| 其中剪贴板，72 行 | 69 → 71 | 70 → 72 |

64 位余下一行是第五版多行剪切时销毁窗口，真机答 `crash c0000374`，底座照 32 位正常返回。
[题单](../../tools/nt-answers/small.txt)只提高单跑 clipboard 的两处下限。整卷无参数时会起子进程，未提高下限。

- 两种位数分别比较改前和改后，clipgone 的 16 行、changeseen 的 138 行和 undo 的 76 行均未变。
  limit 传 0 各 504 行和真机逐字相同。
- [latepaste](../../tools/nt-answers/edit/latepaste.c) 保留原六行跑法。扩展题加 --more，两种位数各 40 行，
  改前彼此相同，改后也相同。每种位数只改变了 12 行。多行、换成等长的 other NEW words、换成一个 x 的行全没变。
- 现有撤销记录只记最后一处改动。Late/0_1 撤销后是 `hello  world`，没有恢复 `big`。
  真机 [nested](../../tools/nt-answers/edit/nested.windows-2025.txt) 的 multi paste 1 sel14、sel41 也分开删和插，
  但那是多行框在 EN_UPDATE 中重选。单行框延迟交字时原选区何时消失、能撤回几步、反选、重叠和限长时的结果
  [仍待回答](questions-for-windows.md#self-a-039b221)。本次没有另定撤销和重做规则。
- nestedanywhere 不起子进程。两种位数各跑 0、1、3、5、8、9、11 组，每组种子 1 和 2，各 1500 步。
  28 次都答 `0 wrong`。这是检查销毁、重入后文字、行表和选区是否自洽，不能代替真机答卷。

另外串行跑了 [small.sh](../../tools/nt-answers/small.sh) 里的编辑框 24 题，35 个跑法合计对上 5576 行，原下限之和 5576，逐份都过底。
题名为 break、breakansi、breakclass、breakproc、breakwalk、caret、changeseen、ends、hidden、items、lines、marginfont、
marks、pairs、rect、relayout、scroll、scrollmargin、sequence、slash、softbreaks、undo、unit、wrap。

## 沙盒外复验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
在备好 night-tools、Wine 构建目录和 rt 的验收副本根运行。下面重编并换入两库，核对 notifyd 通知、整卷起子进程和剪贴板分卷。
另按[问题单](questions-for-windows.md#self-a-039b221)在隔离 Windows 桌面取卷。实屏和外部程序提供延迟数据未验。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1 SMALL_STRICT=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/late.XXXXXX")
export KEAINIE_HOME="$w/home" TMPDIR="$w"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${w:?}"' EXIT
for a in x86_64 aarch64; do
    (cd base && cargo test --locked -j 3 --target "$a-apple-darwin" -p base-host --lib -- clipboard:: pasteboard:: --test-threads=1)
done
bash night-tools/dll.sh user32 comctl32_v6
bash night-tools/small.sh edit/around.c edit/limit.c edit/undo.c edit/changeseen.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 12 || bad != 0)}'
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/edit/latepaste.c -luser32 -o "$w/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 45 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$w/$a.exe" --isolated --more) |
        tr -d '\r' > "$w/$a.txt"
    test "$(wc -l < "$w/$a.txt")" -eq 40
done
cmp "$w/x86_64.txt" "$w/i686.txt"
cat "$w/x86_64.txt"
~~~
