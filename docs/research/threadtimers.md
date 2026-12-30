# 一次新建一批线程计时器（B184）

依据微软 [SetTimer](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-settimer)、
[KillTimer](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-killtimer) 和真 Windows 的
[Window/timer_no_window、timer_reset、timer_noremove_kill](../../tools/nt-answers/window/windows-2025.tsv)。
窗口给 NULL 时用返回的号撤销，WM_TIMER 的 wParam 也是这个号。底座从 0x7fff 向下发号是
[ADR 0273](../adr/0273-foreground-focus-timers.md) 的选择，真机题没要求这个次序。

[上次](msgspeed.md)重设的是同一个窗口上的同一个号。这次是同一个线程连续建许多互不相同的计时器。
[宿主](../../base/crates/host/src/calls.rs)在队列表的锁里调用 [Queue::set_timer](../../base/crates/nt/src/queue.rs)。
原来每试一个号，都要从头找它有没有被用过。顺序建第 1024 个时，前 1023 个候选号分别看 1 到 1023 项，
再看 1023 项才能确定下一个号可用。批量建的比较次数随个数的三次方增长。

现在有 n 个计时器就只须考虑最大的 n + 1 个候选号，最多看完整个号段。扫一遍表，每个在用的线程号记一位。
窗口计时器不占位。找到第一个空位即可追加，无须再核对是否重号。少于 64 个时用一个局部整数，
更多时临时分配最多 4096 字节，不给队列常驻加表。重设仍在原位，撤掉再建仍追加在尾部。
没改到期时间、唤醒、消息过滤和回调。每次设置仍要巡查计时器，整批新建仍是平方量级。

## 同机交替计时

用 35245d491 和这次修改各编 x86_64 release，沿用同一份 rt。无头、单屏，[计时程序](../../tools/base-bench/threadtimers.c)
分别编成 64、32 位。每种位数跑十对进程，奇数对先旧，偶数对先新。每个进程依次建下表六种数量，跑四轮去掉第一轮。
每行是 30 对的中位数，单位为每批纳秒。末列分别是新建和补齐用时缩短的对数。

每次用 SetTimer(NULL, 0, 60000, NULL) 新建，检查所有返回值，重设最后一个，再从后往前撤掉下标为偶数的。
补齐时仍给 0，逐个检查拿到的号和最后的撤销结果。两段都只计新建调用和写回编号。没量等待、派发和跨线程争锁。

| 位数 | 个数 | 新建旧 → 新 | 补齐旧 → 新 | 快几对 |
|---|---:|---:|---:|---:|
| 64 | 1 | 500 → 500 | 300 → 300 | 13、6 |
| 64 | 16 | 4550 → 3700 | 2400 → 1900 | 29、29 |
| 64 | 64 | 40050 → 17400 | 23300 → 10000 | 30、30 |
| 64 | 256 | 1538750 → 142400 | 978400 → 91750 | 30、30 |
| 64 | 512 | 11406200 → 465350 | 7140500 → 305950 | 30、30 |
| 64 | 1024 | 87283250 → 1642400 | 54244200 → 1092150 | 30、30 |
| 32 | 1 | 1000 → 600 | 500 → 500 | 19、17 |
| 32 | 16 | 5850 → 4900 | 3100 → 2500 | 29、30 |
| 32 | 64 | 45250 → 22300 | 26000 → 12350 | 30、30 |
| 32 | 256 | 1560050 → 160650 | 990550 → 101200 | 30、30 |
| 32 | 512 | 11416900 → 501800 | 7120050 → 324600 | 30、30 |
| 32 | 1024 | 87462250 → 1705900 | 54208000 → 1125550 | 30、30 |

单个的读数只有几个时钟刻度，不据此判断收益。一次建 1024 个的耗时两种位数都少了约 98%。
这是合成负载，未统计实际软件建多少个，也没测真实窗口的帧率。

## 回归和边界

只编 [w_focus.h](../../tools/nt-answers/w_focus.h) 的 probe_focus，取 Window/timer_ 开头的 16 行。
新旧版、两种位数逐字对上 Windows Server 2025 的记录。单测另查跨 64 位分界的空号、同号窗口、重设和到期次序、最后的 1 号及稀疏小号。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，没测跨进程。

原来的 1 到 0x7fff 都用完后会给 0x8000，再申请会替换这个号。新版两种位数跑 [补题](../../tools/nt-answers/timerids.c)
均得 `TimerIds/batch count=32769 failed=0 error=0 duplicates=1 missed=0`。旧版这处只核对了代码，没有跑到上限。
真 Windows 的容量、失败和错误码[待答](questions-for-windows.md#self-a-006b184)，保留原处理。

## 复测

在有 rt 和 MinGW 的 Mac 仓库根用 bash 运行。下面量当前树一份，复测上表时在两份树用同一份计时程序，按前述次序交替启动。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/timers.XXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
(cd base && cargo build --locked --release -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
printf '%s\n' '#include <windows.h>' '#include <stdio.h>' '#include "w_focus.h"' 'int main(void) { probe_focus(); return 0; }' > "$d/focus.c"
for a in x86_64 i686; do
 "$a-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static tools/base-bench/threadtimers.c -o "$d/bench-$a.exe" -luser32
 "$a-w64-mingw32-gcc" -O1 -static -Itools/nt-answers "$d/focus.c" -o "$d/focus-$a.exe" -luser32
done
run_pe() { (cd "$KEAINIE_HOME" && "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$1.exe"); }
grep '^Window/timer_' tools/nt-answers/window/windows-2025.tsv > "$d/want"
for a in x86_64 i686; do
    echo "$a"
    run_pe "bench-$a"
    run_pe "focus-$a" > "$d/focus"
    tr -d '\r' < "$d/focus" | grep '^Window/timer_' > "$d/got"
    diff -u "$d/want" "$d/got"
done
~~~
