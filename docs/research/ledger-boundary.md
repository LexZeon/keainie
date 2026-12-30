# 重开注册表时分清值里的树和整笔树（B137⑤）

Server 2025 的 [regshare 答卷](../../tools/nt-answers/regshare/windows-2025.tsv)中 child_reads 答 11，child_writes 答 0 0 22。
程序写完的设置，另一份打开要能读到。[ADR 0318](../adr/0318-one-registry-as-a-ledger.md)第 4、6 条规定压短和断账恢复。
下面只检查底座自己的账本。Windows 的答卷没有规定 Mac 文件损坏时如何恢复。

## 位置指到普通值里

在 33bf5a531 上先加[临时账本题](../../base/crates/host/src/hive/tests/boundary.rs)。本账的 Vendor 下 v 是 keep。
另一份注册表在同一位置写的是 foreign。把后一份导成树，包成一笔，整个存进本账的二进制值 data。
把首页指向树的那个字改到 data 里的这笔。长度、根和校验全都正确。
[上次的检查](ledger-start-tail.md)能认出初验后才指进已验尾账的位置。这里试的是初验时就指错，以及后来指到新增的数据里。

修前两架构都读到 foreign，原来的 data 也不在这棵树里。另在它后面写一个大值，要求共享压短，结果压短成功，原账被追加。
下列输出分别为读值、共享压短的「报错、文件没变」和首轮总数。七项失败中六项涉及错位，一项是旧记录的长度坏掉后仍采用后面的树。计时通过。

~~~text
  left: Ok([102, 111, 114, 101, 105, 103, 110])
 right: Ok([107, 101, 101, 112])
  left: (false, false)
 right: (true, true)
test result: FAILED. 1 passed; 7 failed; 0 ignored
~~~

## 认出记录的起点

据 [ADR 0391](../adr/0391-ledger-start.md)，[宿主](../../base/crates/host/src/hive.rs)按 Apple pread(2) 每次最多读 64 KiB，
从账头沿各条长度找起点。大值超过块尾时直接跳到下一条。长度字段不足四字节时从该字段重新读。
[NT 读长度](../../base/crates/nt/src/registry/ledger.rs)和核账用同一个下限，只有头的八字节和更短的都不能用来跳。
树在首笔或紧跟初验段时不多读。共享追加时只跨过初验后新加的记录。

- 独占时从头按整笔重找。测了前面没有树、前面已有树、树里的值又含树。同次开机恢复到 two，换开机号后找回后来写完、首页没记到的 later。
  核对 keep、完整二进制值、修完的树位置、续写和再开。正常修复没另留坏账。
- 共享初验拒接，初验后指到新追加的大值也不能接入。共享压短拒绝后原件逐字节相同，位置复原可以重试。
- 把第一棵树的长度改成 0、1、8 和 4294967295。走不到第二棵完整树，也无法逐笔恢复到那里，停止开账，原件逐字节不动。
  恢复原长后可以读回。代价是旧长度坏时有些原能打开的账本要先修复。只改旧树正文，后面的好树仍能用。
- [ADR 0369](../adr/0369-registry-create-security.md) 的建键和描述符各有一个长度。让建键开始于 64 KiB 边界前 0～4 字节，
  共享压短后核对键和旧值。初验过旧账的读者和新读者都读得到。

## 代价

用上面测试的 cost，test 配置未开优化，关增量和调试信息。重复写同一个值，再共享压短。
一个进程内独立打开，五轮各重开 40 次，列每轮平均微秒的中位数。先跑旧版再跑定稿，未排除机器负载差异。

| 树前的写入 | 树起点（字节） | aarch64 改前 → 改后 | x86_64 改前 → 改后 |
| --- | ---: | ---: | ---: |
| 1 × 1 MiB | 1048818 | 1032 → 1201 | 1427 → 1467 |
| 2048 × 4 字节 | 182429 | 82 → 131 | 106 → 150 |

小笔多时要逐条看长度。上表只量热账重开，不代表应用启动。普通查值和写入不走这次扫描。
若多个长度和树位置同时错得恰好对上，仍可能误认。没有防住核对后换件、已经读过的旧账改写和在用的首页被截短。

## 回归和外验

两种架构各跑 hive::tests::、calls::keys::tests::、reboot::tests::，单线程，略过 400 线程题和手动题。
通知失败题单给一个尚未建立的 KEAINIE_BASE_HOME。NT 跑 registry:: 和 reboot::。新题另外包含手动计时，和宿主合跑的九题重叠。

~~~text
aarch64 新题 test result: ok. 10 passed; 0 failed; 0 ignored
x86_64  新题 test result: ok. 10 passed; 0 failed; 0 ignored
aarch64 宿主 test result: ok. 210 passed; 0 failed; 11 ignored
x86_64  宿主 test result: ok. 211 passed; 0 failed; 12 ignored
独立家各     test result: ok. 1 passed; 0 failed; 0 ignored
NT 各        test result: ok. 87 passed; 0 failed; 0 ignored
~~~

只验一个进程多份打开，没有模拟真实断电、盘满、不同版本同时运行。
沙盒外在有 rt、timeout、两套 MinGW-w64 和空 target-cx 的独立 Mac 验收树根跑。
借用[重开脚本](ledger-snapshot.md)，换成这次的故障题和计时。两种位数分别验顺序重开、[父子共用大值](ledger-shared-tree.md)
和 regshare 两卷各 48 行。组合命令未整段执行。

~~~sh
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/ledger-snapshot.md |
    sed '1d;$d;s/hive::tests::snapshot:: hive::tests::cost_of_reopening_a_tree/hive::tests::boundary::/;s/snapshot\.XXXXXXXX/boundary060.XXXXXXXX/' | bash
~~~
