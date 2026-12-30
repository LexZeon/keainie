# 父程序晚开窗，停环境仍等帮手存盘（B142⑯）

2026-12-28。按 [ADR 0320 第四条](../adr/0320-one-home-per-environment.md)，开过窗口的程序把文件交给帮手存，自己先走，停环境也得等帮手。
[上次](saving-helper.md)验了先开窗再开帮手。这次换个次序，叫停时已经没有父程序。只改 Keainie 自己的停环境判断，不改 Windows 的注销消息、退出码或控制台事件。

## 先看旧答

照 [ADR 0211](../adr/0211-base-starts-child-processes.md)，父程序在孩子报到时还在等它。
用同一张临时表的不同打开代表父子。先把要加的启动前登记留空，其他地方用 e83c170c5。x86_64 调试版答

~~~text
test leaving::tests::stopping_again_waits_for_a_busy_helper ... FAILED
要问它还在不在写
test shared::tests::helpers_started_before_the_first_window ... FAILED
assertion failed: seen.helps_window(30) && !seen.windowed(30)
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 1117 filtered out; finished in 0.00s
~~~

第一题先验原来的次序，再验晚开窗。父程序那份打开已关，叫停的人从头认两次，每次都要先问帮手。
给它正在写文件的答复，开始时不给结束，满五秒只报不理人。第二题里中间一代在祖先开窗前就走了。
题里的 10、20、30 是表内编号，没有向这些进程发消息或信号。没有拿真的存盘文件复现截断。

## 怎么留到下一次

[ADR 0356 后记](../adr/0356-saving-helper.md)记了依据和安排。[开孩子](../../base/crates/host/src/child.rs)和[开首窗](../../base/crates/host/src/shared.rs)共用一次决定。
[帮手记录](../../base/crates/host/src/shared/helpers.rs)用表头第 29696～30207 字节。读锁用文件尾以外的字节，与储存 0、1 的位置分开。
每个还没开过窗口的祖先最多占一格。每个后代各保留一个读锁和一项位置，连续位置可合成一段。取名单和列在场进程共用按锁区间两边续查的办法。
读锁还有一个边界。自己是唯一持有人时，自己可以升成写锁。轮到它开孩子，候选位置碰到自己的继承表，就直接跳过。

## 测了什么

宿主只跑 shared::tests、shared::helpers、child、parting 和 x86_64 的 leaving 分组题。
跳过强停及配套子进程。最后一轮含手动共享计时。aarch64 没有 leaving 模块。两种架构的 NT 会话各 4 过。
另把新题各跑十遍，x86_64 的六题和 aarch64 的五题合计 110 次无失败。
包括兄弟两次报到、开首窗与开孩子两线程同时起步、父子号码重用、同一格重新分配、相邻两格、隔代和 512 格全满。
满表只验原有开窗判断仍可用。

~~~text
test leaving::tests::stopping_again_waits_for_a_busy_helper ... ok
test shared::helpers::tests::first_window_and_first_child_can_overlap ... ok
test shared::tests::helpers_started_before_the_first_window ... ok
test result: ok. 44 passed; 0 failed; 0 ignored; 0 measured; 1079 filtered out; finished in 1.54s
test result: ok. 40 passed; 0 failed; 0 ignored; 0 measured; 972 filtered out; finished in 1.38s
~~~

调试版同一测试程序交替九对，奇偶对调换新旧次序。临时题从 e83c170c5 取原 inherit_work，旧版开窗和询问各只查原来的锁。
每组 128 对独立打开，登记时间含父子报到、传递和开首窗，读记号在父程序关闭以后，每对读 32 次。取每组平均再取九组中位，单位纳秒。
两种次序都核对结果，旧版晚开窗查不到帮手。没计打开表、实际启动进程、存盘、窗口或整次退出。

| 架构 | 开首窗时机 | 登记改前 | 登记改后 | 读一次改前 | 读一次改后 |
|---|---|---:|---:|---:|---:|
| x86_64 | 启动孩子前 | 2520 | 2613 | 455 | 456 |
| x86_64 | 孩子报到后 | 2518 | 10649 | 451 | 2965 |
| aarch64 | 启动孩子前 | 2023 | 2107 | 340 | 339 |
| aarch64 | 孩子报到后 | 2018 | 8833 | 334 | 2308 |

先开孩子的多花约 7～8 微秒登记，约 2～3 微秒查一次。一直不开窗的父程序也要留格，层数多时锁和查询会跟着增加。
没有量深层进程树、实际应用或峰值内存。共享表失效、加锁或写记录失败、用满、混用旧版都可能漏掉。孩子还没登记的空当仍见 B142⑰。

## 沙盒外复测

[leave-state.c](../../tools/nt-answers/leave-state.c) 的 kid 等孩子发出就绪事件才接着走。给[题单](../../tools/nt-answers/leave-states.txt)加了两格，先 kid 再 show drop。
[跑题脚本](../../tools/nt-answers/leave-states.sh)对新格等父程序正常退出再叫停。否则停得太早，仍可能靠当场看到的父子关系过题。
沙盒内只编了 64 位小题，脚本过 bash -n、shellcheck。抽出逐行核对函数和选题条件，四组带回车换行的模拟输出均通过，
每组缺行、重号、错号、缺 DONE、多一行、多一个 DONE 均拒收。另用替身先报 ready、稍后返回，确认两格都等到父程序退出才判卷，父程序答失败的两份都判错。没有在这里跑真父子或叫停命令。

在有配套 rt、MinGW、timeout 的 Mac 仓库根执行。两次各应报「一共 2 格」，各格都应报「对」。
长写先报 2 silent，十秒后仍在，第二次等写完，逐行核对 0～179 和 DONE。短写核对 0～19 和 DONE，睡着的帮手应能退出。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/late-window.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host)
for group in 存盘帮手 父程序晚开窗先走; do
  bash tools/nt-answers/leave-states.sh "$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base" "$PWD/rt/lib/wine/x86_64-windows/ntdll.dll" "$work" "$group"
done
~~~
