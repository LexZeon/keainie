# 编辑框画到位图时换字体（B221）

[真 Windows 2025 的 64 位答卷](../../tools/nt-answers/edit/around.windows-2025.txt)和
[32 位答卷](../../tools/nt-answers/edit/around.windows-2025-32.txt)都在第 31、170、379、518 行问同一件事。
[around.c](../../tools/nt-answers/edit/around.c) 用 WM_PRINTCLIENT 把编辑框画到白底内存位图。
父窗收到 WM_CTLCOLOREDIT，发 WM_SETFONT 换成系统字体，不要求重画。横向从右往左查第一个黑点。

| 控件 | 真机未换 | 真机回调里换 | 底座改前 | 底座改后 |
| --- | ---: | ---: | ---: | ---: |
| 第五版单行 | 121 | 95 | 92 | 92 |
| 第五版多行 | 121 | 121 | 92 | 121 |
| 第六版单行 | 121 | 121 | 92 | 121 |
| 第六版多行 | 121 | 121 | 92 | 121 |

## 字体和字宽要一起换

原来先问颜色，回来才选字体。父窗口已经把控件字体换掉，第一遍就画成了下一遍的字。
只改最后输出时选的字体也不够。微软《ScriptStringAnalyse》用给定 DC 的字体分析字符串，
《ScriptStringOut》再按分析结果画字。控件还能用这次分析反查字符位置。

[0550](../../base/wine-patches/0550-edit-print-font.patch) 只在上述三类编辑框处理 WM_PRINTCLIENT 时记住原字体。
没有显式字体或选不进 DC 时沿用原有的选字路径。问颜色回来先检查控件是否已销毁，重新取现在的文字、选区和行表。
画字和分析共用绘图 DC 选中的字体。折行和单独量字仍按控件当前字体。
若两次字体不同，画完释放旧的分析，再把调用者的字体选回去。普通 WM_PAINT 和获焦重画不留原字体。

## 同进程实测

从 9f97ebc86 开始，在本目录的 Wine 构建树补回 0536～0549，编 user32、comctl32_v6 两种位数作基线。
0550 用 patch -F0 回放，两个文件分别 cmp 后再编。两轮用同一份刚编的 x86_64 宿主、无头、单屏、英语环境。
以真机卷逐行计分，每行最多数一次。around 传 0 从头跑，不启子进程。另加 color 分卷，保留换字、选区、句柄、改大小和销毁作对照。

| 题 | 64 位改前 | 64 位改后 | 32 位改前 | 32 位改后 |
| --- | ---: | ---: | ---: | ---: |
| around 0，共 696 行 | 666 | 669 | 674 | 677 |
| 其中 color，共 28 行 | 21 | 24 | 20 | 23 |

两种位数各只变了表中三行。分卷和整卷抽出的 28 行相同。small.txt 只加分卷下限，整卷带子进程的跑法未在这里验。
第五版单行换系统字体仍差 3 像素。第六版单行缩小和销毁时真机最右黑点是 199，底座是 56 和 −1。
两版多行销毁时，32 位真机是 142 和 121，64 位第五版是 −1、第六版崩溃。底座均不再画，答 −1。
这些格子不足以说明真机画了什么，不据此补黑点。

[paintfont.c](../../tools/nt-answers/edit/paintfont.c) 从高 −13 换到 −24，另问内层绘制和下一遍。
两种位数改前、改后各十行，同轮逐字相同。例为第六版单行框在问颜色期间再画一次。

~~~text
PaintFont/v6_0_1 old121 outer212 inner212 new212 x143,143 hit10 left2,3 seen0 current1 calls1
PaintFont/v6_0_1 old121 outer122 inner212 new212 x143,143 hit10 left2,3 seen0 current1 calls1
~~~

底座的左边距从 2 变成 3，外层按原字体画，最右点也从对照的 121 向右挪了一点。
内层和第二遍都用新字体。外层返回时和再画后第 10 号字都在 143，按这个点反查仍是 10。
这是底座的自检。[边距、回调里 DC 的字体和嵌套绘制](questions-for-windows.md#self-a-050b221)等真机作答。

另在临时构建中只拿掉画完释放旧分析的那一行，两种位数各有八格从 `x143,143` 变成 `x83,143`。
此时问刚返回的第 10 号字，再画一次前后相差 60 像素。用刚查到的坐标反查仍答 10，单看 hit 看不出这个问题。

- 六份相邻题按同一份答卷比，只数非空行。两种位数各得 caret 52、hidden 16、scrollmargin 32、breakproc 390、rect 112、lines 943。32 位有些是额外编来对照的。
- farcaret 的 show、mark、reverse 各 20 行，均有字，命中选区的活动端。两种位数各 158 行一致。focuspaint 各 20 行一致。
- nestedanywhere 选 0～5、8～11 组，各传种子 1 和 2，每批 1500 步，两种位数各 20 批均为 `0 wrong`。逐批直接运行，不启子进程。
- 回放和对照结束后，Wine 源码、目标文件、构建库和 rt 共 14 件逐一还原并用 cmp 核对。

## 沙盒外复验

本轮沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
跨进程跑法和真实窗口未验。以下在有 night-tools、Wine 和 rt、target-cx 为空的 Mac 验收副本根运行，
会重打补丁并替换两库。先对照内存位图，再跑带子进程的原题和分卷。隔离 Windows 的编法见上面的问题单。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/paintfont.XXXXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
bash night-tools/dll.sh user32 comctl32_v6
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -print -quit)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O1 -std=c11 -Wall -Wextra -Werror -static tools/nt-answers/edit/paintfont.c -lgdi32 -luser32 -o "$d/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$ntdll" "$d/$a.exe") | tr -d '\r' > "$d/$a.txt"
    test "$(wc -l < "$d/$a.txt")" -eq 10
done
cmp "$d/x86_64.txt" "$d/i686.txt"
cat "$d/x86_64.txt"
SMALL_JOBS=1 SMALL_COUNT=1 SMALL_STRICT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/check" edit/around.c |
    awk -F '\t' '{print} NF==3 {n++; if ($2 !~ /^[0-9]+$/ || $2+0 < $3+0) bad++} END {exit (n != 10 || bad != 0)}'
~~~

## 相关单测

根和 base 各跑 `cargo fmt --all --check`。沿用上面的编译环境，在 base 里依次把 t 设为
x86_64-apple-darwin 和 aarch64-apple-darwin，单线程跑窗口、输入、绘图、字体和编辑框相关单测。
三个单独计时的用例 far_child_cost、cropped_cost、measure 保持忽略。

~~~sh
cargo clippy --offline --locked -j 3 --all-targets --target "$t" -- -D warnings
cargo test --offline --locked -j 3 --target "$t" -p base-nt --lib -- --test-threads=1 window:: paint:: region:: queue:: input:: keyboard:: caret:: scroll:: scroll_area:: menu:: gdi:: font::
cargo test --offline --locked -j 3 --target "$t" -p base-host --lib -- --test-threads=1 calls::paint:: calls::scroll:: calls::family:: calls::dpi:: calls::cursor:: calls::menu:: calls::relate:: calls::abroad:: edit_encoding edit_events cocoa::edit:: gdi::tests::
~~~
