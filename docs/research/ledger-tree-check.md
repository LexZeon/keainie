# 同一次开机重开注册表，改动树里有一个字节不同（B137⑤）

[ADR 0318 第 1、4～6 条](../adr/0318-one-registry-as-a-ledger.md)规定了账本的次序、压短、易失键和坏账留底。
[regshare.c 的真机答案](../../tools/nt-answers/regshare/windows-2025.tsv)里，child_reads、child_writes、died 核对其他进程写的值。
这里只测底座自己的存盘格式。没有从模拟的坏账推断 Windows 怎样修复文件。

## 怎样复现

[树头检查](ledger-tree-header.md)能排除普通记录，[尾账检查](ledger-tail.md)能发现树后面没抄全的一笔。
还剩一种情况。把整本账抄到原来的长度，开头那页、开机号、树的两层长度和尾账都没变，只有树里的一个值变了一个字节。

[实盘测试](../../base/crates/host/src/hive.rs)各用一个空文件夹。先写 old，再建一个易失键，关完重开，独占时丢掉易失键、把留下的压成第一棵树。
再写 next，数据是 64 KiB 的 7。另开一份接上第二棵树，前面的树和这笔写入还在。关完才把第二棵树里一个 7 换成 6。
另一题只有一棵树，前面没有可供恢复的流水账。共享打开用同一进程独立打开的文件描述符持有共享锁。

修前在 x86_64 release 跑前三例，按测试名分别得到以下输出。修前的三道题和计时题由接入脚本收在 be9f2356。

```text
same_boot_damaged_tree_replays_previous_changes
  left: Some(32976)
 right: None
same_boot_damaged_tree_only_copy
  left: 0
 right: 1
same_boot_damaged_tree_shared_open
called `Result::unwrap_err()` on an `Ok` value
test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 908 filtered out; finished in 0.03s
```

## 怎样核对

- [hive.rs](../../base/crates/host/src/hive.rs) 的 whole_tree 共用原先换次开机时的整笔校验。先核对树的头、两层长度和文件范围，再用只读映射核对这笔的字节。核对成功从树后面继续，不再把树抄到内存里再验一遍。键和值仍用到才展开。
- 独占时，树头和首页范围正常、开机号相同，最多查到已公布的账尾。整笔校验不合就从头查到断处。留好原件才动首页，重放前面的好账。没有前账可用时只能从空账开始，坏树里的设置不会自动回来。
- 共享时只读一次树位置，再读账尾、取文件长度。校验不合答 InvalidData，不在有别的使用者时救账。三处共享测试共用拒绝接入和原件不变的检查，六处独占测试共用副本数和逐字节比较。
- 盘上格式、校验算法和 Windows 接口没变。校验针对意外损坏。内容变了、校验却也能对上的情况，以及在用文件被外部程序同时改写或截短，都不在测试范围内。

## 结果和代价

修后 x86_64 release。前两行摘录到字节数，省去临时副本路径。

```text
底座：注册表的账本只核对到 0 字节，首页记的是 65981 字节
底座：注册表的账本只核对到 66075 字节，首页记的是 132083 字节
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 908 filtered out; finished in 0.05s
```

只有一棵的留底后账尾为 0。两棵的从第一棵接着读到 66075，恢复 old 和 next 的全部字节，再写 later，重开三个值都对。
共享拒绝时原件逐字节不变。另补反向一例，旧树坏、新树好，后面有一笔 three 和一笔还没公布的 unfinished。读回 three，没动账尾，没留副本。

用 cost_of_reopening_a_tree 量 x86_64 release。分别保留 be9f2356 和修后的测试程序，单线程各预热一轮，再按旧新、新旧交替 12 对，0/24 轮失败。
每轮先建一份空账或写一个给定大小的二进制值，关完重开压短，再计反复建测试注册表、接账和关闭的时间。表中是每轮平均微秒的中位数，括号里是最小和最大值。

| 值大小 | 每轮重开次数 | 修前（微秒） | 修后（微秒） |
|---|---:|---:|---:|
| 空账 | 300 | 41.42（40.33～44.24） | 42.86（40.51～49.39） |
| 64 KiB | 200 | 53.59（51.96～61.10） | 86.74（81.78～103.90） |
| 1 MiB | 50 | 60.94（54.01～66.32） | 481.22（459.92～547.81） |
| 8 MiB | 10 | 87.26（61.15～142.06） | 3620.80（3457.15～3715.37） |

有代价。即便上一份使用者刚关，仍要读最新一棵树的每个字节。8 MiB 比以前多约 3.53 毫秒。
这里只量热文件独占重开，没量冷盘、真实安装包、多进程一起开、整次启动或内存峰值。

## 相关测试

底座格式和两个架构的全目标 clippy（-D warnings）通过。各组均为 `0 failed`。

| 目标 | 注册表、登记、种子、名字、重启 | 账本、键调用、运行时登记、重启 | 另带 rt 验登记 | 键监看 |
|---|---:|---:|---:|---:|
| x86_64 | 75 | 74 | 3 | 8 |
| aarch64 | 75 | 71 | 2 | 8 |

按资源限制跳过会起 400 个线程的 one_of_many_goes_on_with_what_was_left。没另量空待办。重开计时只跑上表之外的 x86_64 release。
两架构都测了只读目录建不了副本、树头错指、断账续写、最新树损坏时从前账恢复和账尾未公布。只读目录是测试主动设置，跑完即恢复。

依次跑三道小题，再按真机答案逐行计重，六份都达到 small.txt 原下限。脚本原输出的三列为题、得、底。

```text
reglink.c	46	46
reglink.c	46	46
wowreg.c	226	226
wowreg.c	300	300
wowmark.c	270	270
wowmark.c	303	303
```

reglink 两种位数各 46/46。wowreg 64 位 226/232、32 位 300/304，都差 MSInfo、SharedDLLs、link_low 和 link_high，64 位另差 native_1 和 native_software_1。
wowmark 64 位 303/362、32 位 270/362，仍有 tags_classes、tags_own_classes 等视图记号差异。
沙盒日志有「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没跑跨进程的 regshare，没模拟真实断电或盘满。

## 沙盒外复测

在有 rt、night-tools 和两套 MinGW 的仓库根执行。最后的 regshare 要在能跨进程传句柄的环境跑，两种位数应各对 48 行。
小题脚本另留细账，按它输出的目录查看，确认后清理。计时题复测当前版本，做前后对照时在 be9f2356 单独编出原版测试程序，按上面的顺序交替跑。

```sh
(
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3 CARGO_NET_OFFLINE=true
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/tree-check.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(
cd base
cargo fmt --all --check
for arch in x86_64 aarch64; do
  cargo clippy --offline --locked -j 3 --all-targets --target "$arch-apple-darwin" -- -D warnings
  du -sh "$CARGO_TARGET_DIR"
done
for arch in x86_64 aarch64; do
  t="$arch-apple-darwin"
  cargo test --offline --locked -j 3 --target "$t" -p base-nt --lib -- registry:: registrar:: seed:: names::tests:: reboot:: --test-threads=1
  cargo test --offline --locked -j 3 --target "$t" -p base-host --lib -- hive::tests:: calls::keys::tests:: runtime_registry:: reboot:: --test-threads=1 --skip one_of_many_goes_on_with_what_was_left
  cargo test --offline --locked -j 3 --target "$t" -p base-host --lib -- runtime_registry:: --ignored --test-threads=1
  cargo test --offline --locked -j 3 --target "$t" -p base-host --test key_watches -- --test-threads=1
  du -sh "$CARGO_TARGET_DIR"
done
cargo test --offline --locked -j 3 --release --target x86_64-apple-darwin -p base-host --lib -- same_boot_damaged_tree --test-threads=1
cargo test --offline --locked -j 3 --release --target x86_64-apple-darwin -p base-host --lib -- --ignored --exact hive::tests::cost_of_reopening_a_tree --test-threads=1 --nocapture
)
for probe in reglink.c wowreg.c wowmark.c regshare.c; do
  bash night-tools/small.sh "$probe"
done
)
```
