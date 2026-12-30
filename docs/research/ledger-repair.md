# 独占修注册表时，原件已经补好（B137⑤）

Server 2025 的 [64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)
regshare 答卷各 48 行，cmp 相同。child_reads 答 11，child_writes 答 0 0 22，died 答 3 0 66。
写好的设置要让另一次打开读到。[ADR 0318 第 6 条](../adr/0318-one-registry-as-a-ledger.md)要求断账先留底，
[ADR 0391](../adr/0391-ledger-start.md)要求整段接好才做续装。下面只问底座在 Mac 上修自己的文件。

## 先判了断处，后来才记原件

在 824b1854f 上先加[故障题](../../base/crates/host/src/hive/tests/repair.rs)。建 Vendor，给 v 先写 old 再写 new。
把最后一笔末尾三字节截掉。独占开账已算出只能读到 old，这时用另一把句柄按 Apple pwrite(2) 补全原件。
[原有的复核](ledger-rewrite.md)在抄副本时才第一次记原件。副本准确抄下了补好的内容，程序却仍把首页改为旧账尾。
没有外部改写时，普通的底座写入受文件锁约束，不会在这里插入一笔。

两架构各跑最初七道故障题和一道计时，只有计时通过。下面四项依次是开账报错、开始续装、注册表已接账、原文件号和补好的全文都保留。
缺尾读到 old。只剩五字节的首页补全后仍被空账替代，读值答 Err(Status(3221225524))。

~~~text
底座：注册表的账本只核对到 156 字节，首页记的是 240 字节
读到 Ok([111, 108, 100])
  left: (false, true, true, false)
 right: (true, false, false, true)
test result: FAILED. 1 passed; 7 failed; 0 ignored
~~~

## 哪些地方重新核对

- [宿主](../../base/crates/host/src/hive.rs)同次开机能直接读完的账仍走原路。要修时按 Apple pread(2) 记下整份原件，
  从首页重新找树、判断已公布范围、找断处。初判时唯一的树是坏的，记原件前已经修好，就按修好的树接账。
- 短首页或认不出的格式要从头记，取样后再核长度和原来的格式记号。准备抄副本时再核内容、文件号和名字，
  免得按旧长度截去新尾。抄完仍要核副本和原件。换次开机找回整笔、找回漏记的树等不留副本的路径，在改首页前也核对原件。
- 算出断处后改动的九例，覆盖补齐尾部、等长改回最后一字节（小账和大账）、补短首页、修格式记号、
  换开机号后补末笔、改已公布账尾、补好唯一的树、把刚重找出的树换成同长的另一棵。
  逐例核对失败时不接入、不续装、原件不动、不多留副本。重开读 new，再写 after，关掉再开两个值都在。
- 沿用独占压短的比法。至多 1 MiB 比全文，再大每次读 64 KiB，按原有分段取 64 位摘要。摘要可能碰撞。
  逐块读取期间反复改回、最终核对后再写、正在使用的首页被截短等仍有风险。未改空文件最初扩到一页的步骤。

## 换开机号重新核账的代价

[计时题](../../base/crates/host/src/hive/tests/repair.rs)每次把开机号置零，原样写回临时文件。拿到独占锁后，只量 check 到返回，
包括同步首页，不包括接入和压短。未开优化、关闭增量和调试信息，单线程，同一文件每档 15 次取中位数，单位微秒。

| 文件字节数 | aarch64 修前 → 修后 | x86_64 修前 → 修后 |
| ---: | ---: | ---: |
| 16624 | 5909 → 3779 | 9944 → 3800 |
| 1065458 | 6423 → 8628 | 14293 → 11632 |

前后分批跑，盘上同步时间波动大。修后 aarch64 上一次同一版测得 3803、9637。
不能据此说小账或 x86_64 快了。换次开机要多读两遍全本，留底还要再核一次。同次开机正常重开、日常查值和写值没有这几遍。

## 回归和外验

两架构分别跑 base-host 的 hive::tests::、calls::keys::tests::、reboot::tests::，只同时跑一题。
略过起 400 线程的 one_of_many_goes_on_with_what_was_left 和手动计时。通知失败题另给一个尚未创建的 KEAINIE_BASE_HOME。
新题含手动计时，另外十题已算在宿主里。base-nt 跑 registry:: 和 reboot::。

~~~text
新题各        test result: ok. 11 passed; 0 failed; 0 ignored
aarch64 宿主  test result: ok. 220 passed; 0 failed; 12 ignored
x86_64 宿主   test result: ok. 221 passed; 0 failed; 13 ignored
独立通知各    test result: ok. 1 passed; 0 failed; 0 ignored
NT 各         test result: ok. 87 passed; 0 failed; 0 ignored
~~~

本轮只在同一进程内多次打开。未验真正的断电、盘满、跨进程接手、旧版同时运行。
沙盒外在有 rt、timeout、两套 MinGW-w64 和空 target-cx 的独立 Mac 验收树根，复用[顺序重开](ledger-snapshot.md)
和[父子共用大值](ledger-shared-tree.md)的脚本，先跑这次的故障题，再验两种位数的写、回写、再开和 regshare 两份各 48 行。
组合命令未整段运行。

~~~sh
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/ledger-snapshot.md |
    sed '1d;$d;s/hive::tests::snapshot:: hive::tests::cost_of_reopening_a_tree/hive::tests::repair::/;s/snapshot\.XXXXXXXX/repair061.XXXXXXXX/' | bash
~~~

## 和分块恢复一起复测（re-self-c-061）

在 d93bef688 只接故障题的写入点，再合入修账复核。两架构各跑 repair 和 [recovery](ledger-blocks.md) 两组，含手动计时。
合前各「8 passed; 9 failed」，合后各「17 passed; 0 failed」。下表仍用未优化的 test 配置，单线程，时间含同步。

| 计时范围 | aarch64 合前 → 合后 | x86_64 合前 → 合后 |
| --- | ---: | ---: |
| 换开机号，16624 字节，check 中位微秒（15 次） | 3839 → 3784 | 5148 → 3843 |
| 换开机号，1065458 字节，同上 | 7659 → 11707 | 9541 → 14651 |
| 同次开机，预留 64 KiB，open 中位纳秒（11 次） | 31625 → 74416 | 42417 → 31042 |
| 换开机号，预留 64 KiB，同上 | 3848916 → 4536000 | 9742083 → 3793541 |
| 换开机号，预留 32 MiB，同上 | 3784959 → 136645083 | 11516375 → 198075291 |

找断处仍按 64 KiB 补读，到零即停，直接保留扫描时核过的最后一棵树。预留 32 MiB 时，接入前尾账容量合前合后都是 65536 字节。
独占修账另有两遍整本读取，找断处前记原件、写回前复核，预留区也参与。因此大段预留仍会拖慢换开机号后的第一次开账。
同次开机账尾完整时不多读这两遍。小账计时有波动。其余回归和组合外验命令见重新合入的夜报。
