# 停环境时子进程还没报到（B142⑰）

[ADR 0320 第四条](../adr/0320-one-home-per-environment.md)要求等环境里的程序收尾。
在同一张临时表上模拟交接，父程序先退、孩子还没登记时，原来的等待和停环境都提前报空。按 [ADR 0399](../adr/0399-child-arrival.md) 留一把只用来等的锁后，两题都过了。

## 先把交接停在中间

据 [0211](../adr/0211-base-starts-child-processes.md)，普通孩子未收到 RUN 不执行程序。这里查的是开环境到报到的时间，以及已经接手却不在旧名单里的时间。
没有观察到实际应用丢稿。开工前的判据是名单不能凭空添号，等待到点不能报空，停环境要重查或有期限地失败，交接完或失败后不能一直等。

在 41742cc03 的[命令行](../../base/crates/host/src/cli.rs)加两题。用两次打开代表表的不同使用者，按 fcntl(2) 给进程号区前一个字节加读锁，复制给孩子再关父程序那份。
旧版用测试自己加的锁，新版改用[实际启动前的登记](../../base/crates/host/src/shared/arrival.rs)。第一题直接调 `wait`，期限是当前时刻。
第二题调 `Asking::end`，第二轮检查时才撤掉记号。初次 x86_64 输出摘录如下。

~~~text
test cli::arrivals::stop_in_the_gap ... FAILED
test cli::arrivals::wait_in_the_gap ... FAILED
看了一次就说停完了
孩子还没有登记
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 1346 filtered out; finished in 0.00s
~~~

另有一种次序不需要父进程异常退出。先列到 30，20 在它还在时接手，30 离开，逐个核对旧名单便没有一个还在。
`old_list_is_empty_after_handoff` 验这种情况。最后一次检查用 F_OFD_GETLK 同时问正在启动的记号和全部进程号。

## 复测和开销

2026-12-29，本机 Apple 芯片 Mac，调试版，测试串行，没查其他程序和系统负载。分别跑底座宿主的交接、共享表、帮手、子进程、会话收尾、服务和环境门相关题，以及 NT 会话题。
x86_64 多了命令行、停环境和环境门。跳过强停进程的题和配套子程序。服务单测里模拟启动失败的两行「服务管理器没开起来」是预期输出。
还验了两次启动分别报到或取消、排除一个号码、表被换掉、复制后只收一次、恢复 CLOEXEC、等待最后一份关闭、超时和无号时返回失败。没有向表里的测试号码发信号。

~~~text
test cli::arrivals::stop_in_the_gap ... ok
test cli::arrivals::wait_in_the_gap ... ok
test shared::arrival::tests::take_only_once_and_only_the_right_table ... ok
test result: ok. 64 passed; 0 failed; 4 ignored; 0 measured; 1290 filtered out; finished in 2.03s
test result: ok. 51 passed; 0 failed; 2 ignored; 0 measured; 1187 filtered out; finished in 1.65s
~~~

两边 NT 会话各 4 过。交接题各再跑五轮，x86_64 每轮 9 项、aarch64 每轮 5 项，合计 70 次都过。新编的命令行在空家运行 `--wait 0` 退出 0，没有新建 base 目录。
上面未自动跑的两道计时题中，另跑了本题的 `handoff_cost`。x86_64 还有两道真实 exec 题留在外面跑。
同一程序内交替九对，奇偶调换先后，每组 256 次，取单次平均的中位数，单位纳秒。
旧登记只加进程号锁再撤掉，新登记另含打开、查身份、传递前后两端核对和关闭。旧空表只列在场锁，新空表再开表查整段。
不含实际 fork、搬 fd、进程间通信和启动软件。不拿这里的差当作启动总耗时。

| 架构 | 登记原来 | 登记现在 | 确认空表原来 | 确认空表现在 |
|---|---:|---:|---:|---:|
| x86_64 | 900 | 14523 | 11204 | 23567 |
| aarch64 | 762 | 14959 | 12055 | 24538 |

<details><summary>各对原数，按登记旧、新、空表旧、新排列</summary>

~~~text
x86_64 0 860 15343 11063 23733
x86_64 1 922 14573 11173 23567
x86_64 2 892 14207 10907 24129
x86_64 3 895 14287 11626 22745
x86_64 4 900 14638 11294 23357
x86_64 5 913 14413 11776 23417
x86_64 6 860 14523 11134 23697
x86_64 7 924 14496 11204 23503
x86_64 8 942 15049 11281 23837
aarch64 0 765 14639 12605 24797
aarch64 1 771 15609 14234 24572
aarch64 2 761 14516 11980 24051
aarch64 3 816 14929 12055 24189
aarch64 4 762 15550 11949 24538
aarch64 5 756 15157 12035 23988
aarch64 6 766 14959 12491 24920
aarch64 7 753 14889 11567 24904
aarch64 8 757 15587 12239 24448
~~~

</details>

## 沙盒外验收

真父子、服务管理器、异常退出和实际安装更新都没在这里跑。独立验收树备齐 rt、Wine 源码、MinGW 两种位数和 timeout 后，在根目录运行下段。
[描述符题](../../base/crates/host/src/child.rs)单独用测试程序再开自己，依次传 0、1、5 个文件再带登记锁，核对顺序、登记、关锁和启动失败。服务题见 [services.sh](../../base/tests/services.sh)。
最后两组[存盘题](../../tools/nt-answers/leave-states.sh)各应有两格对，核对末行 DONE。
这些题不强制真正的父进程在报到之前消失。断电、换版、直接另开首进程、换掉整张表和服务再次 exec 时的空当仍要另验。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/arrival.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_RT="$PWD/rt"
mkdir "$KEAINIE_HOME" "$work/bin"
(
  cd base
  cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host
  cargo test --locked --offline -j 3 --target x86_64-apple-darwin -p base-host --lib -- --ignored --exact child::tests::arrival_across_exec --test-threads=1
  for arch in x86_64 aarch64; do
    cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- arrival --test-threads=1
    cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- --ignored --exact shared::arrival::tests::handoff_cost --nocapture --test-threads=1
  done
)
bash base/tests/services.sh --process
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
for group in 存盘帮手 父程序晚开窗先走; do
  bash tools/nt-answers/leave-states.sh "$work/bin/keainie-base" "$PWD/rt/lib/wine/x86_64-windows/ntdll.dll" "$work" "$group"
done
~~~
