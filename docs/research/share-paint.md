# 重叠子窗挪动后，哪一扇补画（B221）

[真 Windows 2025 的 repaint 卷](../../tools/nt-answers/repaint/windows-2025.tsv)里，Mix 在五个孩子和两个孙子上连摆四次。
[原题](../../tools/nt-answers/repaint.c)取完消息后，每隔两个像素查一点。wrong 是按窗口位置和前后次序推算的颜色与实际颜色不同的点数。
没开兄弟裁剪的窗口可以盖过前窗，所以真机这个数也可能大于零。另看[窗口卷](../../tools/nt-answers/window/windows-2025.tsv)
的 thr_uncover_two 和 thr_uncover_two_open。父窗有 WS_CLIPCHILDREN，前窗有 WS_CLIPSIBLINGS 时，前窗已拿走的部分不再给后窗。
父窗不裁孩子时两者都能拿到。沿用 [ADR 0277](../adr/0277-paint-into-the-mac-window.md) 和 [0289](../adr/0289-regions-and-clipping.md)。

## 从错色点数找到重复分配的地方

起点 677d89e2d。给原题的临时副本加逐步记录，查摆窗前后的位置、样式、更新区、每一点应该和实际属于哪一扇窗口。
以下窗口编号按原题 all 数组，外窗是 0，坐标相对外窗客户区，右、下界不含。下面六组取消息前哪些窗口要画（owe）都没有变。

| Mix | owe | 原 wrong | 现在和真机 | 少盖的点数 |
|---|---|---:|---:|---:|
| 15 | 1b | 1888 | 1534 | 354 |
| 174 | ad | 1205 | 575 | 630 |
| 186 | 00 | 2005 | 1816 | 189 |
| 187 | 00 | 2557 | 1724 | 833 |
| 203 | 02 | 929 | 160 | 769 |
| 230 | 00 | 976 | 912 | 64 |

- Mix/186 的 4 号从宽 65 变成 83，落在 x 为 −5 到 78、y 为 169 到 210 的地方。原画面搬到 x=60 为止。
  右边新增的 18 列全在 1 号下面。原来两扇都补这块，4 号最后画，样点里恰好多了 9×21 个 4 号的颜色。
  改后 1 号上仍有 462 个 4 号的点，来自搬过去的旧画面。
- Mix/187 的 3 号先从 41×84 加到 156×91，没画就放到最后，改成 97×125。第二次在底下多出 34 行，
  落在 4 号下面，少盖 49×17 个点。第一轮就欠着的部分仍然要画，不能给后窗的 DC 一律加上兄弟裁剪。

[原有分区](../../base/crates/nt/src/paint.rs)从上到下分配父窗露出的地方。[挪动的孩子](../../base/crates/host/src/calls/paint/carry.rs)
单独记更新区，之前没有扣掉分给前窗的那一份。现在只在父窗裁孩子、移动项不裁兄弟、保留了部分画面又要补画时，
按落下后的次序取与它相交的前窗，用同一个 share 分掉前窗占的部分。原更新区、照搬的像素、整窗重画和父窗不裁孩子的路径保持原样。
取完窗口资料再分区，没有新增回调。

## 回归和待答

[入口测试](../../base/crates/host/tests/windows.rs)从 BeginPaint 拿 rcPaint。第一次在旧树得到如下结果，另验关掉任一裁剪和连续加宽后换序。

~~~text
  left: [40, 0, 100, 80]
 right: [40, 0, 60, 80]
~~~

[补题](../../tools/nt-answers/sharepaint.c)用六个点分辨更新区、画序和画完的颜色。P 是外窗，F 在前，R 在后，I 在 F 里面。
grow、move、again 各八组，分别原地加宽、挪着加宽、在前面加宽再放到后面加宽。64、32 位各 6 组失败降到 0。
[三行计数](../../tools/nt-answers/sharepaint.expected.txt)是底座回归条件。以下每对先旧后新。

~~~text
Share/grow_3 before=00 owe=02,3c,3e,00 paint=PFR pixels=RRRRRR failed=1
Share/grow_3 before=00 owe=02,3c,02,00 paint=PFR pixels=RRFFFF failed=0
Share/again_3 before=0e owe=02,3c,3e,00 paint=PFR pixels=RRRRRR failed=1
Share/again_3 before=0e owe=02,3c,0e,00 paint=PFR pixels=RRRRFF failed=0
~~~

无参数另问不搬画面、前窗有孩子、藏起第三扇窗口，合计 64 行。改前和改后各自两种位数逐字相同。
原卷还差[七组](../../tools/nt-answers/repaint/known)。Mix/106、149、154、171 的 owe 不同。Mix/62、94、150 多盖的
256、136、30 个点和孙窗重叠处的样点数相等。仅看原卷无法区分更新区和绘制次序，留给[真机补问](questions-for-windows.md#self-a-070b221)。

## 沙盒外复验

有 rt 的 Mac 副本，在仓库根运行。仍用无头单屏。沙盒内报过「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
这里的题只在同一进程内摆窗，真实跨进程、实屏和跨屏没有验证。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/sharepaint.XXXXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
run_share_paint() {
    (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$@") | tr -d '\r'
}
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/sharepaint.c -lgdi32 -luser32 -o "$d/$a.exe"
    run_share_paint "$d/$a.exe" > "$d/$a.txt"
    test "$(grep -c 'failed=0$' "$d/$a.txt")" -eq 64
    grep -E '^Share/(grow|again)_3 ' "$d/$a.txt"
done
cmp "$d/x86_64.txt" "$d/i686.txt"
i686-w64-mingw32-gcc -O1 -static tools/nt-answers/repaint.c -lgdi32 -luser32 -o "$d/repaint32.exe"
run_share_paint "$d/repaint32.exe" > "$d/repaint32.txt"
SMALL_JOBS=1 SMALL_STRICT=1 SMALL_COUNT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/check" \
    shape.c dragcancel.c scrolltrack.c movepaint.c updateclip.c repaint.c sharepaint.c hidepaint.c \
    mixpaint.c ncclip.c reshape.c scrollsmall.c taskpaint.c | tee "$d/scores"
awk '$2+0 < $3+0 {bad++} {got+=$2; want+=$3} END {print NR,got,want; exit (bad || NR!=19)}' "$d/scores"
cmp "$d/check/repaint.txt" "$d/repaint32.txt"
~~~

末版用上述步骤分开跑，复验段另过 bash -n。小题各跑法都到下限。初次汇总误写成 20 个跑法，汇总命令返回 1。
按题单核对确为 19 个后重算。两份 repaint 用 cmp 比过，reshape 的 186 行也与真机逐字相同。超过下限的六行都来自 shape。

~~~text
mixpaint.c	150	150
movepaint.c	580	580
repaint.c	443	443
reshape.c	186	186
sharepaint.c	3	3
sharepaint.c	3	3
19 2159 2153
~~~

x86_64 的 windows 按 paint、showing、hiding、child、restack、reframing、set_window_pos、restyled、nonclient 筛，23 项通过。
window_calls 和 windows 中仍有以下未实现提示，本次没有修改这两处。

~~~text
底座还没做这个系统调用的这种用法：NtUserCallTwoParam（0x60）
底座还没做 NtUserScrollDC 的 和 Mac 画的标题栏、边框之间的拷贝（子号 0）
test moving_child_shares_new_damage_with_front_siblings ... ok
test result: ok. 23 passed; 0 failed; 0 ignored; 0 measured; 47 filtered out; finished in 0.66s
~~~

根和底座各跑 cargo fmt --all --check，底座对 x86_64-apple-darwin 和 aarch64-apple-darwin 分别跑
`cargo clippy -j 3 --all-targets --target <目标> -- -D warnings`，均通过。按架构串行跑 cargo test，编译三路，测试线程一个。
每种架构 base-nt 的 queue、window、paint 过 178 项，略过手动计时 far_child_cost。
base-host 的 calls::paint 下 carry、clip、private、frame 各架构合计过 12 项，window_calls 各过 6 项。

收尾 cargo clean 仅清底座 base-host、base-nt 两个包的编译缓存。自动审批拒绝删除本轮目录 target-cx/a070，返回
`approval request failed`，未说明原因，没有再试。为让暂存的旧目录归位且不超过空间上限，保留本轮完整目录
target/a070-run（含 home、题程序和输出）。恢复任务时分别用 `du -sk` 量得该目录 283148 KiB，target-cx 为 1920752 KiB。
恢复后按行重比两种位数的原始输出，只有表中六行变化，余下七行与 known 相符。复查了两处格式和复验命令的语法。
