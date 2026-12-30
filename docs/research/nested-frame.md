# 三层窗口欠着的边框何时画（B221）

[真 Windows 2025 答卷](../../tools/nt-answers/reshape/windows-2025.tsv)末尾的 Order 记录三层窗口的消息。
[原题](../../tools/nt-answers/reshape.c)里，最外层 g 的客户区 400×300，中层 p 和内层 c 各缩进 10，c 有一圈 1 像素的边框。
题号里的 g、p 表示哪一层用了 WS_CLIPCHILDREN。双竖线前是 SetWindowPos 当场收到的消息，后面是取消息才收到的。
nc1 表示 WM_NCPAINT 的 wParam 为 1，nc 后的方括号是 GetRgnBox 的结果，减掉最外层的屏幕原点。

## 中层推迟过一次擦背景

Order/*_5 先把中层挪到 (20,20)，带 SWP_NOCOPYBITS 和 SWP_DEFERERASE。接着原地重算内层边框。
[SetWindowPos 文档](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwindowpos)说推迟时不发 WM_SYNCPAINT。
第二次摆窗时谁先画，按四行答卷分。

| 题号 | 第二次摆窗当场收到 | 取消息时才画的边框 |
| --- | --- | --- |
| _5、p_5 | 无 | 中层和内层 |
| g_5 | 中层边框、擦背景 | 内层 |
| gp_5 | 中层边框、擦背景，内层边框、擦背景 | 无 |

原来 g_5 和 gp_5 当场只擦了中层背景，边框留到它的 BeginPaint。
[摆窗](../../base/crates/host/src/calls.rs)时，外层以后还会盖到里面的仍等它画完。
能当场画的，[处理露出的窗口](../../base/crates/host/src/calls/paint.rs)时先让中层画欠着的整个边框，再擦背景。
沿用 pay_owed，取走边框标记、放开窗口表后才进窗口过程。客户区还留在队列里。换序、换形状和代别的线程摆窗仍走原路径。

## 外层只欠左上角

Order/_4 先 InvalidateRect 外层的 (0,0) 到 (100,100)，再原地重算内层边框。
中层和内层的 WM_NCPAINT 原来分别收到 [0,0,100,100] 和 [10,10,380,280]。
真机两者都是 [0,0,380,280]，客户区各自只画 [0,0,370,270] 和 [0,0,79,79]。
对照 p_4，中层裁掉孩子时，两个边框区域仍分开。

[窗口表](../../base/crates/nt/src/window.rs)里两扇窗已经分别记了要画的区域。沿用[异形窗口重画](shape-repaint.md)的做法，
在屏幕坐标下合并两边已经标过的部分，再换回各自的窗口坐标。只处理同线程、同倍数、中层不裁孩子且欠的区域碰到孩子的情形。
两格一起锁，核对句柄和父子关系后一次改完。两边的客户区、擦背景标记都不动，已经欠整个边框的仍给 1。

原卷只量了外框。区域里的孔、改成缩小内窗、两层都推迟、连续重算等另有 [detail 补问](questions-for-windows.md#self-a-052b221)。

## 复跑

Mac 上用带 rt、MinGW-w64 和 timeout 的验收副本，在根目录运行。调试版取图逐点核对耗时长，
按原来的循环顺序拆成 11 段，段内仍是一扇窗做完所有步骤。默认无参数仍跑原卷。
沙盒外再跑跨进程的 shape 和 farchild，后者还要对照真机逐条看。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_PASTEBOARD
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/nested.XXXXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O1 -Wall -Wextra -Werror -static tools/nt-answers/reshape.c -lgdi32 -luser32 -o "$d/$a.exe"
    for part in shape{0..4} outer{0..4} order detail; do
        (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe" "$part") |
            tr -d '\r' > "$d/$a-$part"
    done
    cat "$d/$a-"{shape{0..4},outer{0..4},order} | cmp - tools/nt-answers/reshape/windows-2025.tsv
    test "$(wc -l < "$d/$a-detail")" -eq 32
done
cmp "$d/x86_64-detail" "$d/i686-detail"
cat "$d/x86_64-detail"
SMALL_JOBS=1 SMALL_STRICT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/check" movepaint.c updateclip.c repaint.c mixpaint.c ncclip.c shape.c farchild.c
~~~

## 本机结果

起点 3faab06cc。先用原题在临时副本按循环分段，后用题内的分段参数。同一份真机卷对照两个编法。
改前的 order 分段与原题的消息段逐字相同。改后按 shape、outer、order 拼回去，用 cmp 对照原卷。
42 行样式和形状、120 行三层窗口颜色都保持原样，变化全在 24 行消息中。

~~~text
target-cx/a052/x86_64 183 -> 186 ['Order/_4', 'Order/g_5', 'Order/gp_5']
target-cx/a052/i686 183 -> 186 ['Order/_4', 'Order/g_5', 'Order/gp_5']
detail 两种位数 32 行逐字相同
~~~

原卷的两行节选和另问的第一行。detail 只比较两种编法，不计入真机分数。

~~~text
Order/_4	|| g.paint[0,0,100,100] p.nc[0,0,380,280] p.erase p.paint[0,0,370,270] c.nc[0,0,380,280] c.erase c.paint[0,0,79,79]
Order/gp_5	p.nc1 p.erase c.nc1 c.erase || g.erase g.paint[10,10,390,290] p.paint[0,0,380,280] c.paint[0,0,358,258]
Detail/_4	|| g.paint[0,0,100,100] p.nc[0,0,380,280] r144:11101 p.erase p.paint[0,0,370,270] c.nc[0,0,380,280] r144:11101 c.erase c.paint[0,0,79,79]
~~~

[宿主回归题](../../base/crates/host/tests/windows.rs)在旧树上重现了中层漏收边框消息。从窗口过程记下窗口号、消息号和是否为整个边框。
四种裁剪组合都核对当场顺序，再逐层 BeginPaint 查有没有重复。原树第一处不同如下。

~~~text
  left: [(65582, 20, false)]
 right: [(65582, 133, true), (65582, 20, false)]
~~~

[窗口表测试](../../base/crates/nt/src/window.rs)另外核对父窗裁孩子、不在同一线程、父子关系不符时不合并，合并时保留各自的客户区。
初版测试里内层右下角少算了 (20,20)，改用 360×260 的一圈边框和原来欠的角再测。

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
没有测跨进程、实际应用或实屏。未在沙盒内整次跑无参数的 reshape，small.txt 仍用原来的无参数入口。

## Rust 检查

根和底座各跑 cargo fmt --all --check。在底座目录按 x86_64-apple-darwin、aarch64-apple-darwin 串行跑
`cargo clippy -j 3 --offline --locked --all-targets --target <目标> -- -D warnings`，都通过。
同样的目标和编译选项，cargo test 加 `--test-threads=1`。两个架构各通过以下几组。

- base-nt 的 window、paint、shape、region、xform、gdi、scroll、scroll_area、menu 共 176 项，略过一项手动计时。
- base-host 的 calls 下 shape、paint、dpi、scroll、edit、abroad、relate、family、menu、cursor 和 gdi 共 135 项，略过两项手动计时。
- base-host 的 gdi、window_calls 两组集成测试分别 9、6 项。
- x86_64 的 windows 组略过 stage_*、idle_window、placement_cost，输出如下。

~~~text
test result: ok. 62 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 28.43s
~~~

相邻五份题用 64 位 MinGW-w64 编，参数为 `-O1 -static -lgdi32 -luser32`，在同一测试家串行跑。
每次最多 55 秒。按 small.sh 的逐行交集计分，列为题名、实得、原底。

~~~text
updateclip.c 12 12
mixpaint.c 150 150
ncclip.c 269 269
repaint.c 434 434
movepaint.c 562 562
~~~
