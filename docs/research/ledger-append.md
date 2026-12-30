# 注册表长值写到一半，接着写短值（B137⑤）

Server 2025 的 [64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)
regshare 题问几个进程看见什么。child_writes 答 0 0 22，died 答 3 0 66，race 有 1200 个值和 20 把子键。
底座按 [ADR 0318](../adr/0318-one-registry-as-a-ledger.md) 第 1、6 条让几个进程共用一本账。下面只试这本账的写入和恢复。

## 复现

在 75addcbe7 上先加[故障题](../../base/crates/host/src/hive/tests/append.rs)。
把 v 改成 old，读出刚写的一笔。再把 v 改成二进制长值，前三字节是 new，接上刚才那一笔，末尾补零。
沿用[短写题](ledger-short-write.md)让长值只写前半就报错。接着只写 new，这次答成功，原句柄读到 new。
把临时文件首页的开机号改一个字节，重新打开。恢复时核对完短值又看见了完整的旧记录，v 退回 old。
这是特意构造的字节排列，不能由它推断日常安装时发生的频率。

另一组在写完但还没改本地时用第二把句柄动文件。把校验和正文一起换成等长的另一笔，
改大值末字节、截短、添硬链接、改树位置或退回账尾，原来都报成功，还触发了监看。
建键时另试了附带描述符的第二条末字节被改。两种架构改前各八处失败。下面分别是短值重开结果，
以及换入另一笔时的返回值、是否通知、是否向前公布账尾。

~~~text
  left: Ok([111, 108, 100])
 right: Ok([110, 101, 119])
  left: (Ok(()), true, true)
 right: (Err(Status(3221225805)), false, false)
test result: FAILED. 2 passed; 8 failed; 0 ignored
~~~

## 写入和恢复

按 [ADR 0393](../adr/0393-ledger-append.md)，[NT](../../base/crates/nt/src/registry/ledger.rs) 交出整笔的字节数组，
[宿主](../../base/crates/host/src/hive.rs) 暂存首条长度，开头和末尾各留四字节零。两处零分工不同。
开头的零挡住尚未核对的整笔，末尾的零隔开之前写剩的字节。短值和长值重试都从已公布的账尾开始。
共享压短也会在相同位置写新树，两条路共用这一步。树仍须放得进一条记录的四字节长度。
Rust 的 `Writer::append` 从借用字节切片改为接收 `Vec<u8>`，仓库内的实现都已更新。盘上已有的账不需要转换。

按 Apple pread(2)、pwrite(2) 在原写锁内分块读回，连两处零一起核对。树位置、账尾、账本记号、开机号和名字仍须相符。
核对失败沿用 REGISTRY_IO_FAILED，本地和另一份打开仍读到 old，监看还在，复原后重试才触发通知。
保留失败时的文件另测换次开机，仍读到 old。另验新监听者加入不会误拒，带描述符建键失败后重试，两份都能开到，重开也能开到。
定稿加一题，在末尾四字节里改一字节，同样不公布。

## 实测

在 test 配置下关增量和调试信息，用同一把已打开的键反复写值。4 字节每批 2000 次，131073 字节每批 8 次，
各 9 批，每批算单次平均纳秒，取中位。含测试故障点的空检查，计时后重开核对末值。改前和定稿分开跑，机器负载会影响结果。

| 架构 | 字节 | 改前 | 改后 |
|---|---:|---:|---:|
| aarch64 | 4 | 8936 | 13654 |
| aarch64 | 131073 | 134645 | 164619 |
| x86_64 | 4 | 11710 | 16194 |
| x86_64 | 131073 | 189994 | 208036 |

小值改写每次约多 4～5 微秒。持写锁期间多做一次按名核对、读回和补长度，大值按最多 64 KiB 一块读回。
没有测真实软件的安装耗时。普通追加不反复读前面整本账。已读旧账被改、最后一次核对后换件、
别的写者直接改长度、旧版写入和首页映射被截短仍有风险。没有逐笔强制落盘，不能从模拟换开机号推断真实断电后的落盘次序。

定稿两种架构各有以下输出。含计时跑过一次，去掉计时另跑三次。

~~~text
test hive::tests::append::shorter_retry_leaves_no_extra_entry ... ok
test hive::tests::append::truncated_value ... ok
test result: ok. 11 passed; 0 failed; 0 ignored
test result: ok. 10 passed; 0 failed; 1 ignored
~~~

## 沙盒外复验

本机用两次打开同一临时账本验共享。真实父子进程、断电、盘满和新旧程序混用未验。
在带 rt、timeout 和两套 MinGW-w64 的独立 Mac 验收树根运行。先验普通追加，再沿用
[共享压短题](ledger-shared-tree.md)验父子各写 262147 字节、重开和 regshare 两卷各 48 行。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/append.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
        hive::tests::append:: --include-ignored --test-threads=1 --nocapture)
done
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/ledger-shared-tree.md | sed '1d;$d' | bash
)
~~~

2026-12-30 补一条：长值写到一半失败，紧接着共用的那几个进程压短，新接上的树末尾恰好碰到失败的长值里一整笔旧改值。换次开机没有把它当成后来写的（`tree_after_failed_value`），现在的代码一加就过，留着防退步。
