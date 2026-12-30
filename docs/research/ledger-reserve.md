# 注册表追账后再预留写入空间（B137⑤，2026-12-28）

## 为什么要先追账

[ADR 0318 第 1、6 条](../adr/0318-one-registry-as-a-ledger.md)要求拿到写锁以后先照做别人记的账，
再占好盘上的地方，最后才动自己这棵树。[regshare 真机答案](../../tools/nt-answers/regshare/windows-2025.tsv)
的 `Reg/rename` 是 `0 0 9`，原句柄还能读到值，旧名打不开，新名打得开。
[reglink 真机答案](../../tools/nt-answers/reglink/windows-2025.tsv)的 `Link/make_through` 是
`00000000 1 \real\new`，穿过链接建键要记到目标上。`Link/make_missing` 还问到了目标末段本来不存在的情形。

复查 26aa2e68 把系统配置的两种路径接在一起时，往下查到记账原来就有的次序问题。
写入前按旧路径的 UTF-16 单元数乘四，再加 1024 字节和变长字段。拿到文件锁后先占地方，再读别人的账。
中间能有好几层改名，也能有链接换目标。调试构建在本地改完以后才发现超长，有断言。
发布构建没有这道断言，文件一般按 64 KiB 一次扩展，余量够时仍能写完。没有观察到实际盘满丢数据。

## 复现

同进程的两份 Registry 共用一串字节，各记读到哪。先跑 aarch64。接入脚本把两个测试先收进了 c270a880，
并清空了构建目录。重新建临时家和编译后，修前输出节选如下。

```text
test registry::ledger::tests::reserve_after_ancestor_renames ... FAILED
test registry::ledger::tests::reserve_after_link_changes_target ... FAILED
1565 > 1194
1596 > 1266
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 1042 filtered out; finished in 0.01s
```

- 第一份先拿到末层句柄，另一份把三层短名分别改成 250 个字的名字。第一份按旧句柄删值时才读到三次改名。
- 第二题沿用原来测试同名链接的 Late。初查时链接指着短名，拿到账本才看到另一份把链接改指到三层长名下。
  核对新建的键只在新目标下，另一份和从头读账的一份都看得见。
- 另用两个打开的文件句柄读写临时账本。把记录的剩余空间缩到 1280 字节，旧算法会认为够。
  删值后检查账尾确实越过 1280 字节，预留范围也已增加。关掉重开，未删的值还在，旧名没有重新出现。

文件题还发现，已经打开的账本读到坏记录时，原来照样把进度挪到最后，下一笔就能按旧路径写。
在临时账本连续改名两次，第二笔的校验字段改一个字节。只改预留次序时实测如下。

```text
test hive::tests::reserve_after_ancestor_renames ... ok
test hive::tests::unread_rename_stops_writing ... 底座：注册表的账本读到坏的一笔：invalid data
FAILED
  left: Ok(())
 right: Err(Status(3221225805))
```

## 改动

- [登记项](../../base/crates/nt/src/registry.rs)把建子键从查找中分出来。
  [记账](../../base/crates/nt/src/registry/ledger.rs)在写锁内追上别人，重新解析创建目标，
  拿最终要写的同一条路径算长度。固定字段按最长的写值记录留 33 字节，另加 UTF-16 路径和各自的变长字段。
  按句柄删、改名用动手前的路径。找到了已有键就不另记。账格式、种子和编号路径的规则都没改。
- [文件账本](../../base/crates/host/src/hive.rs)只把读到的位置挪过完整记录。读不完时不准追加，
  两次删值都答 `STATUS_REGISTRY_IO_FAILED`，本地值和文件账尾不动。测试把原笔放回以后，再删一次能按新路径记账。
  没有在几个进程还开着的时候修剪文件。已打开的键仍可读到本进程最后一次追上的状态。
- 从拿写锁到公布新账尾用同一把锁。退出时先放文件锁、再放本进程的锁，最后送通知。
  [改描述符的入口](../../base/crates/host/src/calls.rs)先取得预留，再直接做原有设置，成功才记账。
  用不肯预留的内存账测试建、删、改名、写值、改描述符都不能提前改动本地树。
  预留成功后真正写文件发生 I/O 错误时，原来本进程可能已经改了的问题仍在。

## 验收


底座格式、两个目标的全目标 Clippy（`-D warnings`）通过。每次只跑一组，测试线程数设为 1。
跳过启动 400 条线程的 `one_of_many_goes_on_with_what_was_left` 和手动计时的两项 hive 测试。
本地 rt 的登记测试另跑。下表是各组通过数，失败均为 0。

| 目标 | base-nt 相关单测 | base-host 相关单测 | 本地 rt | key_watches |
|---|---:|---:|---:|---:|
| aarch64 | 115 | 73 | 2 | 8 |
| x86_64 | 115 | 76 | 3 | 8 |

aarch64 文件账两题单跑的输出如下。坏记录题在临时文件中故意改坏一笔，出现诊断符合预期。
另一题 `a_ledger_that_cannot_be_made_shorter_is_still_used` 自己把临时目录设成只读，再恢复权限，测试输出的 `Permission denied (os error 13)` 也是预期结果。

```text
test hive::tests::reserve_after_ancestor_renames ... ok
test hive::tests::unread_rename_stops_writing ... 底座：注册表的账本读到坏的一笔：invalid data
ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 808 filtered out; finished in 0.02s
```

用 night-tools/small.sh 分三次运行，按程序位数分别和各自的原卷逐行计数，重复行只数原卷里的次数。
reglink 两份连次序都相同，另两题保持 small.txt 的下限。

| 题 | 64 位 | 32 位 |
|---|---:|---:|
| reglink | 46/46 | 46/46 |
| wowreg | 226/232 | 300/304 |
| wowmark | 326/362 | 293/362 |

小题 stderr 有「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
没有跑跨进程的 regshare。上面的文件题是同进程两次打开文件，没有验证真跨进程、真实安装器或盘满。
开工时含自动清理的组合命令、收尾时清本轮测试家和三份细账，都被自动审批拒绝，报 `Rejected("approval request failed")`，未说明原因。未重试清理。接入脚本收进 c8099d18 后，再查 target-cx 只剩 PROGRESS.md。

## 沙盒外复测

在有 rt 和 night-tools 的工作树根执行。最后一题 regshare 两种位数的下限各 48，重点看 rename、gone_guard、together。
小题脚本另留细账。盘满只在隔离测试卷上另验，勿填满日常使用的磁盘。

```sh
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3 CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/check-055.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash" TMPDIR="$work/tmp"
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST" "$TMPDIR"
(
cd base
cargo fmt --all --check
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo clippy --offline --locked -j 3 --all-targets --target "$target" -- -D warnings
  cargo test --offline --locked -j 3 --target "$target" -p base-nt --lib -- registry:: system_keys:: registrar:: seed:: names::tests:: reboot:: security::tests:: --test-threads=1
  cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- hive::tests:: calls::keys::tests:: runtime_registry:: reboot:: --test-threads=1 --skip one_of_many_goes_on_with_what_was_left
  cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- runtime_registry:: --ignored --test-threads=1
  cargo test --offline --locked -j 3 --target "$target" -p base-host --test key_watches -- --test-threads=1
done
)
for probe in reglink.c wowreg.c wowmark.c regshare.c; do
  bash night-tools/small.sh "$probe"
done
)
```
