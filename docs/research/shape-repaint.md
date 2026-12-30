# 异形窗口变化时谁要重画（B139②）

[原题](../../tools/nt-answers/shape.c)用 SetWindowRgn 改形状，用 GetUpdateRgn 取客户区，再在窗口过程里读 WM_NCPAINT 的区域。
[64 位](../../tools/nt-answers/shape/windows-2025.tsv)和 [32 位](../../tools/nt-answers/shape32/windows-2025.tsv)真 Windows 2025 答案里，
同一扇窗口的两份区域可以不同。下文数字都取自这两份答卷和底座实测。

## 四行分别差在哪里

- **kid、kid_off**。兄弟窗左上角在父窗的 (90,60)。改成椭圆后，兄弟窗的客户区只欠 20 个矩形，
  WM_NCPAINT 带的却有 82 个。去掉两条竖带时，另一扇窗口左上角在 (45,35)，所以消息里的第一块换算到兄弟窗坐标从 (−45,−25) 开始。
  [分配重画区域](../../base/crates/host/src/calls/paint.rs)时，换形状的孩子和兄弟一起画的，边框共用父窗露出的区域。
  哪些孩子要画、各自的客户区欠哪一块，仍按相交部分分。没碰到的孩子不发消息。
- **grow**。有两块形状的弹窗从 (100,100) 挪到 (120,110)，同时从 200×150 放大到 260×180。
  旧位置有一角落进新形状的孔里。[挪窗时](../../base/crates/host/src/calls/paint/carry.rs)已经算过变化区域和新形状的交集，
  现在用这个交集分给客户区和孩子，边框仍保留原区域，参照 MovePaint/part_plain_far。
- **kid_order**。两扇带 WS_CLIPSIBLINGS 的孩子连续交换次序，父窗没带 WS_CLIPCHILDREN。
  [只换次序时](../../base/crates/host/src/calls.rs)沿用[原有算法](restack.md)算哪些地方换了遮挡。
  变化碰到父窗客户区且父窗不裁孩子时，在 WM_WINDOWPOSCHANGING 和 WM_WINDOWPOSCHANGED 中间擦父窗。
  两次中间不取消息也要擦两次。先记更新区，放开窗口表锁才交给已有的擦背景流程。原来推迟擦背景和等外层画完的路径保留。

## 单显示器、无窗口、同进程

起点 115c00315。先取原题前 30 行，略过 elsewhere 的另一线程和子进程。改后用新增的 --local 复跑，和略去该调用的版本逐字节一致。
每种位数都只有上述四行变化，屏幕采样不变。下表把 info_framed 也算在 30 行内，不拿它给整卷改底。

~~~text
x86_64 30 23 27 lost 0 changed ['Shape/grow', 'Shape/kid', 'Shape/kid_off', 'Shape/kid_order']
i686 30 21 25 lost 0 changed ['Shape/grow', 'Shape/kid', 'Shape/kid_off', 'Shape/kid_order']
~~~

节选 grow 的 up、kid_off 的 o0085 区域和 kid_order 的即时消息，每对先旧后新。新值和真机相同。

~~~text
Shape/grow 3:130,90,180,100/130,100,150,140/200,100,260,140/200,140,260,150/150,150,260,180
Shape/grow 3:200,100,260,150/150,150,260,180
Shape/kid_off 0,0,15,34/34,0,35,34/0,34,35,35
Shape/kid_off -45,-25,35,-24/-45,-24,-44,34/-25,-24,15,34/34,-24,35,34/-45,34,35,35
Shape/kid_order msgs: k0046:13 k0047:1813 o0046:13 o0047:1813
Shape/kid_order msgs: k0046:13 t0014 k0047:1813 o0046:13 t0014 o0047:1813
~~~

另用 64 位同进程原题逐行比，重复行按出现次数算。reshape 的 main 分八次跑，前五组按 2、2、1 分，第三段加两次 pump 变体，
后十组每两组一段，最后一段加 order。合计 186 行。四列依次是题、相同、底、输出行数。

~~~text
repaint 434 434 450
mixpaint 150 150 150
ncclip 269 269 319
movepaint 562 562 580
updateclip 12 12 12
reshape 183 183 186
~~~

仍差 given 的旧区域句柄类型、mirror 放大后的画面、info_framed 边框色，32 位还差 wrong、wrong_get 的错误码。
--edges 新增四组撤形状和十六组换序，两种位数各 20 行完全相同。[真机补问](questions-for-windows.md#self-a-048b139)还没有答卷。
第一次给兄弟窗标记的 (1,1) 到 (9,9) 已在变化范围内，分不出它有没有并进边框消息。
改在交集外标记后，底座 Edge/off_01 的 other 多了 60,40,68,48，o0085 仍是五块，实际能画的只有那一小块。
没有按这些输出另加分支。实屏和跨进程待验。

## 复跑

在有 rt 的 Mac 验收副本根目录执行。最后一行在沙盒外跑完整卷，检查 thread、abroad 和 abroad_after。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/shape.XXXXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -static tools/nt-answers/shape.c -lgdi32 -luser32 -o "$d/$a.exe"
    for mode in local edges; do
        (cd "$KEAINIE_HOME" && timeout --foreground 55 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe" "--$mode") |
            tr -d '\r' > "$d/$a.$mode"
    done
    test "$(wc -l < "$d/$a.local")" -eq 30
    test "$(wc -l < "$d/$a.edges")" -eq 20
    ref=shape
    if [ "$a" = i686 ]; then ref=shape32; fi
    pattern='^Shape/(grow|kid|kid_off|kid_order)[[:space:]]'
    grep -E "$pattern" "tools/nt-answers/$ref/windows-2025.tsv" | tr -d '\r' > "$d/want"
    grep -E "$pattern" "$d/$a.local" | diff -u "$d/want" -
done
cmp "$d/x86_64.edges" "$d/i686.edges"
SMALL_JOBS=1 SMALL_STRICT=1 bash tools/nt-answers/small.sh "$d/keainie-base" "$PWD/rt" "$d/check" shape.c
~~~

## Rust 回归范围

[宿主单测](../../base/crates/host/src/calls/shape.rs)把窗口交给另一条模拟线程，先查未发送的边框和客户区，另核远处的兄弟没被标上。
[窗口集成题](../../base/crates/host/tests/windows.rs)通过系统调用放大窗口、连续换序，记录回调对象和次序。
原树分别把五个边框矩形截成三个、更新区左上角答成 (130,90)、只发 70 和 71。修后对上真机的五个矩形、(150,100) 和 70、20、71。

底座工作区用上节的编译变量和独立的空家，按 x86_64-apple-darwin、aarch64-apple-darwin 串行检查。
每次给 cargo test 加 `--locked -j 3 --target <目标>`，测试都带 `--test-threads=1`。

- base-host 的 lib 取 calls 下的 shape、paint、dpi、scroll、edit、abroad、relate、family、menu、cursor 及 gdi。
- base-nt 的 lib 取 window、paint、shape、region、xform、gdi、scroll、scroll_area、menu。
- base-host 另跑 gdi、window_calls。仅 x86_64 有 windows，略过 stage_*、idle_window 和 placement_cost。
