# 程序建的注册表链接遇到新版同名默认键（B137⑤）

Server 2025 的 [reglink.c](../../tools/nt-answers/reglink.c) 有[64 位](../../tools/nt-answers/reglink/windows-2025.tsv)和[32 位](../../tools/nt-answers/small32/reglink.windows-2025.txt)两卷，各 46 行，cmp 相同。
普通打开跟到目标，指定打开链接本身才拿到链接。仅在普通键写同名 REG_LINK 值不会把它变成链接。
清掉目标后也能开链接本身。[NtOpenKeyEx/link_without_target](../../tools/nt-answers/windows/windows-2025.tsv) 同样答 C0000034。

~~~text
Link/follow	00000000 \real
Link/itself	00000000 \link
Link/other_value	c0000022
Link/on_plain_open	00000000 \plain
Link/unset_open	c0000034 -
Link/unset_itself	00000000 \link
~~~

## 写到哪一把

[上次](ledger-link-seed.md)查的是程序原来写普通键，新版种子却给了链接。这次相反。旧程序在 Alias 建链接指向 Dest，Dest 的 Choice 是 9。
另建一条指向同一目标的链接后删掉。新版种子才在这两处各放普通键，给 Choice 默认值 3。
在 529790d7e 上，逐笔回放和接改动树都把 Alias 当成普通键，顺着它写 Late，真正的 Dest 收不到。原来已删掉的链接又把同名默认键删掉了。

修前[内存](../../base/crates/nt/src/registry/ledger/tests/created_link.rs)和[实盘](../../base/crates/host/src/hive/tests/created_link.rs)在两种架构各得到下列结果。
内存含一项手动计时。末行是 [64 位客体](../../base/tests/ledger-created-link.c)输出，退出 1 后脚本停止，未跑修前 32 位。
每对数是状态和值。itself 是直接在链接上写普通值的结果。

~~~text
test result: FAILED. 1 passed; 6 failed
test result: FAILED. 0 passed; 4 failed
  left: Ok([3])
 right: Ok([9])
alias=0/3 removed=2/0 itself=0 target=2/0
~~~

## 换种子

按 [ADR 0318 第 4 条](../adr/0318-one-registry-as-a-ledger.md) 和 [regshare.c 的 made、rename、gone](../../tools/nt-answers/regshare/windows-2025.tsv)。
换运行时如何合并默认设置由底座决定。

- [读尾账](../../base/crates/nt/src/registry/ledger.rs)时看建键的链接位。新建和改名都能[暂借新版的名字](../../base/crates/nt/src/registry.rs)。旧程序又删掉或改走，原名还给默认键。和普通键一样，遇到借名，先独占压短才交给新程序。草稿截短时拒绝接入，保留原账，重试能读到 9。
- 回放完还占名时，保留整把链接。已压短的[改动树](../../base/crates/nt/src/registry/tree.rs)也按链接位认，旧树当时没有同名种子键，可能没有整把替换的标记。链接不接收普通键里的值和子键，空链接也不借用同名链接的目标。易失链接仍随会话结束。
- 首版两架构各过 7 项内存和 4 项实盘。再加三题，aarch64 内存得到 `9 passed; 1 failed`。第一版删过默认值，第二版没有这条路径，程序新建链接，第三版默认键回来。先前的删除让这把键看起来已经改过，回放不肯让出名字。现在常驻链接和易失链接一样单独保留，普通键沿用原来的合并条件。

## 实测

定稿两架构各两轮，内存含计时各 `10 passed; 0 failed`，实盘各 `4 passed; 0 failed`。
另查改名移入、移出、嵌套、普通值写入被拒、重复建链接、带描述符建键、改指、清空目标、易失链接到期。
实盘分别用短尾账、换种子前压短和换种子后压短。另一份打开先在 Dest 等通知，顺着 Alias 写入后能收到，原句柄也读到新值。
再开两次，删除链接，重开仍能读到 Dest 里的值。

未优化的 test 配置，单线程，先建 64 条链接，分别用没有重名和 64 处重名的种子回放、压短，计两步合计耗时。
表中是 15 次的中位微秒，不含建种子和落盘。重名时原来跳过了建链接，修后该批 aarch64 多 175 微秒，x86_64 多 312 微秒。没测应用启动。

| 架构 | 重名数 | 修前 | 修后 | 复跑 |
| --- | ---: | ---: | ---: | ---: |
| aarch64 | 0 | 631 | 590 | 615 |
| aarch64 | 64 | 727 | 902 | 932 |
| x86_64 | 0 | 1035 | 956 | 993 |
| x86_64 | 64 | 1176 | 1488 | 1507 |

两种位数各启动五次，再按下方命令复跑了一轮。每轮先初始化，写入链接，补默认项，再开三次。
顺着原链接读到 9，已经空出的名字读到 3。给链接本身写普通值答 5，顺着链接写 Late 后目标读到 7。新版种子文件在这三次启动前后 cmp 相同。
两边输出相同，摘录一份及 reglink 两卷得分。

~~~text
压短前 0 1668
alias=0/9 removed=0/3 itself=5 target=0/7
升级后 1 1497
alias=0/9 removed=0/3 itself=5 target=0/7
alias=0/9 removed=0/3 itself=5 target=0/7
独占树 1 1029 1471
reglink.c	46	46
reglink.c	46	46
~~~

根和底座格式、两架构全目标 Clippy 禁警告通过。编译工具提示取不到 DARWIN_USER_TEMP_DIR。
NT 选 registry、system_keys、seed、registrar、reboot，宿主选 hive、runtime_registry、calls::keys、reboot。
略过启动目录外程序的两题、400 线程题和其他手动计时。实库登记各有 `files: 409, scripts: 545, failed: 0`。
新题除计时外已计入下表。

| 架构 | NT | 宿主 | key_views | key_watches | 独立家通知 | 实库登记 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| aarch64 | 195 | 302 | 1 | 15 | 1 | 2 |
| x86_64 | 195 | 305 | 1 | 15 | 1 | 2 |

## 范围和复跑

这次只认账上确有链接身份的键。普通键写同名 REG_LINK 值，仍保留普通键的行为。只有目标值、缺少键种类的旧账，无法反推是不是链接。
旧版已把值写到别处或压掉了链接身份，不能自动复原。未验证整机断电、盘满、在用时换包和新旧版并用。

实盘共享用同一进程内两次独立打开。客体先后启动，只替换临时家里的种子，未做真实换包。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，跨进程留在外面复跑。
以下在已备好 rt、timeout、Python 3、两套 MinGW-w64 和离线依赖的独立 Apple 芯片 Mac 树根运行。
借用[普通建键题](ledger-create-seed.md)的脚本，换成这次的测试模块、客体源文件和默认键名。每个位数各用新家。

~~~bash
set -euo pipefail
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/ledger-create-seed.md |
    sed '1d;$d;s/create_seed::/created_link::/;s/ledger-create-seed.c/ledger-created-link.c/;s/KEAINIESOURCETEST/KEAINIEALIASTEST/;s/created\./alias071./' |
    bash
~~~

沙盒外另跑[共享压短题](ledger-shared-tree.md)的父子大值写入和 regshare 双卷，覆盖正常跨进程读写、通知与重开。这一组不模拟换包。
