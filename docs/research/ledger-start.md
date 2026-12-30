# 共用注册表接不上时停止启动（B137⑤，2026-12-29）

[ADR 0318 第 1、4、6 条](../adr/0318-one-registry-as-a-ledger.md)规定共用账本的写入、压短和恢复顺序。
Server 2025 [64 位](../../tools/nt-answers/regshare/windows-2025.tsv)、[32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)
的 regshare 答卷逐字节相同。child_reads 答 11，child_writes 答 0 0 22，died 答 3 0 66。写成功后另一份打开要看得到。
本次处理的是底座自己的存储故障。启动失败的处理见 [ADR 0391](../adr/0391-ledger-start.md)，没有把 Mac 的文件故障当成真 Windows 的答卷。

## 退出码为零，写的值却没留下

[独占压短](ledger-rewrite.md)和[运行中换件](ledger-live.md)已经能挡下多种错误。问题在[启动入口](../../base/crates/host/src/run.rs)。
89f74abda 上先用运行时的 reg.exe 将 HKCU 下 Software\\LedgerStart 的 Write 写成 original。
按 Apple link(2) 给 registry.ledger 另取一个名字。底座按设计拒绝打开多名账本，仍放行程序去写 changed。
去掉别名，另开一次查询。x86_64 和 i386 都得到下面的结果。

~~~text
Could not open the registry store (invalid data). Changes are invisible to other processes and will be lost on exit.
reg: The operation completed successfully
错误时退出 0
    Write    REG_SZ    original
~~~

现在装载失败会放开续装的门，命令行从 base.failed 打出原因。运行时自带的登记任务仍照原来办法单独生成种子。
[回归脚本](../../base/tests/ledger-start.sh)还按 Apple symlink(2)、mkdir(2) 换入指向原件的链接和同名目录。
改后摘录如下。每种位数都用 cmp 比原件，恢复名字后读旧值，再写入、重开。

~~~text
Could not run: Could not open the registry store (invalid data)
x86_64 多名 126
x86_64 链接 126
x86_64 目录 126
    Write    REG_SZ    original
    Write    REG_SZ    retry
i386 多名 126
i386 链接 126
i386 目录 126
    Write    REG_SZ    original
    Write    REG_SZ    retry
~~~

客体用这轮新建的同一个家，改后只运行脚本的用例部分，另传底座、运行时和家。无头、单显示器，临时将系统卷缓存、卷时间和字体目录限到本树。
这三处限制均已还原。客体结果在末次增加共享账尾回退检查前取得。未运行下面的整套外验命令。

## 验过账到实际读完之间

[宿主故障题](../../base/crates/host/src/hive/tests/startup.rs)在同一进程另开文件，按 Apple pwrite(2)、rename(2) 改一字节或换件。
先把验账后的动作抽成 connect，另测两条压短路径。改前 aarch64 的四题都有误。

~~~text
damaged_tail_before_first_read   left: (false, true)
moved_before_first_read          left: (false, true)
damaged_tail_before_compaction   left: (false, 65863)
damaged_tree_before_compaction   left: (false, 329050)
                               right: (true, 197490)
test result: FAILED. 0 passed; 4 failed; 0 ignored; 0 measured; 1331 filtered out; finished in 0.03s
~~~

前两题依次看是否拒绝、是否已开始处理续装。后两题看是否拒绝、账尾在第几个字节。
坏尾仍能生成短账，坏树后仍追加 131560 字节。最初版修复后另加共享回退题，账尾退到 0 时仍答
`(false, false, true)`，第三项是已经接上账本。完整的前几笔通过校验也不能证明后面的账没有丢。

- [读账](../../base/crates/host/src/hive.rs)先看树位置，再看账尾和长度。树存在就要能取到完整树，后面的流水账也要读到这一遍看见的尾部。
  读完复核账本的名字、设备号、文件号和链接数，才接上共用账本，从同一位置听后续改动。独占时还要和验账后的账尾相符。
- 初读、独占压短、共享压短共用回放检查。共享期间不能从这份打开已经看到的账尾往回退。共享压短拿写锁之前先备两份种子，追加前再查一次账尾。
  单独保留压短失败时接着用完好原账的回归。
- 补测验完后树位置消失、树末字节改变、对方正常追加一棵树再改值、共享账尾退回上一整笔。复原后另开一份读值。
  父进程错误只测了 [status_of](../../base/crates/host/src/child.rs) 的转换，未实测父子通道。30 份语言文件都去掉会继续运行的旧提示。

## 重开开销

已有的 cost_of_reopening 两题，test 配置，关闭增量编译和调试信息，单线程。尾账重开 100 次，树按大小分别重开 200、50、10 次。
每次平均微秒。初版重复核对整棵树。定稿按 Apple stat(2) 比较状态变更时间和内容修改时间，连同树位置和已公布的账尾都未变，才沿用刚做过的树校验。
压短写回仍重验，尾账仍逐笔照做。各列为单轮，差几微秒会受机器负载影响。

| 重开什么 | aarch64 改前 | aarch64 复验整树的首版 | aarch64 定稿 | x86_64 定稿 |
| --- | ---: | ---: | ---: | ---: |
| 1 个 4 字节值 | 86.358 | 92.037 | 93.317 | 116.980 |
| 512 个 4 字节值 | 2208.086 | 2187.471 | 2170.761 | 3540.595 |
| 64 KiB 树 | 137.142 | 191.465 | 137.612 | 194.466 |
| 1 MiB 树 | 930.633 | 1751.518 | 915.942 | 1453.245 |
| 8 MiB 树 | 6884.617 | 13401.358 | 6791.667 | 10753.904 |

改前、首版计时仍带临时的卷和字体限制，定稿已还原。这两题只建临时账本，没有跑实际安装包。没有测 x86_64 改前耗时。

## 回归和外验

宿主按 hive::tests、calls::keys::tests、reboot::tests、texts::tests 和 x86_64 的安装后 PATH 选题。跳过 400 线程题。
盘符写失败的通知题各用一个独立家另过 1 项。手动计时只跑上述两题，和八项新题一起另跑，每种架构均 `10 passed; 0 failed`。
八项已计在以下宿主输出中。NT 按 registry:: 选题。

~~~text
aarch64 宿主  test result: ok. 146 passed; 0 failed; 4 ignored; 0 measured; 1189 filtered out; finished in 15.31s
x86_64  宿主  test result: ok. 148 passed; 0 failed; 5 ignored; 0 measured; 1304 filtered out; finished in 15.88s
aarch64 NT    test result: ok. 80 passed; 0 failed; 0 ignored; 0 measured; 1153 filtered out; finished in 1.66s
x86_64  NT    test result: ok. 80 passed; 0 failed; 0 ignored; 0 measured; 1153 filtered out; finished in 2.55s
~~~

两种时间都不动的改写可能漏过初读复核。末次核对后换件、读映射期间外部截短和运行中同号换账仍有风险。
真实盘满、断电和多个进程没有验。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
下面在有 rt、MinGW 和 timeout 的独立 Mac 验收树根跑。最后的 regshare 对真机各 48 行，覆盖正常父子读写、退出和通知。
另需在父程序运行时给测试账本加硬链接，核对开子程序失败、去掉链接后可以再开。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 SMALL_JOBS=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/start.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
        hive::tests::startup:: hive::tests::cost_of_reopening --include-ignored --nocapture --test-threads=1)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
bash base/tests/ledger-start.sh "$work/bin/keainie-base" "$PWD/rt"
SMALL_COUNT=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$PWD/rt" "$work/check" regshare.c | tee "$work/scores"
awk '$1=="regshare.c" && $2==48 && $3==48 {n++} END {exit n!=2}' "$work/scores"
)
~~~
