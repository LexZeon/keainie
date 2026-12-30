# 注册表压短和恢复期间原地改写（B137⑤，2026-12-29）

[ADR 0318 第 4～6 条](../adr/0318-one-registry-as-a-ledger.md)要求，独占压短不成可以接着用旧账，断账先抄原样再修。
Server 2025 的 [64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)
答卷各 48 行，cmp 相同。child_reads 答 11，child_writes 答 0 0 22，died 答 3 0 66。改过的值，下一份打开要能读到。
以下是 Mac 这边底座自己存账时的故障。没有改变 Windows 接口、文件格式或锁的约定。

## 同一个文件号下的新值

[换件](ledger-replace.md)和[运行中换账](ledger-live.md)已经按名字核过设备号、文件号和硬链接数。
在 04b78709d 上用另一把句柄按 Apple pwrite(2) 写回去，文件号不变。同名、同号、等长的新账仍会被压短前读到的内容盖掉。

先加[故障题](../../base/crates/host/src/hive/tests/rewrite.rs)。独占开账时丢易失键，草稿落盘到改名之间，把含 old 的原件原地改成含 new 的有效账。
改前 aarch64 实答如下，第一项是这次开账有没有停下来，第二项是下次读到的值。

~~~text
new_value_before_rename
  left: (false, Ok([111, 108, 100]))
 right: (true, Ok([110, 101, 119]))
restart_only_with_intact_copy
  left: (false, 16384)
 right: (true, 5)
test result: FAILED. 1 passed; 5 failed; 0 ignored; 0 measured; 1322 filtered out; finished in 0.19s
~~~

第二题原件只有 5 字节，副本末字节已变，仍重建了 16384 字节的空账。另三题分别是追加后仍换账、被改过的草稿成了正本、坏尾副本已变仍改首页。过的是手动计时。
定稿把换入账的 BUSY 和 ROOM 也设成开账时的值，核对停下时原件的文件号和全文，再重开读 new。
追加题最初直接比开门前的首页，漏算了正常开账亮 BUSY 和清 ROOM，现把这两个字计入期望，其他字节和追加的 more 一起核对。

## 哪些地方停下来

[宿主](../../base/crates/host/src/hive.rs)只在独占压短或抄坏账时多读文件。按 Apple pread(2) 从打开的句柄取内容，读前读后看长度。
至多 1 MiB 直接逐字节比较。更大的先算首页，再每 64 KiB 一块，末尾不足一块也算。比较总长和 Rust DefaultHasher 的 64 位摘要。
界限用来限制每份留在内存中的字节数。摘要只在这一次开账比较，可能碰撞，不作防伪用。

- 生成新树前记下原件。草稿按将要写的首页和整笔树算，首页落盘后才写开机号。按 Apple rename(2) 换名前复核内容和名字。原件有变，本次停止接账。只坏了草稿，留下改过的草稿，复核原件后接着用旧账。下次开账另取新名字。
- 坏账按开始抄时的长度复制。要原地收短账尾或换成新文件，两条路都在动手前复核副本和原件。哪边不符都停下。再开时另留副本。
- 定稿另测草稿被截到 5 字节、超过 1 MiB 的草稿末字节有变、大副本最后 3 字节中改掉一个。重试后核对旧草稿、新账、两次留底，另验原账损坏处以前的值还能读出。

仍有空当。读各块时、第一次记录内容前和最后一次核对后仍可能改写。若外部截短正在使用的映射，访问也仍有风险。
未改写入或同步失败时对半成品的清理、已接账后的普通追加和共享压短。沿用[启动入口](../../base/crates/host/src/run.rs)的处理，开账失败后程序仍可能运行，该次没接上账的修改退出就丢。

## 开销和回归

两种架构用 test 配置，关闭增量编译和调试信息，单线程。每轮先还原含易失键的原件，只量独占 open 到压成新树返回，21 回取中位数，单位微秒。
aarch64 首版两档都算摘要，分别 3572、6722，定稿改成小账直接比较。以下按值的大小列，只有 aarch64 量了改前。

| 值 | aarch64 改前 | aarch64 定稿 | x86_64 定稿 |
| --- | ---: | ---: | ---: |
| 3 字节 | 2804 | 2809 | 2752 |
| 256 KiB | 3675 | 3823 | 4498 |

计时含写盘，单轮差值会受机器负载影响。没有量实际安装器或大账压短耗时。
两架构按 hive 和 calls::keys 选宿主测试，跳过 400 线程题。独立家的盘符登记失败通知和本次计时各单跑 1 项通过，其他手动计时未跑。
NT 按 registry 选题。以下摘自本机输出。

~~~text
aarch64 宿主  test result: ok. 68 passed; 0 failed; 5 ignored; 0 measured; 1256 filtered out; finished in 11.89s
x86_64  宿主  test result: ok. 69 passed; 0 failed; 6 ignored; 0 measured; 1372 filtered out; finished in 11.76s
aarch64 NT    test result: ok. 80 passed; 0 failed; 0 ignored; 0 measured; 1149 filtered out; finished in 1.59s
x86_64  NT    test result: ok. 80 passed; 0 failed; 0 ignored; 0 measured; 1149 filtered out; finished in 2.65s
~~~

收尾时再合跑六项新回归、六项原有换件题和一次计时。两架构各三轮，每轮均为 `13 passed; 0 failed`。
三轮 256 KiB 的中位数，aarch64 为 3716、3774、3818 微秒，x86_64 为 4680、4673、4322 微秒。

## 沙盒外复跑

本轮只在同一进程内另开句柄，未测跨进程、真实盘满、断电。下面在备有 rt、两套 MinGW 和 timeout 的 Mac 独立验收树根运行。
前半复跑故障题，末段的 [regshare.c](../../tools/nt-answers/regshare.c) 验父子进程的写、读、通知和退出，预期两种位数各 48/48。它不会在别的进程制造原地改写。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 SMALL_JOBS=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/ledger-rewrite.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
        hive::tests::rewrite:: hive::tests::publication_ --include-ignored --nocapture --test-threads=1)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
SMALL_COUNT=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$PWD/rt" "$work/check" regshare.c | tee "$work/scores"
awk '$1=="regshare.c" && $2==48 && $3==48 {n++} END {exit n!=2}' "$work/scores"
)
~~~
