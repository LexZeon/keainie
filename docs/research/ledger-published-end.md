# 注册表首页写错树的位置，账尾外还有一笔（B137⑤）

[ADR 0318 第 1、4、6 条](../adr/0318-one-registry-as-a-ledger.md)把写全一笔和公布账尾分开。同一次开机，其他使用者从账尾知道哪些改动已经生效。
换次开机，首页和记录可能先后落盘，恢复时收下校验连得上的整笔。
[Server 2025 的 64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和[32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)答卷各 48 行，逐字节相同。
其中 child_reads 答 11，child_writes 答 0 0 22，died 答 3 0 66。它们核对程序间可见的值。下面的坏账只涉及底座自己的存盘格式。

## 三种错位

[上次核账尾](ledger-tail.md)已经测过首页漏记第一棵树。[检查树头](ledger-tree-header.md)也能认出普通记录。
这次把两件事放在一起。先让底座把 old=one 压到树里，接着写 new=two，再把 old 改为 unfinished。
关掉所有使用者后，把首页账尾退回 two 之后，保留最后一笔的全部字节。只换首页里记的树位置。

在 da3ba8c1a 的实现上先跑合并后的五题，aarch64 输出摘录如下。正常位置和漏记两题通过。指向普通改值、预留区和越界三题都把 unfinished 当成了已公布的值。

~~~text
test hive::tests::recover_tree_at_an_ordinary_entry ... FAILED
test hive::tests::recover_tree_in_reserved_space ... FAILED
test hive::tests::recover_tree_out_of_range ... FAILED
  left: Ok([117, 110, 102, 105, 110, 105, 115, 104, 101, 100])
 right: Ok([111, 110, 101])
test result: FAILED. 2 passed; 3 failed; 0 ignored; 0 measured; 1098 filtered out; finished in 0.12s
~~~

原先错位时连账尾也一并放弃，从头读到文件末尾。[独占打开](../../base/crates/host/src/hive.rs)现在分别核对这两个位置。
开机号相同、账尾在已验过的树尾和文件末尾之间时，先只核对到公布的位置。树位置写错就从头找树。
错位且核对不到公布位置时，从最后一笔完整记录后面再查一次，区分账尾落在一笔中间和记录真的坏了。正常位置的坏账仍按原界限处理。
没有改盘上格式、共享打开规则或 Windows 接口。

## 复测范围

- 五题共用建树、写值、改首页和续写的步骤。对同一份原件分别保留和改动开机号。前者读 one，后者读 unfinished，两者都要读到 two。另开一份看同一结果，续写 three 后再模拟换次开机，核对树位置、账尾和三个值。
- 还没有压成树时，把树位置指向一笔删键。账尾在删除前，重开仍读到 two。账尾再退一个字节，落在第二次改值里面，原规则能核对完这笔和删除，重开键已不在。再破坏第二次改值的末字节，核对只到 one，副本和原件逐字节一样，续写 three 后重开仍在。日志摘录为 `底座：注册表的账本只核对到 156 字节，首页记的是 239 字节`。
- 同一进程独立打开文件、持共享锁时，错位和漏记都答 InvalidData，原件不动，等独占者恢复。没有在其他使用者仍开着时改写文件。
- 模拟换次开机只改测试账本的开机号。当时若没有新写入覆盖未公布的记录，换次开机仍可能按第 6 条收下它。[后续修补](ledger-unpublished.md)让独占核账后不再接回这一笔。未测真实断电、磁盘故障、进程间争用或真实安装器。

## 本轮输出

根和底座的格式检查及两架构全目标 Clippy 禁警告均通过。x86_64 的 base-host 改前和定稿均编过。
两架构各单独跑五轮上面六题，每轮都答 `6 passed; 0 failed`。宿主合测含 hive、calls::keys、runtime_registry 和 reboot，NT 含 registry、system_keys、registrar、seed、names、reboot 和 security。

~~~text
aarch64 宿主  test result: ok. 116 passed; 0 failed; 5 ignored; 0 measured; 983 filtered out; finished in 15.49s
x86_64  宿主  test result: ok. 119 passed; 0 failed; 7 ignored; 0 measured; 1089 filtered out; finished in 16.89s
aarch64 NT    test result: ok. 132 passed; 0 failed; 0 ignored; 0 measured; 1029 filtered out; finished in 1.83s
x86_64  NT    test result: ok. 132 passed; 0 failed; 0 ignored; 0 measured; 1029 filtered out; finished in 2.87s
~~~

两架构另各过盘符写失败通知 1 项、注册表视图 1 项、监看 13 项和运行时登记 2 项。
用本目录 rt 时都报 `Count { files: 409, scripts: 545, failed: 0, folders: [] }`。
只查测试文件所在卷，跳过 400 线程、查系统字体和手工计时。只读目录题主动制造 Permission denied，恢复后通过。

## 怎么复验

在有 rt、night-tools、两套 MinGW 和 timeout 的 Mac 验收副本根目录运行。最后一步在允许跨进程的环境做。
[regshare.c](../../tools/nt-answers/regshare.c) 对照父子读写、通知和子程序写后退出，预期 64 位和 32 位各 48/48。两份答卷在 small.sh 打印的细账目录。
这一步不制造坏账，错位、半笔和留底由前面的宿主测试检查。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/published.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
cd base
for arch in aarch64 x86_64; do
  cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- hive::tests:: --test-threads=1 --skip one_of_many_goes_on_with_what_was_left
  cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- registry:: --test-threads=1
done
)
bash night-tools/small.sh regshare.c | tee "$work/scores"
awk '$1=="regshare.c" && $2==48 && $3==48 {n++} END {exit n!=2}' "$work/scores"
)
~~~
