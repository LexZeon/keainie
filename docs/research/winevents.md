# 窗口事件攒起来以后，取一批要多久（B139①）

依据 [SetWinEventHook](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwineventhook)、
[NotifyWinEvent](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-notifywinevent)、
[ADR 0328](../adr/0328-resident.md) 和真 Windows Server 2025 的 [Events/when、threads](../../tools/nt-answers/events/windows-2025.tsv)。
用 WINEVENT_OUTOFCONTEXT 登记异步钩子，可以只听自己的线程。窗口事件能叫醒等 QS_SENDMESSAGE 的线程，
有投递消息可取时先取投递消息。等别的线程回信时，窗口事件仍留在队里。

[上一次](resident.md)量了没装钩子时报事件的开销。[同线程消息](msgspeed.md)量了投一条、取一条。
这次量的是装了钩子以后，窗口标题、列表项等连续变化，监听线程回来取消息时积了一批通知的情形。

## 扫了多少遍

[宿主](../../base/crates/host/src/calls.rs)在队列锁内挑一件事，放锁后才进窗口过程或钩子。原来每挑一次，
[Queue::due](../../base/crates/nt/src/queue.rs) 都从头查有没有优先处理的来信。8192 件都是异步窗口事件时，
光是逐件取走就要查 8192 + 8191 + … + 1 共 33558528 次，还没算头一次取普通消息。

现在每个队列记一位。只有放进来信才置位。完整找过一次、轮到别的事或没有事可取，才清掉。
等回信时跳过异步回调和输入法事件，这一路找不到也不清。撤掉来信可能多扫一遍。清掉以后新来信立即置位，
所以钩子里再取消息也用当时的队列。仍逐件送达，每次都核对钩子还在。没改唤醒、过滤、上限或回调时机。
若队尾反复进来优先消息，或过滤器不要窗口事件，仍可能反复扫描。

## 同机交替量

[计时程序](../../tools/base-bench/winevents.c)在隐藏窗口上先投递 WM_APP，再用 NotifyWinEvent 连报指定件数的
EVENT_OBJECT_NAMECHANGE。每件给 OBJID_CLIENT 和递增的子编号。取回 WM_APP 时检查还没收到回调，
再用 PeekMessageW 把队列取空。逐件核对线程、窗口、事件号、对象、顺序和总数。第二段包含取 WM_APP、回调和末次查空。

在同一台 Apple 芯片 Mac 上用 16849efb 和本次修改各编 x86_64 release，同一份 rt，无头单屏。
每种位数各开十对进程，奇数对先旧后新，偶数对调换。每个进程依次跑表里五种大小，四轮去掉首轮，
取剩下 30 批的中位数。下表是**每批纳秒**，快几对只比第二段。

| 位数 | 件数 | 报事件，旧 → 新 | 送完，旧 → 新 | 送完用时变化 | 快几对 |
|---|---:|---:|---:|---:|---:|
| 64 | 1 | 1150 → 550 | 1950 → 1250 | −35.9% | 27 |
| 64 | 32 | 6200 → 6300 | 8900 → 8200 | −7.9% | 28 |
| 64 | 512 | 94950 → 94900 | 180900 → 117400 | −35.1% | 30 |
| 64 | 2048 | 380400 → 378250 | 1524000 → 468600 | −69.3% | 30 |
| 64 | 8192 | 1518750 → 1511800 | 24796950 → 1875800 | −92.4% | 30 |
| 32 | 1 | 2750 → 2300 | 11150 → 10400 | −6.7% | 15 |
| 32 | 32 | 8800 → 8600 | 188700 → 189100 | +0.2% | 14 |
| 32 | 512 | 130800 → 130050 | 3050150 → 2983900 | −2.2% | 28 |
| 32 | 2048 | 524850 → 521400 | 13377900 → 11957550 | −10.6% | 30 |
| 32 | 8192 | 2087850 → 2069750 | 72634800 → 47767650 | −34.2% | 30 |

单件紧跟上一轮最大批，本次读数以 100 纳秒为单位，不据此判断单件收益。32 位每批 32 件的差距也在波动内。
两种位数 8192 件每对都变快。没有拆开 WoW64 回调计时，也没有量跨进程传递或真实桌面的帧率。

## 回归和外验

[events.c](../../tools/nt-answers/events.c) 在临时副本去掉 main 里调用 elsewhere() 的一行，保留同进程部分。
两种位数各 23 行，去回车后改前改后逐字相同，when、threads 和两条 unhook_inside 都和真机相同。
各对上 15 行，仍差 top_state、button、edit、loop_menu、loop_move、errors 和两条 `notify_*_thread`。
完整卷下限是 16，另有 child、abroad 两行，这里没有验完整卷。沙盒报
「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。

沙盒外在有 rt 和 MinGW 的 Mac 仓库根目录运行。下面一轮量当前树并跑完整卷。比较时在两份树放相同的计时程序，
按上面的次序交替运行两份产物。每份完整卷按相同行数计分，仍需核对差异行。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/winevents.XXXXXX")
export TMPDIR="$d" KEAINIE_HOME="$d/home"
mkdir "$KEAINIE_HOME"
trap 'rm -rf "${d:?}"' EXIT
(cd base && cargo build --locked --release -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/release"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$d/"
run_pe() { (cd "$KEAINIE_HOME" && "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/$1.exe"); }
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static tools/base-bench/winevents.c -o "$d/bench-$a.exe" -luser32
    run_pe "bench-$a"
    "$a-w64-mingw32-gcc" -O1 -static tools/nt-answers/events.c -o "$d/events-$a.exe" -lgdi32 -luser32
    run_pe "events-$a" > "$d/output"
    answer=events
    if [ "$a" = i686 ]; then answer=events32; fi
    export LC_ALL=C
    tr -d '\r' < "$d/output" | sort > "$d/got"
    sort "tools/nt-answers/$answer/windows-2025.tsv" > "$d/want"
    comm -12 "$d/got" "$d/want" | wc -l
    comm -23 "$d/got" "$d/want"
done
~~~
