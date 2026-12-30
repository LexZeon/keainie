# 重开注册表时少复制尾账里的值（B137⑤）

[ADR 0318 第 1、4～6 条](../adr/0318-one-registry-as-a-ledger.md)要求先核对账本，照写入顺序恢复值，环境里的进程全退后丢弃易失键。
[Server 2025 的 regshare](../../tools/nt-answers/regshare/windows-2025.tsv)里，passing、hears_same_value、spell_other、spell_again 和 order_again 分别核对易失键、相同值的通知、覆盖和重写的名字与次序。

## 重开时做了什么

[上轮量过整棵改动树](ledger-tree-check.md)。这次量尚未压成树的流水账。独占打开时，先逐笔核对长度、校验和有没有易失键，然后在本进程的注册表里照做。
原先两遍都把每条路径、值名和数据复制出来。照做时，往键里放值还要再复制一次名字和数据。

- [查易失键](../../base/crates/nt/src/registry/ledger.rs)沿用字段长度检查，跳过时间和路径，认出建键记录才核对标志和类名范围。只剩标志、类名写到一半不算。整段仍由 split 逐笔核对，发现易失键后也不提前停。
- 回放照旧解出整笔，把值名和数据直接交给[原来的值表](../../base/crates/nt/src/registry.rs)。同名覆盖保留原名，值没变就不改时间、不发通知。先放开键锁再通知。链接的目标值名只转一次 UTF-16。
- 没改盘上格式、校验算法、压短门槛或 Windows 接口。大值仍要从文件读入，回放也仍要为键保存数据。

## 怎么量

[计时题 cost_of_reopening_a_tail](../../base/crates/host/src/hive.rs)在临时文件夹建一把普通键，写入指定数量的不同名二进制值。四份账本的有效记录各占 159、46444、50224、61595 字节，都在 64 KiB 以内。计时前后查最后一个值，确认没有压成树。造账、预热、读回答案不计时。

- 验账每轮 1000 次。对内存里的字节逐笔校验并查易失键。
- 回放每轮 100 次。建测试注册表、接种子、重新拆账并照做，然后释放。
- 重开每轮 100 次。建测试注册表，独占打开同一份热文件，核对、回放并关闭。包含前两段工作，三行不能相加。

x86_64 单线程。脚本把测试收进 1e528241，保留这版和改后两份测试程序。各预热一轮，奇数轮旧新、偶数轮新旧，12 对全部通过。
两次全量 release 编译期间 target-cx 被清空，报 `could not write output ... No such file or directory`。改用 test 配置，仅把改动所在的 base-nt 设为 opt-level=3、codegen-units=1，宿主未优化，前后相同。
下表是每轮平均微秒的中位数，括号内是最小和最大值。末列是新程序较快的对数，共 12 对。

| 值数×每值字节和阶段 | 改前 | 改后 | 耗时变化 | 较快 |
|---|---:|---:|---:|---:|
| 1×4 验账 | 0.243（0.238～0.27） | 0.064（0.062～0.067） | -73.7% | 12 |
| 1×4 回放 | 13.927（13.082～14.383） | 13.869（12.998～14.323） | -0.4% | 9 |
| 1×4 重开 | 51.724（47.541～68.411） | 51.547（48.691～56.175） | -0.3% | 7 |
| 512×4 验账 | 72.226（70.684～74.877） | 10.043（9.659～10.28） | -86.1% | 12 |
| 512×4 回放 | 420.485（407.728～543.942） | 282.323（279.234～286.316） | -32.9% | 12 |
| 512×4 重开 | 545.898（533.753～599.994） | 348.018（335.92～371.723） | -36.2% | 12 |
| 12×4096 验账 | 14.578（14.368～15.489） | 11.727（11.395～12.675） | -19.6% | 12 |
| 12×4096 回放 | 37.163（35.825～39.441） | 32.444（31.275～33.726） | -12.7% | 12 |
| 12×4096 重开 | 95.429（92.734～121.323） | 88.605（85.659～117.749） | -7.2% | 12 |
| 1×61440 验账 | 16.163（15.231～16.407） | 14.425（14.033～14.604） | -10.8% | 12 |
| 1×61440 回放 | 32.212（30.757～33.85） | 30.140（29.104～31.54） | -6.4% | 10 |
| 1×61440 重开 | 94.828（90.472～113.562） | 93.433（83.255～106.093） | -1.5% | 9 |

512 个小值的整次重开少花约 198 微秒，12 对同向。单个 4 字节值和单个 60 KiB 值的整体差别很小。没有量整次应用启动、冷盘、多进程并发或内存峰值。

## 核对

新增 volatile_scan_matches_replay 和 replay_keeps_value_spelling_and_bytes。前者把建键、改值和描述符记录逐字节截短，另试超长路径字段和一棵树，和完整解读比。后者用两份注册表接同一本内存账，核对空数据、默认值、64 KiB 值、大小写和重写次序。改前 x86_64 的输出如下。

```text
test registry::ledger::tests::replay_keeps_value_spelling_and_bytes ... ok
test registry::ledger::tests::volatile_scan_matches_replay ... ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 1044 filtered out; finished in 0.00s
```

交替第一对的部分原输出，前三行改前，后三行改后。列为值数和大小、账长、阶段、次数、每次平均微秒。

```text
512×4 46444 验账 1000 71.041
512×4 46444 回放 100 422.021
512×4 46444 重开 100 546.822
512×4 46444 验账 1000 9.924
512×4 46444 回放 100 284.641
512×4 46444 重开 100 351.400
```

底座格式、两个目标的全目标 clippy -D warnings 均通过。改后各组都报 `0 failed`。

| 目标 | 注册表、系统键、登记、种子、名字、重启和权限 | 账本、键调用、登记和重启 | 另带 rt 验登记 | 监看入口 |
|---|---:|---:|---:|---:|
| x86_64 | 117 | 76 | 3 | 8 |
| aarch64 | 117 | 73 | 2 | 8 |

按资源限制跳过会起 400 条线程的 one_of_many_goes_on_with_what_was_left。没量空待办或重测已压短的整棵树。各架构的第一组各打印五次「底座：几个进程共用的 SymbolicLink 有名字，里头的东西读不到」。只读目录题的 Permission denied 是用例主动设置的。

同进程小题按 reglink、wowreg、wowmark 依次跑。原输出为题、得、底，另从各自的 txt 与真机逐行计重复核。

```text
reglink.c	46	46
reglink.c	46	46
wowreg.c	226	226
wowreg.c	300	300
wowmark.c	293	293
wowmark.c	326	326
```

按 64、32 位分开，reglink 各 46/46，wowreg 226/232 和 300/304，wowmark 326/362 和 293/362。还有 MSInfo、SharedDLLs、tags_classes 等差异。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，未跑跨进程 regshare。没有验真软件，也没测长期开着时旧账占用。
自动审批拒绝清理本轮测试家和细账，原话 `Rejected("approval request failed")`，未说明原因，未重试。脚本收下实现（ff4eea57）后，核对 target-cx 只剩 PROGRESS.md，测试家和细账已清空。

## 沙盒外复测

在备好 rt 和 night-tools 的工作树根执行。regshare 需要能跨进程传句柄的环境，64、32 位各应对 48 行，尤其核对 passing、hears_same_value、spell_other 和 spell_again。小题脚本另留细账，检查后清掉它打印的目录。
计时命令单跑改后版本。要比改前，在 1e528241 用同样命令单独编出测试程序，保存两份输出中 Running 后的可执行文件，按上面的顺序交替运行，给程序传 `--ignored --exact hive::tests::cost_of_reopening_a_tail --test-threads=1 --nocapture`。

```sh
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3 CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/check-058.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash" TMPDIR="$work/tmp"
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST" "$TMPDIR"
(
cd base
cargo fmt --all --check
cargo test --offline --locked -j 3 --config 'profile.test.package.base-nt.opt-level=3' --config 'profile.test.package.base-nt.codegen-units=1' --target x86_64-apple-darwin -p base-host --lib -- --ignored --exact hive::tests::cost_of_reopening_a_tail --test-threads=1 --nocapture
for t in x86_64-apple-darwin aarch64-apple-darwin; do
  cargo clippy --offline --locked -j 3 --all-targets --target "$t" -- -D warnings
  cargo test --offline --locked -j 3 --target "$t" -p base-nt --lib -- registry:: system_keys:: registrar:: seed:: names::tests:: reboot:: security::tests:: --test-threads=1
  cargo test --offline --locked -j 3 --target "$t" -p base-host --lib -- hive::tests:: calls::keys::tests:: runtime_registry:: reboot:: --skip one_of_many_goes_on_with_what_was_left --test-threads=1
  cargo test --offline --locked -j 3 --target "$t" -p base-host --lib -- runtime_registry:: --ignored --test-threads=1
  cargo test --offline --locked -j 3 --target "$t" -p base-host --test key_watches -- --test-threads=1
  du -sh "$CARGO_TARGET_DIR"
done
)
for probe in reglink.c wowreg.c wowmark.c regshare.c; do
  bash night-tools/small.sh "$probe"
done
)
```
