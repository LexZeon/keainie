# 常驻程序的热键、气泡和窗口事件，2026-12-27

[ADR 0328](../adr/0328-resident.md) 记了依据、共享表和限制。这轮只跑无窗口。
宿主是本克隆重编的 x86_64 调试版，运行时是本克隆的 cx-things/rt。下文的两种位数指 Windows 程序。
台子测到了登记、跨进程互斥、排队和回调。没有试 Mac 桌面的 Carbon 事件、通知授权、点击和消失。

**2026-12-27 问过真 Windows Server 2025**（两种位数答得一样，答案在 `tools/nt-answers/resident-*/windows-2025.tsv`）：热键 6 行一字不差；
气泡 7 行差 1 行，前一个还占着时再来一个 NIF_REALTIME 的，那边 `Shell_NotifyIcon` 答 0，我们答 1；窗口事件 4 行差 1 行，
给没有标题栏的 STATIC 改字，那边不报 EVENT_OBJECT_NAMECHANGE，我们报了。事件那份题改过两回：窗口拿到焦点时系统在同一条线程里还会建输入法的窗口，
只记一个「目标」会记错，现在一扇扇分开记。

## 无窗口台子

[热键题](../../tools/nt-answers/resident-hotkey.c) 先销毁一扇窗口、结束一条线程，各自的键都能重新登记。
父进程登记 Ctrl+Alt+F9 加 MOD_NOREPEAT，子进程不带防重复登记同一键，另占 F8 直接走。
父进程立刻能占 F8。台子两个数都用十六进制，`hotkey 3 78` 走系统事件的入口，收到的修饰没有 4000。
两种位数的标准输出相同。

```text
Hot/window	1 1
Hot/thread	1 1
Hot/first	1
Hot/child	0 1409 1
Hot/after	1
ready
Hot/hit	3 0003 0078
Hot/remove	1 1
END

resident-stage OK
```

[气泡题](../../tools/nt-answers/resident-balloon.c) 用版本 4，号 1234002a。
普通无窗口运行只记一句，不把标题和正文放进日志。有台子时，只有显式要求点或超时才模拟显示和结束。
第一条用警告，第二条用实时、自定义图、静音。第三条发完立刻清空，再点没有回调。64 位摘录，32 位的窗口号不同。

```text
Bubble/modify	1
ready
Bubble/event	0402 002a
Bubble/event	0405 002a
Bubble/modify	1
second
Bubble/event	0402 002a
Bubble/event	0404 002a
Bubble/modify	1
Bubble/modify	1
cleared
END
 > tray
tray 1 hwnd=220020 id=305397802 v=4 hidden=0 image=1 tip="" title="Title" text="one" flags=12 realtime=false custom=false
.
> trayballoon 1 click
balloon 1 click
.
> tray
tray 1 hwnd=220020 id=305397802 v=4 hidden=0 image=1 tip="" title="Title" text="two" flags=14 realtime=true custom=true
.
> trayballoon 1 timeout
balloon 1 timeout
.
> tray
tray 1 hwnd=220020 id=305397802 v=4 hidden=0 image=1 tip="" title="" text="" flags=0 realtime=false custom=false
.
> trayballoon 1 click
.

resident-stage OK
```

[窗口事件题](../../tools/nt-answers/resident-events.c) 让子进程等父进程装好钩子后自己动自己的窗口。
这道题用有名字的事件同步，不靠跨进程发窗口消息。A 到 K 是指定子进程的钩子，a 到 k 是所有进程跳过自己，
另有一个只收父进程、跳过自己线程的钩子。用 NotifyWinEvent 加孩子号标记的十一件事是前台、建、显示、改字、
移动、开始和结束拖动、最小化和恢复、藏、销毁。后装先叫。own 计不该收到的自己线程的事，bad 计线程、事件或过滤错误。
79f 是窗口操作自己引发的位图，按上面的次序从低位起。只有拖动开始和结束没做真实动作，只测了显式通知。

```text
Listen/hooks	1 1 1
Listen/order	AaBbCcDdEeFfGgHhIiJjKk own=0 bad=0
Listen/window	79f
Listen/child	0
END

resident-stage OK
```

INCONTEXT 没模块答 0 和 1428。参数有效、给了模块的答句柄，本进程照旧当场回调，跨进程不注入 DLL，也不做异步替代。旧题摘录：

```text
Events/incontext	hook=1 at_once: t:800c:0:0 thread: t:800c:0:0 un=1
```

## 旧题逐行比

旧题用同一个运行时，改前和改后直接 diff -u 标准输出，不删行。tray 的 11 行含 END。台子另跑旧的 tray-stage.py。

```text
x86_64 hotkey 0 resident-stage OK
x86_64 balloon 0 resident-stage OK
x86_64 events 0 resident-stage OK
x86_64 tray 0 tray-stage OK
trayx86_64 diff=0 rows=      11
eventsx86_64 diff=0 rows=      25
i686 hotkey 0 resident-stage OK
i686 balloon 0 resident-stage OK
i686 events 0 resident-stage OK
i686 tray 0 tray-stage OK
trayi686 diff=0 rows=      11
eventsi686 diff=0 rows=      25
```

和仓库真 Windows 2025 的整行比较，托盘 8/10，位置、删后的矩形仍是 80004001（[0325](tray.md)）。
窗口事件 15/25，差在 top_state、button、edit、loop_menu、loop_move、errors、notify_at_once_thread、
notify_later_thread、child、abroad。两种位数改前也一样。旧题要跨进程 PostMessage、SendMessage 和 SetProp。
沙盒里原有 peer 通道开不了，不能用它验证双向问话，没另开通道。两种位数都还有以下输出。

```text
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
Events/child	hook=1,777 theirs: - mine: -
Events/abroad	hook=1,777 text: - move: - hide: - notify: - mine: - theirs=0,0,1400,- thread=0,1444 text: - all=1,777 text: - dead=1,777
```

## 没人收听时

[计时题](../../tools/base-bench/resident.c) 用 QueryPerformanceCounter。改前改后用同一对 exe，第一轮热身，后五轮各取中位数。
单位是纳秒，显示和藏、建和销毁各算一对。操作次数依次是 40000、4000、1000、200、200。

| 调用 | 64 位改前 | 64 位改后 | 32 位改前 | 32 位改后 |
|---|---:|---:|---:|---:|
| NotifyWinEvent | 573.3 | 621.3 | 679.0 | 728.7 |
| SetWindowTextW | 9804.0 | 8989.9 | 11070.4 | 10411.3 |
| SetWindowPos | 39059.0 | 34350.8 | 84908.0 | 80482.4 |
| ShowWindow 两次 | 107076.5 | 95349.5 | 231651.5 | 217955.0 |
| CreateWindowW 和 DestroyWindow | 104222.0 | 94096.0 | 229940.0 | 217988.0 |

窗口的四组操作这次没变慢。没有订阅时，原来本进程的标志之外只读一个共享字，不上锁、不读窗口、不入队、不起接收线程。
单报事件仍多 48.0 和 49.7 纳秒（8.4% 和 7.3%），没达到零开销。中间一版缓存共享字地址后曾量到 559.1、659.3，
后续构建没保持住。不能把别的几组数值降低当成确定的加速。以下是最后一轮原始输出，先 64 位后 32 位。

```text
 619.2 8885.6 34906.7 103749.0 99598.5
 621.3 8965.3 34640.6 98672.0 95226.0
 619.7 8993.8 34675.4 95242.5 94016.0
 621.5 9026.8 34346.3 95755.0 93614.0
 621.3 8989.9 34328.9 95349.5 94096.0
 620.7 8940.4 34350.8 95198.0 94143.5
 734.9 10673.5 82252.0 220308.5 222583.0
 725.9 10411.3 80482.4 230951.0 225013.0
 731.1 10564.1 81910.4 217955.0 217988.0
 726.1 10284.8 80203.6 219764.5 223754.0
 742.5 10447.8 81037.2 217097.0 217958.0
 728.7 10304.1 78905.8 213339.0 214146.5
```

## 故意改坏

都是重编宿主、跑 64 位题，脚本断言退出 1，再恢复。上面最后一轮的两种位数都在恢复后跑的。

1. 共享锁的键把 MOD_NOREPEAT 也算进去。同一组键让两家都占到了。
2. 把点击号从 405 改成 404。第一次就报超时。
3. 接收时倒过来遍历钩子。同一事件先装的先听到了。

```text
Hot/child	1 777 1
AssertionError
破坏后退出 1

Bubble/event	0402 002a
Bubble/event	0404 002a
AssertionError
破坏后退出 1

Listen/order	aAbBcCdDeEfFgGhHiIjJkK own=0 bad=0
AssertionError
破坏后退出 1
```

## 检查的范围

同一份代码在根目录和 base 各跑 cargo fmt --all --check，Clippy 用 --offline --locked --all-targets -j 4 -- -D warnings。
rootcl 是根目录。后三个是底座，依次给 --target x86_64-apple-darwin、不给目标、给 --target aarch64-apple-darwin。
第一次默认目标和 arm64 提醒两个方法没用到，给只在 x86_64 调用的 event_mask 和 wait_event 加了同样的编译条件，再跑如下。

```text
rootfmt=0
rootcl=0
basefmt=0
xcl=0
basecl=0
armcl=0
nice: setpriority: Operation not permitted
```

nice 自己继续执行了命令，未能调低优先级，没有换办法调或提权。target-cx 起初已有 1732368 KiB，
台子和检查期间一次读到 1961256 KiB。为给测试留地方，回归跑完收了本轮新建的临时家里的 base，保留 out、log 和 exe。

cargo test 在 base 下加 --offline --locked -j 4 --all --lib --no-fail-fast，测试单线程。
沙盒已拒绝 peer 通道。为遵守目录、联网、进程和桌面限制，以下是主动跳过的范围。没有把过滤掉的算成测试通过。
未跑全仓 scripts/check.sh，脚本还查目录外的运行时。没有跑宿主全部集成测试。

```text
--skip net::tests --skip watch::tests --skip peer::tests --skip cocoa::pasteboard
--skip calls::system::tests::the_mac_answers_make_sense --skip adapters::tests
--skip times::tests::another_process_is_measured_in_the_same_units
--skip a_family_that_keeps_computing_is_seen --skip leaving::tests
--skip what_a_stopped_preparation_left_is_removed --skip a_killed_process
--skip whoever_waited_for_a_process_buries_it
```

给 --target x86_64-apple-darwin，摘录如下。

```text
test calls::tray::tests::tray_bitmap ... ok
test calls::tray::tests::tray_guid_and_partial_changes ... ok
test calls::tray::tests::tray_signed_coordinates ... ok
test cocoa::hotkey::tests::modifiers_match_carbon_and_only_registered_keys_are_eaten ... ok
test shared::events::tests::only_live_listeners_count ... ok
test result: ok. 485 passed; 0 failed; 5 ignored; 0 measured; 101 filtered out; finished in 53.85s
test hotkey::tests::modifiers_must_match_exactly ... ok
test hotkey::tests::the_same_id_replaces_and_the_same_keys_are_refused ... ok
test win_event::tests::the_block_for_user32 ... ok
test win_event::tests::what_can_be_installed ... ok
test win_event::tests::who_hears ... ok
test result: ok. 937 passed; 0 failed; 0 ignored; 0 measured; 11 filtered out; finished in 27.24s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

另在默认目标单独跑 -p base-nt -p base-pe，去掉上面的过滤。库和集成测试输出摘录如下。

```text
test result: ok. 948 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.33s
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.06s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 8.11s
test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.25s
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.35s
test result: ok. 0 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

默认目标的 --all --lib 和上面 x86_64 一样过滤，结果如下。

```text
test cocoa::hotkey::tests::modifiers_match_carbon_and_only_registered_keys_are_eaten ... ok
test shared::events::tests::only_live_listeners_count ... ok
test result: ok. 446 passed; 0 failed; 4 ignored; 0 measured; 77 filtered out; finished in 32.01s
test result: ok. 937 passed; 0 failed; 0 ignored; 0 measured; 11 filtered out; finished in 19.57s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

另外跑 x86_64 的 --test windows --test window_calls。第一遍有一道题还要求登记成功后报「后台收不到」：

```text
test half_done_calls_say_so ... FAILED
assertion failed: probe.calls.told_not_done("NtUserRegisterHotKey", 0)
```

保留对 SetColorAdjustment 的检查。热键改成检查不再报旧提示，另查带防重复再占答 1409，撤掉以后能重新登记。

```text
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.11s
test half_done_calls_say_so ... ok
test quit_leaves_the_tray_until_its_window_goes ... ok
test result: ok. 47 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 33.22s
fmt OK
x86_64-apple-darwin clippy OK
aarch64-apple-darwin clippy OK
default clippy OK
```

## 重跑和真机问题

仓库根目录执行。临时家每次新建，三个新题在 Windows 上不带参数运行。链接库见下面。台子本身的断言是这里的预期，不能代替真 Windows 的答案。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=4
D="$CARGO_TARGET_DIR/res"
mkdir -p "$D/tmp"
export TMPDIR="$D/tmp" KEAINIE_HOME="$(mktemp -d "$D/home.XXXXXX")"
export KEAINIE_BASE_HOME="$KEAINIE_HOME/base" KEAINIE_BASE_RT="$PWD/cx-things/rt"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
B="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base"
N="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
(cd base && nice cargo build --offline --locked -j 4 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
for a in x86_64 i686; do
    for q in resident-hotkey resident-balloon resident-events tray tray-stage events; do
        nice "${a}-w64-mingw32-gcc" -O1 -static "tools/nt-answers/$q.c" -o "$D/$q$a.exe" \
            -lshell32 -lgdi32 -luser32 -lcomctl32 -limm32 -ladvapi32 -lole32
    done
    for q in resident-hotkey resident-balloon resident-events; do
        nice python3 tools/nt-answers/resident-stage.py "$B" "$N" "$D/$q$a.exe"
    done
    nice python3 tools/nt-answers/tray-stage.py "$B" "$N" "$D/tray-stage$a.exe"
    for q in tray events; do nice "$B" --ntdll-start "$N" "$D/$q$a.exe"; done
    nice "${a}-w64-mingw32-gcc" -O1 -static tools/base-bench/resident.c -o "$D/resident$a.exe" -luser32
    nice "$B" --ntdll-start "$N" "$D/resident$a.exe"
done
```

还要向真 Windows 核对三件事，请保留每一行和原顺序。

- resident-hotkey：跨进程一边带 MOD_NOREPEAT 时是否仍是 1409？窗口、线程和子进程刚结束，另一边能否马上登记？
- resident-balloon：第二条实时气泡来时第一条还在，会舍弃哪一条？清空正文以后有 HIDE、TIMEOUT 还是不再通知？几秒内没看到的也请保留原样。
- resident-events：两种范围同时订阅时同一事件的两个钩子谁先到？显式报的十一种和窗口自己产生的哪些能收到？子进程退出前的销毁有没有漏？

Mac 另需在有壳、允许开窗口的环境检验前后台热键只送一次、按住防重复、系统占键时的前台回退，
以及通知首次授权、拒绝、专注模式、附件、清空、点击和移出。这里没有代用户点许可。
