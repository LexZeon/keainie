# 重开注册表时拦下换过的尾账（B137⑤）

[Server 2025 的 regshare 答卷](../../tools/nt-answers/regshare/windows-2025.tsv)中 child_reads 答 11，child_writes 答 0 0 22。
程序写入的值要能交给别的程序。[ADR 0318](../adr/0318-one-registry-as-a-ledger.md)规定共享账只往后加，
[ADR 0391](../adr/0391-ledger-start.md)规定读完才能接入、做续装。下文问的是底座自己的账本出了错时怎么办。

## 两笔都完整，读到的却是旧值

在 963a26798 上先加[临时账本题](../../base/crates/host/src/hive/tests/tail.rs)。写同一把键，先写 old，再写 new。
初验通过后，用另一把句柄按 Apple pwrite(2) 把前一笔原样写到后一笔的位置。文件号、总长度、公布的账尾都不变。
[上次](ledger-snapshot.md)已对照过改动树。这两笔在树后面，回放时只看长度和各自的校验，旧值就能通过。

修前两种架构各六例，只有独占压短那例通过。改动放在准备种子时，独占压短已经记下整份原账，换文件前能查出来。
共享压短在准备种子后才回放，取错了值，后面的复核也都在和这个错值比较。下列分别是初次独占接入、共享压短。
前三项是报错、开始续装、已接入，第四项是公布了新树或换了文件。

~~~text
读到 Ok([111, 108, 100])
  left: (false, true, true)
 right: (true, false, false)
  left: (false, false, true, true)
 right: (true, false, false, false)
test result: FAILED. 1 passed; 5 failed; 0 ignored
~~~

## 初验和回放

- [宿主](../../base/crates/host/src/hive.rs)保留初验读出的尾账。恢复时只留最后一棵完整树以后能接上的整笔。
  树位置错、原账尾又落在半笔里时，第二段从那笔开头补读。测试分别改写第一段和第二段，接入都停止，复原后能重开。
- 回放前按 Apple pread(2) 每块最多 64 KiB 对照原件。正常追加允许接入，原段逐字节相同才读追加部分。
  共享压短失败仍会尝试接原账，原账变过同样过不去。核对独占、共享、模拟换次开机、先有树、跨块、压短失败后重试和追加后双方互读。
- 共享压短先公布账尾，再公布树位置。位置晚到时，已经核过的尾账里可能包含这棵树，接入只回放它后面的记录。
  第一版在 aarch64 补测时把位置改指向普通二进制值里的一棵完整树，得到「读到 Err(Status(3221225524))」「left: (false, true)」。
  现在落在初验段里的新位置前面必须正好是完整的若干笔，该处的树长也要相同。两种情况分别测试。
- 原段没变且没有追加时，直接借用副本。共享期间又有追加，可能同时保留初验段和拼好的尾账。接入后释放，普通读写不做这轮检查。
  初验前就已经换过的整笔、首次看到的树位置本来就指向值里的完整树、末次核对后再改、运行中截短共用首页仍有风险。

## 重开代价

沿用[尾账计时](ledger-tail-replay.md)中的 cost_of_reopening_a_tail，test 配置，宿主和 NT 都未开优化，关增量和调试信息。
每次独占重开临时热账 100 遍，三轮平均微秒的中位数。先跑修前再跑定稿，没量冷盘和实际应用启动。单项数字受机器负载影响。

| 架构 | 值数×字节 | 改前 | 改后 |
|---|---:|---:|---:|
| aarch64 | 1×4 | 92.755 | 96.977 |
| aarch64 | 512×4 | 2221.474 | 2269.987 |
| aarch64 | 12×4096 | 224.390 | 229.718 |
| aarch64 | 1×61440 | 196.385 | 213.619 |
| x86_64 | 1×4 | 109.868 | 123.238 |
| x86_64 | 512×4 | 3475.058 | 3630.417 |
| x86_64 | 12×4096 | 291.086 | 333.993 |
| x86_64 | 1×61440 | 251.157 | 288.511 |

这八组中位数都比修前高。512 个小值的两种架构分别增加约 2.2% 和 4.5%。单个 60 KiB 值在 aarch64 上的三轮为 365.814、213.619、212.612 微秒，波动较大。

## 验收

宿主单线程合跑 hive::tests::、calls::keys::tests:: 和 reboot::tests::，略过 400 线程的 one_of_many_goes_on_with_what_was_left 和手动题。
failed_drive_record_does_not_notify 单独给尚未建立的 KEAINIE_BASE_HOME，计时题另跑。NT 合跑 registry:: 和 reboot::。
两架构各在同一进程里用不同的文件句柄模拟共用。共享压短题中故意换入旧值，日志中的 invalid data 是拒绝压短时的输出。

~~~text
test hive::tests::tail::before_shared_compaction ... 底座：注册表的账本压不短：invalid data
ok
test hive::tests::tail::recovered_in_two_parts ... ok
test hive::tests::tail::tree_inside_checked_value ... ok
test hive::tests::tail::tree_marker_arrives_late ... ok
新题各     test result: ok. 10 passed; 0 failed; 0 ignored
aarch64 宿主 test result: ok. 201 passed; 0 failed; 10 ignored
x86_64 宿主  test result: ok. 202 passed; 0 failed; 11 ignored
独立家各     test result: ok. 1 passed; 0 failed; 0 ignored
NT 各        test result: ok. 87 passed; 0 failed; 0 ignored
~~~

## 沙盒外复验

在有 rt、timeout、两套 MinGW-w64 和空 target-cx 的独立 Mac 验收树根运行。
用[上次的脚本](ledger-snapshot.md)复跑本次故障题和尾账计时，再跑两种位数的顺序重开、
[真实父子共用大值](ledger-shared-tree.md)和 regshare 两卷（各 48 行）。真实断电和盘满未模拟。

~~~sh
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/ledger-snapshot.md |
    sed '1d;$d;s/hive::tests::snapshot::/hive::tests::tail::/;s/cost_of_reopening_a_tree/cost_of_reopening_a_tail/;s/snapshot\.XXXXXXXX/tail058.XXXXXXXX/' | bash
~~~
