# 线程计时器用完第一段号码以后（B184）

微软 [SetTimer](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-settimer) 规定，窗口为空时，给在用的编号才替换原计时器。
否则系统分配一个号，供 [KillTimer](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-killtimer) 撤销。
[真机卷](../../tools/nt-answers/window/windows-2025.tsv) 的 timer_no_window 确认 WM_TIMER 的 wParam 就是返回值，
timer_proc 确认分派时会调给定的回调。timer_noremove_kill 确认只看不取的旧消息在撤销后还在。

[上次实测](threadtimers.md)已看到第 32769 次新建会重号。这次给最后两只各放一个回调。
旧版先从 0x7fff 降到 1，再给 0x8000。下一次又给 0x8000，按重设处理，第一个回调就丢了。

## 编号的分配和回收

[队列](../../base/crates/nt/src/queue.rs)保留 [ADR 0273](../adr/0273-foreground-focus-timers.md) 的顺序。
用完第一段后从 0x8000 往上给，优先补前面的空位。每条队列按发号顺序每 64 个号用一个整数记占用，
记住从哪个整数开始找空位。新建给零时不再每次扫描已有的计时器。撤销时只在找到对应的线程计时器后释放那一位。
窗口计时器不占线程号。重设保留原位，新建排到最后，已经生成的消息保留原回调。

[宿主](../../base/crates/host/src/calls.rs)只能原样返回 32 位的号。没有可用的非零号或留不出空间时答 0，
不替换已有计时器，不为失败的请求唤醒队列。号码次序和可用范围是底座的选择。真机容量和失败错误码[待答](questions-for-windows.md#self-a-045b184)。

位表按峰值增长，撤销后留给这条队列复用。同时挂 32769 个计时器需 513 个 64 位整数，另有预留容量。
指定在用号重设和撤销仍要找原项。撤销从后面找，移走一项保持其余次序，大批量任意次序撤销仍可能要搬很多次。

## 同一台 Mac 的前后对照

以 5151ad5a8 和改后的 x86_64 release 各跑一轮，同一个 rt，无头、单显示器。
[timerids.c](../../tools/nt-answers/timerids.c) 不带参数时连续给空窗口和 0 号，排序查重后撤销。
带 `--dispatch` 时只有最后两只用 30 毫秒，前面都是 60 秒。只分派题目自己的回调，在回调里核对窗口、消息和号并撤销。
两种位数所得相同，下面先旧后新。

~~~text
TimerIds/batch	count=32769 failed=0 error=0 duplicates=1 missed=0
TimerIds/dispatch	distinct=0 calls=0,1 bad=0
TimerIds/checked	count=32769 failed=0 error=0 duplicates=1 missed=0
TimerIds/batch	count=32769 failed=0 error=0 duplicates=0 missed=0
TimerIds/dispatch	distinct=1 calls=1,1 bad=0
TimerIds/checked	count=32769 failed=0 error=0 duplicates=0 missed=0
~~~

[probe_focus](../../tools/nt-answers/w_focus.h) 新旧版两种位数各 29/29，其中 Window/timer_ 开头的 16 行逐行相同。
[timerpick](../../tools/nt-answers/timerpick.c) 各七行新旧一致，均 bad=0、quick=1。
沙盒提示「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，这里只跑同进程。

## 连续新建和撤掉一半再补齐

沿用[计时程序](../../tools/base-bench/threadtimers.c)，每种位数各十对进程，单双对轮换新旧先后。
每个进程跑四轮，去掉第一轮。每格为 30 次整批中位数，单位为纳秒。每次都核对发号次序、重设和撤销。这是合成负载，没有统计实际软件的并发数量。
计时包括 SetTimer 和记下返回的号，不含撤销、核对、派发。单只计时只有几个时钟刻度。

| 位数 | 个数 | 新建旧 → 新 | 补齐旧 → 新 | 新建、补齐更快的对数 |
| --- | ---: | ---: | ---: | ---: |
| 64 | 1 | 450 → 400 | 300 → 300 | 16、7 |
| 64 | 16 | 3400 → 2900 | 1700 → 1500 | 30、30 |
| 64 | 64 | 15350 → 11100 | 8650 → 5600 | 30、30 |
| 64 | 256 | 115850 → 43700 | 72450 → 22100 | 30、30 |
| 64 | 512 | 367900 → 87800 | 234250 → 43950 | 30、30 |
| 64 | 1024 | 1283900 → 176150 | 826750 → 87800 | 30、30 |
| 32 | 1 | 600 → 500 | 500 → 500 | 17、12 |
| 32 | 16 | 4700 → 4300 | 2400 → 2200 | 26、23 |
| 32 | 64 | 20400 → 16300 | 11100 → 8200 | 30、30 |
| 32 | 256 | 136850 → 64100 | 82450 → 32350 | 30、30 |
| 32 | 512 | 409400 → 128450 | 255950 → 64300 | 30、30 |
| 32 | 1024 | 1363950 → 255700 | 869250 → 127950 | 30、30 |

## 复测

在备有 rt、MinGW 的 Mac 仓库根目录，用 [threadtimers 的脚本](threadtimers.md#复测)编 release、计时和核对原卷。
复测重号、回调和消息筛选，把下列片段接到同一脚本的末尾，沿用临时目录和退出清理。真机命令见[补问](questions-for-windows.md#self-a-045b184)。

~~~bash
for a in x86_64 i686; do
    for t in timerids timerpick; do
        "$a-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -o "$d/$t-$a.exe" -luser32
        run_pe "$t-$a"
    done
    (cd "$KEAINIE_HOME" && "$d/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$d/timerids-$a.exe" --dispatch)
done
~~~
