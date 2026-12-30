# B172　积压投递时查队列状态

微软 [GetQueueStatus](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getqueuestatus) 的高字是当前在队的种类。
[MsgWaitForMultipleObjectsEx](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-msgwaitformultipleobjectsex)
带 MWMO_INPUTAVAILABLE 时，看过但还没取走的也算。[真机 Window/hk_match](../../tools/nt-answers/window/windows-2025.tsv)
按中快捷键后查全部，高字是 0x88，WM_HOTKEY 同时算投递和热键。

[查状态和等消息](queue-wake.md)共用 [Queue::pending_kinds](../../base/crates/nt/src/queue.rs)。
原来每次拿着队列表的锁，逐条看投递消息里有没有热键，即使只问按键和鼠标，也要把别的投递扫完。
现在用队列是否为空和退出码是否存在判投递，另用一个 usize 记还在队里的热键条数。
新投递热键加一，只看不取不减，取走才减。销毁窗口和撤回试关命令在原来逐条筛掉消息时一起扣掉。
按布局翻译出的字符和只看过的 WM_TIMER 直接排队，都不算热键。低字仍由原来的变化记号和当前种类一起定。

只省下扫投递的部分。输入、到点的计时器、来信和内部事件仍按原来的办法查。PeekMessage 按消息号或窗口找第一条时仍要搜。
新增单测在 64 条普通投递后给两扇窗口投三条热键，撤回试关，先查投递再查两种，只看第一条热键，销毁另一扇窗口。
核对剩下的热键仍能唤醒，取走最后一条后热键位单独清掉，前面 64 条次序不变。

## 同机对照

旧版 6a7d0bb00 和本次修改，各编 x86_64 release。用同一份 rt 和同一个无头单屏临时家，分别跑 64 位和 32 位的[计时程序](../../tools/base-bench/queuestatus.c)。
每种位数十对进程，奇数对先旧，偶数对先新。每进程四轮，去掉首轮，每格取 30 批每次调用平均耗时的中位数。单位纳秒，括号内是新版更快的对数。

只给当前线程投 WM_APP。先用 GetQueueStatus 查掉变化记号，再查 QS_ALLINPUT、查 QS_INPUT、用 QS_POSTMESSAGE 加 MWMO_INPUTAVAILABLE 等零毫秒。
每次都核对返回值。积压 0、1、64 条时每项一万次，1024 和 4096 条时各一千次。最后逐条取回核对次序，清空后再量一投一取。

第一版只改热键记账。积压 4096 条查全部，64 位 2103.85 → 115.80，32 位 2148.95 → 175.70。
但 64 位空查 114.40 → 115.85，一投一取 540.30 → 544.90。第二版只看不取时直接返回，投递和退出共用一次筛选。
没有计时器、内部事件和键鼠输入时，查完投递、热键和重画就能答。下表是第二版与原版重新同场测的结果。

| 位数 | 积压 | 查全部 | 只查输入 | 等已有投递 |
|---|---:|---:|---:|---:|
| 64 | 0 | 112.85 → 113.80 (10) | 112.90 → 113.65 (12) | 234.55 → 229.05 (27) |
| 64 | 1 | 115.20 → 113.25 (27) | 115.20 → 113.35 (25) | 231.55 → 221.55 (29) |
| 64 | 64 | 130.65 → 113.15 (30) | 130.35 → 113.20 (30) | 248.20 → 221.65 (30) |
| 64 | 1024 | 314.40 → 113.35 (30) | 315.95 → 113.15 (30) | 430.55 → 221.50 (30) |
| 64 | 4096 | 2067.10 → 113.35 (30) | 2064.35 → 113.65 (30) | 2178.75 → 221.70 (30) |
| 32 | 0 | 176.05 → 174.15 (21) | 175.80 → 173.60 (20) | 304.35 → 296.00 (27) |
| 32 | 1 | 179.00 → 174.40 (25) | 179.85 → 173.80 (27) | 301.05 → 288.60 (28) |
| 32 | 64 | 195.00 → 176.25 (30) | 195.60 → 174.95 (29) | 317.85 → 290.30 (30) |
| 32 | 1024 | 377.30 → 175.95 (30) | 377.45 → 174.65 (30) | 500.00 → 291.00 (30) |
| 32 | 4096 | 2152.85 → 175.55 (30) | 2152.05 → 175.65 (30) | 2278.25 → 289.65 (30) |

积压 4096 条时，两种位数查全部用时分别少了 94.5% 和 91.8%。64 位空查中位数仍多 0.95 纳秒。
清空后每次 PostThreadMessageW 加 PeekMessageW 取走，合并五种长度共 150 对，64 位 530.15 → 528.55（90 对较快），
32 位 682.05 → 667.95（135 对较快）。这里测的是没有热键的普通投取，不能推算快捷键连发的开销。

## 核对答卷

两种位数改前、改后各对上 66 行，去掉回车后逐行相同。
[窗口卷](../../tools/nt-answers/window/windows-2025.tsv)取 w_queue.h 的 probe_queue 9 行、w_seams.h 的 se_peeked 7 行、
w_shapewin.h 的 hk_* 7 行、w_input.h 从 input_window 到 input_order_filtered 的 22 行、w_focus.h 的 timer_* 16 行。
另有 [MsgAll](../../tools/nt-answers/msgall/windows-2025.tsv) 全部 5 行。
[postmask](questions-for-windows.md#self-a-007b172) 和 [childfilter](questions-for-windows.md#self-a-008b133) 共 8 行改前改后相同，未计入真机对照。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，未验跨进程。

## 沙盒外复测

在备有 rt 的 Mac 仓库根用 bash 跑。对照时分别在旧版和新版跑构建段，把结果放到同一个测试目录下的 old、new 再按上面的次序测。下面只复测当前树。
另跑 events.c 完整卷，含跨进程投递，按 small.txt 两种位数各至少对上 16 行。本次没有实屏和真实软件的队列长度数据。

~~~bash
set -eu
export LC_ALL=C
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_COUNT
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/qs.XXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
(cd base && cargo build --locked --release -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O2 -Wall -Wextra -Werror -static tools/base-bench/queuestatus.c -o "$d/$a.exe" -luser32
    echo "$a"
    (cd "$KEAINIE_HOME" && "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe")
    "$a-w64-mingw32-gcc" -O1 -static tools/nt-answers/events.c -o "$d/events-$a.exe" -lgdi32 -luser32
    (cd "$KEAINIE_HOME" && timeout --foreground 45 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/events-$a.exe") > "$d/raw"
    answer=events
    if [ "$a" = i686 ]; then answer=events32; fi
    tr -d '\r' < "$d/raw" | sort > "$d/got"
    sort "tools/nt-answers/$answer/windows-2025.tsv" > "$d/want"
    same=$(comm -12 "$d/want" "$d/got" | wc -l)
    echo "$a events $same / 16"
    test "$same" -ge 16
done
~~~
