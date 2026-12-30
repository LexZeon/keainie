# 计时器还没到点时取消息（B184）

挂 1024 个还没到点的计时器时，PeekMessageW 查空的中位耗时在 64 位程序里少了 82.9%，32 位少了 79.0%。
没有计时器时，两种位数都略慢。

依据微软 [PeekMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-peekmessagew)、
[GetQueueStatus](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getqueuestatus)、
[MsgWaitForMultipleObjectsEx](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-msgwaitformultipleobjectsex)
和[真 Windows 的 `Window/timer_*`](../../tools/nt-answers/window/windows-2025.tsv)。
到点前取不到计时器生成的 WM_TIMER。到点后投递的先取，只看生成的那条再撤销计时器，仍能取到。
[ADR 0273](../adr/0273-foreground-focus-timers.md) 记了底座生成消息和重算间隔的时机。

## 锁里少查哪几遍

[上次](threadtimers.md)量的是一批线程计时器从无到有。这次看它们都已经挂好、还没到点的一段。
[宿主](../../base/crates/host/src/calls.rs)每次在队列表的锁里更新时刻。
[队列](../../base/crates/nt/src/queue.rs)原来按上次、本次时刻各查一遍，决定是否标记新来的 QS_TIMER。
取空时还要再找一遍到点的计时器，查状态和零超时等消息也要另查当前有没有。挂 1024 个时一次查空就看 3072 项。

现在每个队列用一个 u64 记下所有到点时刻的下界。第一个计时器定下这个值，新建和重设能把它提前。
撤销、随窗口销毁、取走后重新计时都不会让其余项更早到点，先留着原值。走到这个值再查表。
发现现在表里有一项在上次就已到点，便停止查找，沿用原先的变化标记。否则这一遍也找到了真正的最早时刻，更新下界。
这样既不用每次查空扫表，也不用每取一条就为维护最小值扫完整张表。

到点后仍按设立次序找第一条符合条件的消息。等消息仍按这次的窗口、消息号、种类和插入符等事务算准确时间。
没有扩展空队列的捷径，仍处理内部事件和输入。实际有消息到点、按窗口筛选时仍可能查完整张表。

## 交替计时

从 cc9a511a7 和改后工作树各编 x86_64 release。同一台 Mac、同一份 rt，无头、单屏。计时期间本轮没有同时编译或跑别的题，未记录系统负载。
[计时程序](../../tools/base-bench/timerpoll.c)在同一线程用 SetTimer(NULL, 0, 60000, NULL) 建一批，
依次量 PeekMessageW 查空、GetQueueStatus(QS_TIMER)、带 MWMO_INPUTAVAILABLE 等 QS_TIMER 零毫秒、
投一条线程消息再取走、重设第一个号。逐次核对返回值和投取的序号，最后逐个撤掉。
每轮按表中数量从小到大跑。每项做一万次，256 个起改做两千次。每进程四轮，首轮预热丢弃。
每种位数各八对进程，奇数对先旧，偶数对先新。取剩下 24 批每次调用的纳秒中位数，括号里是同轮新版用时更短的对数。

| 位数 | 个数 | 查空 | 查状态 | 等零毫秒 | 一投一取 | 重设 |
|---|---:|---:|---:|---:|---:|---:|
| 64 | 0 | 85.95 → 87.15 (12) | 115.15 → 113.25 (16) | 240.65 → 236.10 (19) | 557.75 → 548.50 (16) | — |
| 64 | 1 | 289.00 → 277.75 (21) | 121.30 → 115.80 (20) | 252.15 → 235.80 (24) | 558.30 → 545.25 (18) | 171.25 → 164.75 (19) |
| 64 | 8 | 292.85 → 281.80 (21) | 131.30 → 115.65 (24) | 263.60 → 237.15 (24) | 559.25 → 549.65 (18) | 176.90 → 164.75 (23) |
| 64 | 64 | 359.50 → 279.20 (24) | 209.15 → 117.40 (24) | 359.90 → 239.80 (24) | 607.45 → 545.55 (24) | 223.70 → 166.70 (24) |
| 64 | 256 | 646.80 → 281.85 (24) | 512.85 → 116.70 (24) | 775.25 → 239.70 (24) | 803.70 → 548.25 (24) | 414.55 → 163.80 (24) |
| 64 | 1024 | 1634.70 → 279.90 (24) | 1630.90 → 116.20 (24) | 2305.60 → 238.95 (24) | 1529.05 → 552.45 (24) | 1147.00 → 167.05 (24) |
| 32 | 0 | 153.25 → 157.80 (8) | 182.50 → 179.00 (15) | 316.35 → 311.90 (19) | 703.35 → 698.40 (13) | — |
| 32 | 1 | 362.90 → 357.30 (17) | 184.20 → 180.40 (20) | 320.20 → 313.05 (23) | 704.05 → 696.25 (16) | 254.60 → 242.85 (21) |
| 32 | 8 | 370.70 → 355.90 (22) | 193.15 → 180.25 (21) | 335.40 → 311.75 (24) | 702.90 → 696.45 (18) | 260.10 → 241.75 (21) |
| 32 | 64 | 434.15 → 356.30 (24) | 271.00 → 180.25 (24) | 428.95 → 313.10 (24) | 754.40 → 695.25 (24) | 305.35 → 242.85 (24) |
| 32 | 256 | 726.60 → 360.20 (24) | 581.85 → 179.80 (24) | 850.80 → 311.90 (24) | 948.85 → 702.00 (24) | 497.65 → 243.50 (24) |
| 32 | 1024 | 1707.25 → 358.15 (24) | 1697.40 → 179.85 (24) | 2378.85 → 314.80 (24) | 1679.55 → 701.85 (24) | 1225.75 → 242.80 (24) |

挂 1024 个时，五项计时在两种位数的 24 对里都缩短了。只挂一个时，查空少 11.25 和 5.60 纳秒。
没有计时器的空队列仍走原路，中位多 1.20 和 4.55 纳秒。这是合成负载，没有统计真实软件通常挂多少个，也没量帧率。

第一版只改队列，另跑同样八对。64 位等零毫秒从挂一个的 248.65 纳秒涨到挂 1024 个的 481.70 纳秒。
宿主即使已决定返回 WAIT_TIMEOUT，也会查下一次什么时候到点。上表的第二版略去这次计算。
仍先查消息和句柄是否就绪，再判断是否需要睡眠，放锁以后照旧通知空闲。

## 对照答卷

[窗口卷](../../tools/nt-answers/window/windows-2025.tsv)取 probe_focus 的 `Window/timer_` 开头 16 行，
另比 [MsgAll](../../tools/nt-answers/msgall/windows-2025.tsv) 五行。两种位数在改前和改后各对上 21 行。
[timerpick](questions-for-windows.md#self-a-013b133) 七行和 [childfilter](questions-for-windows.md#self-a-008b133)
三行在两种位数上前后一致，真机待答。队列单测固定时刻，另查最早一项提前、延后、撤掉、随窗口销毁、
只看后再撤销，以及两项都到点时按设立顺序取、没取尽时不重复记新。

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
只测了同进程，跨进程和可见窗口未测。

## 沙盒外复测

在备有 rt 和 MinGW 的 Mac 仓库根用 bash 跑当前版本。复测两版时保留同一份计时程序，按上面的次序交替调用两套底座。
每行依次是个数、查空、查状态、等零毫秒、一投一取、重设。另跑计时器、等齐和两份待答题。
跨进程另跑 events 完整卷，核对输出和 small.txt 的下限。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_COUNT
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/timerpoll.XXXXXX")
export KEAINIE_HOME="$d/home" TMPDIR="$d"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${KEAINIE_HOME:?}"' EXIT
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
(cd base && cargo build -j 3 --locked --release --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
printf '%s\n' '#include <windows.h>' '#include <stdio.h>' '#include "w_focus.h"' 'int main(void) { probe_focus(); return 0; }' > "$d/focus.c"
grep '^Window/timer_' tools/nt-answers/window/windows-2025.tsv > "$d/want"
run_pe() { (cd "$KEAINIE_HOME" && timeout --foreground 45 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$1.exe"); }
for a in x86_64 i686; do
    echo "$a"
    "$a-w64-mingw32-gcc" -std=c11 -O2 -Wall -Wextra -Werror -static tools/base-bench/timerpoll.c -o "$d/bench.exe" -luser32
    run_pe bench
    for t in focus msgall timerpick childfilter; do
        src="tools/nt-answers/$t.c"
        if [ "$t" = focus ]; then src="$d/focus.c"; fi
        "$a-w64-mingw32-gcc" -O1 -static -Itools/nt-answers "$src" -o "$d/$t.exe" -luser32
        run_pe "$t" > "$d/$t.out"
        tr -d '\r' < "$d/$t.out" | grep -E '^(Window/timer_|MsgAll/|TimerPick/|ChildFilter/)' > "$d/$a-$t"
    done
    diff -u "$d/want" "$d/$a-focus"
    diff -u tools/nt-answers/msgall/windows-2025.tsv "$d/$a-msgall"
    cat "$d/$a-timerpick" "$d/$a-childfilter"
done
echo "$d"
bash tools/nt-answers/small.sh "$d/keainie-base" "$KEAINIE_BASE_RT" "$d/events.out" events.c
~~~

## 收尾检查

底座双架构全目标 Clippy 禁警告通过。两种架构各跑过 NT 181 项、宿主 13 项，
覆盖队列、窗口、计时器、输入、闲置、宿主取消息和等齐，跳过手动计时 far_child_cost。
window_calls 里的 adjust_window_rect_adds_the_frame 最后一问特意不给 win32u 版本确认。
它要求答 0xC0000002、矩形不动，日志会有「底座还没做这个系统调用的这种用法：NtUserCallTwoParam（0x60）」。
