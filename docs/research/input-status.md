# 积压键鼠输入时查队列（B172）

微软 [GetQueueStatus](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getqueuestatus) 的高字看仍在队里的种类。
[MsgWaitForMultipleObjectsEx](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-msgwaitformultipleobjectsex)
加 MWMO_INPUTAVAILABLE 后，看过但没取走的输入也算。[真 Windows 的窗口卷](../../tools/nt-answers/window/windows-2025.tsv)
里，Window/input_order 查过键盘后再投递，状态为 0x90008。input_order_filtered 只要键盘时能略过投递。
input_two_moves、input_wheel 里两次操作合成一条。od_rawbuffer 拿走两条原始输入后还留着按键按下、松开。

[上次](queue-status.md)省掉的是逐条找热键。队里积压 WM_INPUT 时，
[队列](../../base/crates/nt/src/queue.rs)仍在锁里逐条算种类，问有没有没取的按键、鼠标键也要找。
现在每条线程的队列分别记着按键、移动、鼠标键和原始输入的条数。两架构的 Queue 都从 1040 增到 1072 字节，每条消息大小不变。

- 追加时才加一。合并移动或滚轮照旧标成新来，条数不变。只看不减，取走时减，钩子拦键也走这一处。
- 按批读原始输入、清输入法组字、销窗都在原来的筛除过程中扣掉实际删除的条目。换焦点只改目标窗。
- 查状态、等消息和补按键状态都不再遍历输入。按种类取消息时，整队都没有要找的种类就跳过输入。
  找得到这种时仍逐条核对消息号和窗口。不限种类时照旧查全部。投递、计时器、重画、内部事件的次序没变。

## 同机交替计时

以 3ba7a5a15 加同一份[计时测试](../../base/crates/nt/tests/input_status.rs)作旧版。两版都用 release，
每架构八对进程，奇数对先旧、偶数对先新。每进程每格跑四轮去首轮。表中是 24 批每次调用平均耗时的中位数，单位纳秒，括号是新版较快的对数。

只在 Rust 队列里放模拟 WM_INPUT。先查掉新标记，再查全部种类、问已有原始输入能否唤醒、只看键盘。每次核对结果。
前四种长度每批五万次，后两种两千次。最后每批五万次追加一条再取队首，逐条核对序号，结束时核对余下的全部序号。
不含宿主取锁、系统调用、设备和窗口过程。x86_64 和 aarch64 是底座测试程序的架构，两者都是 64 位。

| 架构 | 积压 | 查状态 | 能否唤醒 | 只看键盘 | 追加再取走 |
|---|---:|---:|---:|---:|---:|
| x86_64 | 0 | 3.67 → 3.69 (6) | 4.37 → 4.36 (9) | 4.08 → 4.23 (4) | 23.63 → 24.20 (1) |
| x86_64 | 1 | 7.21 → 5.88 (24) | 7.88 → 6.57 (24) | 6.75 → 5.52 (24) | 22.91 → 24.14 (1) |
| x86_64 | 16 | 16.57 → 5.87 (24) | 17.48 → 6.56 (24) | 17.79 → 5.52 (24) | 22.62 → 24.21 (0) |
| x86_64 | 64 | 46.03 → 5.87 (24) | 46.94 → 6.56 (24) | 54.59 → 5.52 (24) | 22.99 → 24.38 (0) |
| x86_64 | 1024 | 639.35 → 5.90 (24) | 640.93 → 6.56 (24) | 796.74 → 5.54 (24) | 22.98 → 24.27 (0) |
| x86_64 | 4096 | 2545.86 → 5.89 (24) | 2545.95 → 6.56 (24) | 3181.88 → 5.54 (24) | 23.26 → 24.49 (1) |
| aarch64 | 0 | 2.09 → 2.06 (10) | 2.61 → 2.68 (11) | 3.16 → 3.96 (0) | 14.79 → 16.25 (0) |
| aarch64 | 1 | 5.39 → 3.37 (24) | 6.14 → 4.06 (24) | 5.52 → 3.83 (24) | 15.33 → 16.93 (0) |
| aarch64 | 16 | 13.50 → 3.37 (24) | 14.85 → 4.06 (24) | 21.25 → 3.83 (24) | 15.34 → 16.96 (0) |
| aarch64 | 64 | 41.14 → 3.37 (24) | 41.45 → 4.06 (24) | 76.37 → 3.83 (24) | 15.50 → 17.14 (0) |
| aarch64 | 1024 | 594.32 → 3.42 (24) | 593.02 → 4.10 (24) | 999.35 → 3.85 (24) | 15.50 → 16.93 (0) |
| aarch64 | 4096 | 2386.52 → 3.44 (24) | 2387.61 → 4.10 (24) | 4127.38 → 3.83 (24) | 15.51 → 17.16 (0) |

有积压时三项查询每组都是 24 对更快。空队列只筛键盘慢了 0.15 和 0.80 纳秒。维护条数有代价，
追加再取走每对操作多花 0.57～1.65 纳秒。只收发、不查状态或筛选种类的程序不一定获益。
试过把扣条数移到处理按键前，与记录键盘来源共用一次分类。x86_64 从空队列追加再取走反而从 22.98 到 34.84 纳秒，
24 对都慢，已撤下这一版。表中用的是取走时就扣条数的一版。

## 复测

仓库根用 bash 跑。要对照旧版，在旧树放入同一份 input_status.rs，只跑计时项。
沙盒外在有 rt、MinGW、timeout 和空 target-cx 的 Mac 测试树跑。另核对 64、32 位的等消息、跨进程事件和窗口卷 33 条键鼠答案。
msgall.c 两种位数各应对上 5 行，events.c 各至少 16 行。键鼠题用无头底座运行，打印和真机不一样的行。
本轮没测真实键鼠积压、Windows 程序端到端耗时或跨进程送达。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/input.XXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
for a in x86_64 aarch64; do
    (cd base && cargo test --release --locked -j 3 --target "$a-apple-darwin" -p base-nt --test input_status -- --include-ignored --nocapture --test-threads=1)
done
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
bash night-tools/small.sh msgall.c events.c
printf '%s\n' '#include <windows.h>' '#include <stdio.h>' '#include "w_input.h"' 'int main(void){probe_input();return 0;}' > "$d/input.c"
grep '^Window/input_' tools/nt-answers/window/windows-2025.tsv > "$d/want"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O1 -static -Itools/nt-answers "$d/input.c" -o "$d/$a.exe" -luser32 -lgdi32
    (cd "$KEAINIE_HOME" && timeout --foreground 30 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a.exe") > "$d/$a.raw"
    tr -d '\r' < "$d/$a.raw" | grep '^Window/input_' > "$d/$a.got"
    diff -u "$d/want" "$d/$a.got" || test "$?" = 1
done
~~~
