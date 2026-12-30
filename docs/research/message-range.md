# 按消息号取消息时跳过无关的重画和计时器（B172）

微软 [PeekMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-peekmessagew)、
[GetMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getmessagew) 的消息号含两端，两个零才表示全要。
[真 Windows 的窗口卷](../../tools/nt-answers/window/windows-2025.tsv)里，range_peek、range_get 取完范围内的消息后还能取回另一条。
seam_peek_all_none 按号取空后，重画还算新来。last_filter_* 只要某个窗口时，若先轮到另一扇无关的窗口，就取不到重画。

[上次](input-status.md)只跳过了没有所需种类的键鼠输入。程序按消息号查键盘，例如 0x100 到 0x109，
若有多个子窗需要重画，[原队列](../../base/crates/nt/src/queue.rs)还会拿着队列锁去锁窗口表，
按层次、前后和透明样式选出一扇，最后才发现不要 WM_PAINT。有计时器到点时，也逐个查看再排除 WM_TIMER。

现在取消息沿用判断哪些种类已看过时算出的 QS_PAINT。范围外跳过选窗，范围内仍先选再筛窗口。
有计时器且可能到点时，先看种类和消息号，再照设立次序查到点时刻和目标窗口。没有给队列添字段。
清新来标记的规则没动，特别是不能把排除 WM_PAINT 时保留标记的规则套给计时器。
程序投来的同号消息、退出码、键鼠和已生成的计时器消息仍在原来的位置处理。

单测让两窗待画，另有一个带回调的计时器到点。取三个范围都落空，再单取计时器，旧版问重画次序四次，新版零次。
另核对范围贴着 WM_PAINT、只要没轮到的窗口、回调参数和鼠标停留时限。

## 同机交替计时

以 768d1d271 加同一份[计时测试](../../base/crates/nt/tests/message_range.rs)作旧版。
两架构各八对 release 进程，奇数对先旧，偶数对先新。每进程每格四轮，丢掉首轮。
每轮两万次，窗口和计时器合计达到 128 时两千次。列出 24 批每次调用平均耗时的中位数，单位纳秒，括号内为新版更快的对数。

每次取前推进模拟时钟 10 毫秒，计时器周期也是 10 毫秒。第一列计时只看键盘，第二列单算同一范围的等待时刻，均应答空。
第三列不限范围，直接取走，逐次核对最先建立的子窗、父窗的第一个计时器或空队列。
子窗一直欠着重画。两项取消息的时间都含 tick。只量 Rust 队列和窗口表，不含宿主队列锁、系统调用或实际画图。

| 架构 | 待画子窗 | 到点计时器 | 只看键盘 | 求等待时刻 | 不限范围取走 |
|---|---:|---:|---:|---:|---:|
| x86_64 | 0 | 0 | 6.74 → 6.13 (24) | 2.55 → 2.65 (5) | 6.66 → 6.14 (24) |
| x86_64 | 1 | 1 | 9.52 → 7.67 (24) | 3.95 → 4.11 (6) | 19.18 → 19.34 (13) |
| x86_64 | 16 | 0 | 102.23 → 6.14 (24) | 2.65 → 2.65 (4) | 113.69 → 113.56 (13) |
| x86_64 | 128 | 0 | 691.13 → 6.19 (24) | 2.67 → 2.67 (6) | 702.98 → 702.61 (14) |
| x86_64 | 0 | 128 | 73.23 → 7.69 (24) | 4.15 → 4.12 (13) | 11.67 → 10.83 (23) |
| x86_64 | 0 | 1024 | 490.07 → 7.69 (24) | 4.15 → 4.12 (13) | 11.69 → 10.83 (24) |
| x86_64 | 16 | 16 | 110.19 → 7.67 (24) | 4.11 → 4.11 (6) | 114.33 → 114.21 (14) |
| aarch64 | 0 | 0 | 5.81 → 4.91 (24) | 1.52 → 1.53 (4) | 6.05 → 4.90 (24) |
| aarch64 | 1 | 1 | 7.87 → 5.52 (24) | 1.99 → 2.03 (3) | 14.11 → 13.79 (18) |
| aarch64 | 16 | 0 | 63.15 → 4.91 (24) | 1.53 → 1.53 (8) | 71.38 → 71.09 (17) |
| aarch64 | 128 | 0 | 431.78 → 4.94 (24) | 1.54 → 1.54 (8) | 437.72 → 437.20 (16) |
| aarch64 | 0 | 128 | 72.04 → 5.54 (24) | 2.06 → 2.04 (16) | 8.60 → 8.08 (24) |
| aarch64 | 0 | 1024 | 485.13 → 5.54 (24) | 2.06 → 2.04 (14) | 8.60 → 8.07 (24) |
| aarch64 | 16 | 16 | 70.66 → 5.52 (24) | 2.03 → 2.03 (7) | 71.47 → 71.25 (14) |

两架构只看键盘每组 24 对都快。不限范围时仍要排重画次序，128 窗的差别不到 1 纳秒。
只要时刻、没有计时器时，试过在 due_for_message 里提前按号返回，x86_64 空队列从 2.65 到 4.15 纳秒，
aarch64 从 1.54 到 2.76 纳秒。有 1024 个时旧版也只需约 2～4 纳秒。已撤回那里的改动，表里用的是重测值。
这次不省掉 tick 本身查新到的工作。若只有最后一个计时器到点，更新时钟仍可能查整张表。
实测没有涵盖这种分布、真实软件积压量、键盘到画面的延迟或跨进程竞争。

## 复测

在有 rt、MinGW、timeout 和空 target-cx 的 Mac 测试树根用 bash 跑。若要对照，在旧树带上同一份 message_range.rs，
分别保留 cargo test --no-run 报出的两版计时程序，交替运行八对，参数为 --ignored --nocapture --test-threads=1。
两种位数的窗口题只比队列、计时器和重画过滤三组。最后用完整运行时查跨进程事件、等齐和内部重画，比较 small.txt 里的下限。

~~~bash
set -eo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_COUNT
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/range.XXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
for a in x86_64 aarch64; do
    (cd base && cargo test --release --locked -j 3 --target "$a-apple-darwin" -p base-nt --test message_range -- --ignored --nocapture --test-threads=1)
done
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
(cd base && cargo build --locked --release -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
out=$(find "$b/build" -name winemac.so -print | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
cat > "$d/range.c" <<'SRC'
#include <windows.h>
#include <stdio.h>
#include "w_queue.h"
#include "w_seams.h"
int main(void) {
    if (!probe_queue()) return 1;
    se_register();
    se_peeked("sent", QS_SENDMESSAGE, 0, 0);
    se_peeked("posted", QS_POSTMESSAGE, 0, 0);
    se_peeked("posted_none", QS_POSTMESSAGE, 0x7ff0, 0x7ff1);
    se_peeked("paint", QS_PAINT, 0, 0);
    se_peeked("paint_none", QS_PAINT, 0x7ff0, 0x7ff1);
    se_peeked("all", 0, 0, 0);
    se_peeked("all_none", 0, 0x7ff0, 0x7ff1);
    return 0;
}
SRC
printf '%s\n' '#include <windows.h>' '#include <stdio.h>' '#include "w_focus.h"' 'int main(void){probe_focus();return 0;}' > "$d/focus.c"
printf '%s\n' '#include <windows.h>' '#include <stdio.h>' '#include "w_menubar.h"' '#include "w_paintlast.h"' 'int main(void){probe_paintlast();return 0;}' > "$d/order.c"
want=tools/nt-answers/window/windows-2025.tsv
grep -E '^Window/(send_order_|peek_keep|range_|priority_|queue_quit|queue_setup|seam_peek_)' "$want" > "$d/range.want"
grep '^Window/timer_' "$want" > "$d/focus.want"
grep '^Window/last_filter_' "$want" > "$d/order.want"
for a in x86_64 i686; do
    for t in range focus order; do
        "$a-w64-mingw32-gcc" -O1 -static -Itools/nt-answers "$d/$t.c" -lgdi32 -luser32 -o "$d/$a-$t.exe"
    done
done
for a in x86_64 i686; do
    for t in range focus order; do
        (cd "$KEAINIE_HOME" && HOME="$d" timeout --foreground 40 "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$a-$t.exe") > "$d/$a-$t.raw" 2>"$d/$a-$t.err" || { tail -10 "$d/$a-$t.err"; exit 1; }
        tail -3 "$d/$a-$t.err"
        tr -d '\r' < "$d/$a-$t.raw" | grep -E '^Window/(send_order_|peek_keep|range_|priority_|queue_quit|queue_setup|seam_peek_|timer_|last_filter_)' > "$d/$a-$t.got"
        diff -u "$d/$t.want" "$d/$a-$t.got"
        wc -l "$d/$a-$t.got"
    done
done
for t in msgall.c taskpaint.c events.c; do
    bash tools/nt-answers/small.sh "$d/keainie-base" "$KEAINIE_BASE_RT" "$d/small" "$t"
done
~~~

## 本轮核对

底座双架构各过 279 项 NT、48 项宿主单测。x86_64 另过 8 项 windows 和 6 项 window_calls。
空窗口 5.001976209 秒，空闲唤醒 0，中断唤醒 2。调边框反例特意不确认 win32u 版本，仍提示 NtUserCallTwoParam（0x60）。

本地用 rt 的 DLL 和运行数据，省去 Mono 和 Gecko，单屏、无头。上面三组题按顺序各跑一次，64、32 位各对上
16 行队列和筛选、16 行计时器、7 行重画过滤，逐行相同。只比脚本选出的行。摘录 64 位输出。

~~~text
Window/seam_peek_all_none	got=0 woken=1 new=20
Window/timer_order	status_now=1 first=app second=timer
Window/last_filter_parent	now=B later=T seen=T
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
只跑了同进程三组题。完整运行时和最后三份小题留待沙盒外验。
