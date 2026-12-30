# 注册表预留成功，追加只写了一半（B137⑤）

[ADR 0318](../adr/0318-one-registry-as-a-ledger.md)要求记不上的改动答失败，原参数重试也不能报假成功。
[上次复查](ledger-reserve.md)验证了追上别人的改名后再预留、读到坏账停笔。这次让预留成功，文件只收下半笔。
在 a0e5b367e 的实现上，实测改值报错，账尾没动，等着听的事件却响了。
顺着旧代码看，当前进程先换值再写文件，写失败后同值重试会命中「没变」直接返回。别的进程和下次启动按原账尾读，拿到的仍是旧值。

## 依据和范围

- [Server 2025 的 64 位答卷](../../tools/nt-answers/regshare/windows-2025.tsv)和[32 位答卷](../../tools/nt-answers/small32/regshare.windows-2025.txt)里，hears_same_value 是 0，hears_unvalue 是 1 2，rename 是 0 0 9，gone_guard 是 1018 back=2。spell_other 和 spell_again 区分覆盖与删后重建的名字、次序。
- 键的修改时间看[整卷](../../tools/nt-answers/windows/windows-2025.tsv)的 NtSetInformationKey/time_now。设置描述符沿用微软《ZwSetSecurityObject》和现有权限检查。写失败的错误沿用 ADR 0318 的 STATUS_REGISTRY_IO_FAILED。文件短写是底座内部故障，未在 Windows 上模拟盘满。

[登记操作](../../base/crates/nt/src/registry/ledger.rs)先追账、预留、拼出这一笔。在[键](../../base/crates/nt/src/registry.rs)和[值表](../../base/crates/nt/src/registry/values.rs)里通过原有检查后，写全才改本地。
这样不用把已触发的监看、旧句柄、值的顺序和索引逐个还原。写文件期间会占着该键或父键的锁，未量慢盘上的等待时间。
[宿主](../../base/crates/host/src/hive.rs)在键锁外、仍持有文件写锁时公布新账尾。写失败不挪账尾，下一笔从同一位置开始。回调仍等账锁放下。
[设置已有键的描述符](../../base/crates/host/src/calls.rs)只取一次打开的对象，[算出新副本](../../base/crates/nt/src/security.rs)后记账，成功才装到该对象上。原来按句柄号查两次，未实测中间关掉再用这个号的时序。

## 怎么验

在仓库内的开发构建上串行测。只让测试线程指定的下一笔写到一半报错，文件、映射、写锁都用原实现。用一个进程两次独立打开同一份临时账本。
改前 aarch64 的两次失败各摘一段。第二次用原来的先改后记顺序，原本没有单独描述符，失败后却留了一份。修后改由设置描述符的入口测。

~~~text
test hive::tests::retry_after_short_write ... FAILED
改值失败不通知
test registry::ledger::tests::a_change_that_cannot_be_written_down_fails ... FAILED
assertion `left == right` failed
 right: []
~~~

1. retry_after_short_write 逐项测改值、添默认值、删值、建键、改名、删键和改时间。失败时查账尾、事件、原句柄、同名打开、旧值和改动树。重试须推进账尾，再核对第二份和全部关掉重开的树。
2. short_write_after_rename 用 64 个值走索引，原句柄追上改名，删值半途失败。改名要报，删值的监看留给重试。另一份先插入默认值，再从原句柄删，检查后一项和重开结果。
3. a_change_that_cannot_be_written_down_fails 分开测预留失败、预留后追加失败。后者用内存账本，已有键从默认描述符和自定义描述符各试一次。随机回放和压短也从同一个设置入口走。
4. security_edits_take_turns 核对纯内存树也串行修改描述符，文件账的替身另查两次修改、另一份打开和从头回放。初版没接账本时答 `assertion failed: local.turn.try_lock().is_err()`，补上本进程的写锁后通过。caught_up_value_is_not_written_twice 在拿到写锁时才追到同值，核对账长不再增加。

## 本轮输出

根工作区和底座各跑 cargo fmt --all --check、两种架构的 cargo clippy --all-targets --target 对应目标 -- -D warnings，均退出 0。
下表依次为 base-nt 选测、base-host 选测和 key_watches。每组单线程驱动，没跑 400 线程和读系统字体的题，手动计时和依赖运行时的忽略项按原设置跳过。
压短失败题主动把自己的临时目录改为只读，预期打印 Permission denied (os error 13)，恢复权限后题目通过。

~~~text
aarch64 nt  test result: ok. 128 passed; 0 failed; 0 ignored; 0 measured; 982 filtered out; finished in 1.88s
aarch64 host  test result: ok. 91 passed; 0 failed; 4 ignored; 0 measured; 890 filtered out; finished in 14.65s
aarch64 watch  test result: ok. 11 passed; 0 failed; 3 ignored; 0 measured; 1 filtered out; finished in 1.73s
x86_64 nt  test result: ok. 128 passed; 0 failed; 0 ignored; 0 measured; 982 filtered out; finished in 2.95s
x86_64 host  test result: ok. 94 passed; 0 failed; 6 ignored; 0 measured; 996 filtered out; finished in 14.55s
x86_64 watch  test result: ok. 11 passed; 0 failed; 3 ignored; 0 measured; 1 filtered out; finished in 3.55s
~~~

## 沙盒外复测

在有 rt 和 night-tools 的工作树根运行下段。小题会初始化测试 C 盘，启动要枚举目录外的字体，regshare 还需跨进程通信。本轮未跑这些小题。
对照 small.txt，reglink 两种位数的下限各 46 行，regshare 各 48 行，另核对 gone_guard、rename 和 hears。同机重开未模拟真实盘满、断电或安装器。
这次没改跨开机的验账和校验规则。新建键时附带的描述符仍是另一次写入，不能保证两笔一起成败。

~~~bash
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3 CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/check-c-001.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
cd base
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo test --offline --locked -j 3 --target "$target" -p base-nt --lib -- registry:: security:: system_keys:: registrar:: seed:: names::tests:: reboot:: --test-threads=1
  cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- hive::tests:: calls::keys::tests:: runtime_registry:: reboot:: --test-threads=1 --skip one_of_many_goes_on_with_what_was_left
  cargo test --offline --locked -j 3 --target "$target" -p base-host --test key_watches -- --test-threads=1
done
)
for probe in reglink.c regshare.c; do
  bash night-tools/small.sh "$probe"
done
)
~~~

## 真写满的盘（2026-12-30）

[盘满题](../../base/crates/host/src/hive/tests/full.rs)在 24 MB 的 APFS 映像上把盘写到一个字节也要不到，再改值、重开、换开机号，腾空以后接着写。要建映像、挂上，平常不跑：

~~~sh
cd base && cargo test -p base-host --lib -- --ignored --nocapture tests::full
~~~

连跑 30 回，每回两百多次改值答写不进去，答过成功的一个不少，答失败的一个没留下，腾空以后照写。小的改值能用完先占好的地方，不是一满就都失败。
有几回账本接不上：换过开机要修账，修账要落盘，那一步答没有地方。这时程序开不了、报注册表打不开，账没有动，腾出地方再开就好。
同一份盘上实测：改名、硬链接、新建、截短都答 ENOSPC，原地盖写、msync、删文件照样行。
