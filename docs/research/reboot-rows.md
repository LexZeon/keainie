# 续装追加盘符时前行改指（B137⑯，2026-12-29）

Server 2025 的 [64 位](../../tools/nt-answers/reboot.windows-2025.txt)和 [32 位](../../tools/nt-answers/small32/reboot.windows-2025.txt)答卷中，
「删」没有目标名，「改名，准盖掉」的目标前有感叹号，「接着登记四回」保留前几对名字。两卷第 86 行的系统目录不同，本题不用那一行。
[gap](gap.md) 的 reboot.c 两卷都没跑，约差 48 行是按底估算。本次不改分。
什么时候重开环境、盘符怎样对应 Mac 目录、哪一笔要跳过，按 [ADR 0321](../adr/0321-restart-when-nothing-is-running.md) 第 3、4、8 条和 [0370](../adr/0370-reboot-root.md)。

## 末行写对了也会删错

[原有检查](reboot-drive-write.md)会确认写回的盘符能单独成行，[换件检查](reboot-records.md)还认文件号和状态改变时间。
但自己追加也会改时间。写完 Z 行到重新取时间之间，Y 行若被改写，读回时就会认下新的 Y 行。

在 5263de5d4 上先放[临时盘测试](../../base/crates/host/src/reboot/tests/rows.rs)。登记删 C 盘的 last，再同时追加 Y 盘的删除或覆盖和 Z 盘的删除。
Y 原指甲。刚写完 Z 行时另开同一文件，按 Apple pwrite(2)、ftruncate(2)、futimens(2) 把 Y 改成另一个真实目录乙的完整身份行，恢复修改时间。
关闭后让 Y 指乙，重开账本，撤掉登记后再停一次，接手时乙的 doc 被删或被邻件覆盖。以下两种架构结果相同。

~~~text
登记=Ok(()) 通知=true 乙={"temp": "邻件"} 末={}
登记=Ok(()) 通知=true 乙={"doc": "邻件"} 末={}
test result: FAILED. 1 passed; 3 failed
~~~

第一版拒绝新登记后，两种架构的删除、覆盖和恢复重试通过。另加的交错题原来把没写过的 W 当成已写，改为重复对方实际追加的行。
再把 Y 的请求放进旧单，分别保留在注册表和取走后留下的进度本。aarch64 两题都复现了另一个问题。新登记已经失败，旧请求仍在乙删了 doc。

~~~text
  left: {}
 right: {"doc": "用户"}
test result: FAILED. 4 passed; 2 failed; 1 ignored
~~~

## 怎样保护两张单

- [登记时](../../base/crates/host/src/reboot/record.rs)照 Apple write(2)、lseek(2)，用同一把追加句柄的位置认本行的结尾。另一把句柄按原文件从头读，核对原先的每个字节、本行位置和换行。别人插在前后的完整盘符行可以留下。即使别处碰巧也有同一行，本行接在半行后仍算失败。都对才更新内存里的表和时间。
- 已认过的行变了，拒绝新登记，沿用 REGISTRY_IO_FAILED。放开登记锁后才报错，没改值就不通知。原表复原，同一登记者能重试。
- [接手与登记](../../base/crates/host/src/reboot.rs)共用按盘核对的办法。如果同一个文件仍是一张完整的盘符表，而原先记过的盘如今只认得另一处，就在末尾补一行盘符和换行。旧单和进度本都会跳过这个盘，其他盘照常。版本或混写记号丢了则补问号，按 [0376](../adr/0376-reboot-root.md) 整单留底。补记前后按打开的句柄核对全文、名字和链接数，保留改过的行。
- 交错追加 8 组含相同行、前后残行和陌生正文。变动 10 组含两盘对调、抹掉冲突的一行、原来只有盘符、版本和混写记号丢失。另测旧登记值、已取单、恢复后重试和实际文件内容。重开查原值、进度本及盘符表收尾。

## 复测

只查工作目录所在卷，单测试线程。base-host 选 reboot::、hive::tests:: 和 calls::keys::tests::，略过 400 线程题。
独立家通知题单跑。base-nt 选 reboot::、file::tests::、share::、registry::。另将本题 7 项和计时一起重复三轮，和前面有重叠。
两工作区格式、两架构全目标 Clippy 禁警告通过。初编和测试时 xcrun 提示取不到 DARWIN_USER_TEMP_DIR。

~~~text
登记=Err(Status(3221225805)) 通知=false 乙={"doc": "用户", "temp": "邻件"} 末={"next": "追加"}
底座：重启以后要换的文件没换成（C0000022）：删 \??\Y:\doc
aarch64 宿主  test result: ok. 285 passed; 0 failed; 16 ignored
x86_64  宿主  test result: ok. 288 passed; 0 failed; 17 ignored
两架构各 NT    test result: ok. 188 passed; 0 failed; 8 ignored
各自独立家     test result: ok. 1 passed; 0 failed; 0 ignored
各自专项每轮   test result: ok. 8 passed; 0 failed; 0 ignored
~~~

### 正常登记的代价

未优化构建，每轮九次，各用新的临时盘和内存注册表。每次把 1 或 16 个盘符指到临时目录，一次登记每盘一笔删除。
只计登记调用，含首次写表、读回、等待落盘。修前一轮，修后三轮，表中每个数是该轮中位微秒。两批都有文件系统等待，没量真实安装时间。

| 架构 | 盘符数 | 修前 | 修后三轮 | 修后三轮中位 |
|---|---:|---:|---|---:|
| aarch64 | 1 | 613 | 965、692、579 | 692 |
| aarch64 | 16 | 1569 | 1893、1641、1622 | 1641 |
| x86_64 | 1 | 767 | 655、985、707 | 707 |
| x86_64 | 16 | 1966 | 1702、1884、1772 | 1772 |

### 还没验的

本轮用同一进程的多个文件句柄和预定停点。未验真实并发写、盘满、断电、外盘重挂和新旧程序混用。
初读前已被改成有效表、末次核对后又改、补短行前断电或补记失败，仍可能让旧请求用错盘。表尾残缺、另有硬链接、名字换件或内容陌生时不补记。
受影响的盘上，原本正常的待办也可能跳过，需要重新登记。已经发出的文件操作不能撤回。

### 沙盒外复跑

在带 rt、离线依赖、timeout 和两套 MinGW-w64 的独立 Mac 验收树根运行。沿用[盘根换位验收](reboot-root.md#沙盒外复测)，换成上面的专项测试，另跑 NT 回归。
用 [restart.c](../../tools/milestones/install/restart.c) 的 place 和 which 先后开不同进程，旧目录换走后两份 temp 都应保留，重登记才改名。只用临时家，不请求系统重启。
普通构建会查系统卷，这里不运行客体。命令覆盖分次启动，并发改表仍须另验。

~~~bash
set -eo pipefail
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/reboot-root.md |
    sed '1d;$d;s/root013/rows072/;s/reboot:: hive::tests:: files::moves:: rename_rechecks_ link_rechecks_ --skip one_of_many_goes_on_with_what_was_left/reboot::tests::rows:: --include-ignored --nocapture/;s/probe() { "/probe() { timeout 45 "/' |
    bash
~~~
