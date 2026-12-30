# 隐藏窗口时撤销子孙的旧重画（B221）

[真 Windows 2025 的 repaint 卷](../../tools/nt-answers/repaint/windows-2025.tsv)每个 Mix 都在一个窗口里建五个孩子、两个孙子，
连摆四次，在取消息前用 GetUpdateRgn 查谁还要画。owe 从最低位起，依次代表外窗、五个孩子和两个孙子。
[原题](../../tools/nt-answers/repaint.c)里最后一个孙子属于第二个孩子。起点 e3de78a53，给本地副本加逐步记录，
三组的最后一步都给第二个孩子 SWP_HIDEWINDOW，隐藏前它和里面的孙子都还要画。

| 组 | 最后一次 SetWindowPos 的 flags（十六进制） | 旧底座 owe | 真机和改后 owe | 取完消息后的错色点数，三者相同 |
|---|---|---|---|---|
| Mix/78 | 93 | fb | 7b | 3464 |
| Mix/161 | 194 | fb | 7b | 0 |
| Mix/175 | 91 | eb | 6b | 0 |

每次只多了 80 这一位。[窗口卷](../../tools/nt-answers/window/windows-2025.tsv)里 paint_hidden 隐藏时没有更新区和 WM_PAINT，
再显示有一条。paint_queue 连取两次都能取到，画完以后取不到。last_filter_* 显示只查某个子窗时，
排在前面的父窗可能挡住它。defproc_setredraw 关掉重画时清旧更新区，打开以后仍为空。
另见微软 [WM_PAINT](https://learn.microsoft.com/windows/win32/gdi/wm-paint)、
[GetUpdateRgn](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getupdatergn) 和
[WM_SETREDRAW](https://learn.microsoft.com/windows/win32/gdi/wm-setredraw)。

## 为什么在擦背景前处理

旧版在[摆窗](../../base/crates/host/src/calls.rs)时只清中层自己的更新区，等外层擦完背景才把这支窗口从重画队列撤下。
因此有两次机会读到旧状态。外层擦背景时，应用如果只消掉外层自己的更新区，在里面取消息，可以一直拿到已隐藏的窗口。
等隐藏返回，消息已撤，里面的窗口仍留下非空更新区。

现在按 WM_WINDOWPOSCHANGING 返回后实际发生的隐藏处理。在发通知、擦背景以前，按[队列](../../base/crates/host/src/calls/paint.rs)、
[窗口表](../../base/crates/nt/src/window/paint_order.rs)的次序拿锁。先查完整句柄和隐藏状态，在一份表里沿同进程父子关系清客户区、
边框和内部重画，把每个窗口的线程号和句柄交回队列。撤的是系统按需生成的 WM_PAINT，保留程序主动投递的消息。
期间不回调。重新显示仍按显示时的窗口树记重画。[WM_SETREDRAW](../../base/crates/host/src/calls/defwnd.rs) 关掉时共用这一段。
没有给已换父的窗口、兄弟或其他进程清更新区。

## 改前改后

[入口测试](../../base/crates/host/tests/windows.rs)先显示四层窗口，另留一个要画的兄弟，藏起中间一层。依次问中层和里面两层还要不要画。
改前得到 `[false, true, true]`，改后是 `[false, false, false]`。另测换父、不同线程号和旧句柄。
初版测试用最深层去查首条重画，被排在前面的外层挡住。按 last_filter_* 把队列检查放到 C 题，按整支过滤。

[新题](../../tools/nt-answers/hidepaint.c)组合八种裁剪和两种欠画范围。原地藏、挪着藏、改大小时藏、ShowWindow 和成批摆窗各 16 组，
64、32 位各 80 组失败降到 0。[五行计数](../../tools/nt-answers/hidepaint.expected.txt)是底座回归约束。
无参数加四组对照和补问，共 144 行。两种位数改前彼此相同，改后也相同。

inside 在外层擦背景时用 RDW_NOCHILDREN 只消掉外层的更新区，最多取八次，不派发。
during 第一位记最深层的区域和矩形，第二位记取到几条。16 组改前都取到八条，改后都取不到。以下是其中一对。

~~~text
HidePaint/inside_0_0 during=3,8 owe=033 side=3 queue=0 post=0 hidden=0 back=3 painted=1 failed=1
HidePaint/inside_0_0 during=0,0 owe=000 side=3 queue=0 post=0 hidden=0 back=3 painted=1 failed=0
~~~

posted 各 16 组都取回原来投的参数。keep 在摆窗前去掉隐藏标志，原来的重画仍到达。
redraw 关再开，没添新重画。精确回调时点和这些组合的真机结果仍待[补问](questions-for-windows.md#self-a-069b221)。
repaint 两种位数都从 434 到 437/450，逐行只改了上表三行。仍有[十三组](../../tools/nt-answers/repaint/known)不一样，
其中九组错色点数不同，四组更新区不同。表中 Mix/78 原有的错色也还在。

## 复验

有 rt、MinGW-w64 和 timeout 的 Mac 验收副本，从根目录用 bash 跑。另看 shape 的两行 abroad，
沙盒中报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
没有验证跨进程绘制或实际屏幕。以下命令保留无头单屏设置，另加一遍 32 位 repaint 对照。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/hide.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
run_hide_paint() {
    (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@") | tr -d '\r'
}
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/hidepaint.c -lgdi32 -luser32 -o "$d/$a.exe"
    run_hide_paint "$d/$a.exe" > "$d/$a.txt"
    test "$(grep -c 'failed=0$' "$d/$a.txt")" -eq 144
    test "$(grep -c '^HidePaint/inside_.* during=0,0 ' "$d/$a.txt")" -eq 16
    test "$(grep -c '^HidePaint/posted_.* post=1 ' "$d/$a.txt")" -eq 16
    grep 'HidePaint/inside_0_0 ' "$d/$a.txt"
done
cmp "$d/x86_64.txt" "$d/i686.txt"
i686-w64-mingw32-gcc -O1 -static tools/nt-answers/repaint.c -lgdi32 -luser32 -o "$d/repaint32.exe"
run_hide_paint "$d/repaint32.exe" > "$d/repaint32.txt"
SMALL_JOBS=1 SMALL_STRICT=1 SMALL_COUNT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/check" \
    shape.c focusgone.c guimode.c dragcancel.c buttonpress.c movepaint.c updateclip.c repaint.c hidepaint.c \
    mixpaint.c ncclip.c reshape.c scrollsmall.c taskpaint.c | tee "$d/scores"
awk '$2+0 < $3+0 {bad++} {got+=$2; want+=$3} END {print NR,got,want; exit (bad || NR!=21)}' "$d/scores"
cmp "$d/check/repaint.txt" "$d/repaint32.txt"
cmp "$d/check/reshape.txt" tools/nt-answers/reshape/windows-2025.tsv
grep '^Shape/abroad' "$d/check/shape.txt" "$d/check/shape-32.txt"
~~~

小题输出是题名、得分和下限。复验命令按本轮步骤整理。实际另用题单核对了名字、位数对应的下限和总数。
初次手算成 22 个跑法，汇总命令因此返回 1，核对后是 21 个，逐项都达标。多的六行都在 shape。

~~~text
hidepaint.c	5	5
hidepaint.c	5	5
movepaint.c	580	580
repaint.c	437	437
reshape.c	186	186
shape.c	26	23
shape.c	28	25
21 2201 2195
~~~

根和底座的 `cargo fmt --all --check` 通过。在 base 目录对 x86_64-apple-darwin 和 aarch64-apple-darwin
各跑 `cargo clippy -j 3 --all-targets --target <目标> -- -D warnings`，都通过。测试同样限三路编译，测试线程一个。
两边 base-nt 的 queue、window、paint 各过 178 项，略过手动计时 far_child_cost。
base-host 的 calls::paint 下 carry、clip、private 各架构合计过 10 项，window_calls 各 6 项。
x86_64 的 windows 按 paint、showing、hiding、child、restack、reframing、set_window_pos、restyled、nonclient
筛出 22 项，全过。滚动题照旧提示「底座还没做 NtUserScrollDC 的 和 Mac 画的标题栏、边框之间的拷贝（子号 0）」。
