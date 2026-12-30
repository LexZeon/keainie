# 续装记好进度再改稿（B137⑯，2026-12-29）

[微软 MoveFileExW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw)规定延后操作按登记顺序执行。
Server 2025 的 [64 位](../../tools/nt-answers/reboot.windows-2025.txt)和 [32 位](../../tools/nt-answers/small32/reboot.windows-2025.txt)答卷里，删的目标为空，允许覆盖的目标前有感叹号。
答卷只问到登记。底座怎样在环境重开时接手、怎样保住 Mac 上的改稿，按 [ADR 0321 第 3、4 条](../adr/0321-restart-when-nothing-is-running.md)验。

## 原来会动哪一份

[打开源件后认文件号和建立时间](reboot-source.md)，能认出同名换件。[写完进度后逐字节核对](reboot-writing.md)，能看出进度本被改。
但文件原地改写仍是原来的号和建立时间。目标更晚才查，写进度时存到目标名下的新稿会被直接盖掉。

[宿主题](../../base/crates/host/src/reboot/tests/edits.rs)在第一件记好后改稿。一遍直接继续，一遍在该处停下，改稿后从盘上重开注册表和进度本。
第一件分别是删除 temp、拿 temp 盖 app，第二件都删 last。以改稿后的整个临时 C 盘为准，只扣掉 last，再重开核对登记和进度都收好。
修前在 2ef3d28f4 上加四题，两个架构各错 24/24。下列是重开时的输出摘录。

~~~text
temp Rewrite 接手=true 应留 {"app": "旧版", "temp": "用户"} 实得 {"app": "旧版"}
temp Rewrite 接手=true 应留 {"app": "旧版", "temp": "用户"} 实得 {"app": "用户"}
app Rewrite 接手=true 应留 {"app": "用户", "temp": "新版"} 实得 {"app": "新版"}
app Create 接手=true 应留 {"app": "用户", "temp": "新版"} 实得 {"app": "新版"}
~~~

## 记住两头

- [宿主](../../base/crates/host/src/reboot.rs)依 Apple stat(2)、fstatat(2)、fstat(2)、futimens(2)，记进度前看源件和目标的设备号、文件号、建立时间、长度、状态改变时间、修改时间和模式。目标末段原来空着也记。两端各记父目录身份，防止换目录后同名硬链接仍对得上。旁边另存文件会改目录时间，不拿它判断。
- [进度](../../base/crates/nt/src/reboot.rs)仍是每笔 40 字节。第二个字以往用 0 和 1 表示有没有源件。新记录有源件且两端能核对时用最高位作记号，低 63 位用原校验算法算上述状态，整笔校验照旧。旧本接手仍认源件身份，从这次找到文件起再查两头。新旧笔可以相接，原来只写半条的仍从这一条开头接写。登记值、盘符表和开头都没改。
- 接手已有新记号时先和盘上那笔比。动文件以前再从打开的源句柄读状态，改名等源件落盘后再查目标。对不上就放过这一件，后面的照办。无需读取程序文件或用户文稿的正文。
- 改动只保护为这一件查名以后到末次复核期间。登记后尚未开始做、末次核对到真正动手、状态时间粒度粗或校验碰巧相同都可能漏掉。映射写入见下一节。只改权限也可能跳过，要重新登记。旧版接手新版仍只认原先的身份，旧记录没有此前两端的状态可追认。

## 临时盘复测

等长组用 pwrite 改两个汉字，再恢复修改时间。另测通过硬链接改、截成空文件，目标换号、由无变有、由有变无。
补测六组换父目录，含两个目录预先放好同名硬链接、目标原来空着。另测停两次再登记、同目录添邻件、在旧笔后续新笔。
NT 逐字节截短和改坏混合进度，另验旧读法的各字段位置、整笔校验以及校验对但记号不认识的记录。

宿主合测 `reboot:: hive::tests:: calls::keys::tests::`，跳过会起 400 条线程的 `one_of_many_goes_on_with_what_was_left`。独立家通知题另跑，最初误用同一个路径建日志和目录，报 `File exists`，分开后通过。
NT 合测 `reboot:: file::tests:: share:: registry::`。测试只查本卷，单测试线程。各块有重叠，新题三轮每轮都含手动计时，其他手动计时略过。

~~~text
aarch64 宿主  test result: ok. 191 passed; 0 failed; 10 ignored; 0 measured; 1264 filtered out; finished in 16.57s
x86_64  宿主  test result: ok. 194 passed; 0 failed; 11 ignored; 0 measured; 1378 filtered out; finished in 17.89s
aarch64 NT    test result: ok. 108 passed; 0 failed; 0 ignored; 0 measured; 1149 filtered out; finished in 1.67s
x86_64  NT    test result: ok. 108 passed; 0 failed; 0 ignored; 0 measured; 1149 filtered out; finished in 2.60s
两边通知各 1 passed; 0 failed
两边新题各三轮 8 passed; 0 failed
app 共 6 组，错 0 组
app 共 6 组，错 0 组
temp 共 6 组，错 0 组
temp 共 6 组，错 0 组
~~~

### 正常更新的代价

`cost_of_changes` 逐轮新建临时盘，覆盖和删除各 32 件。计抄单、写进度、等待落盘、换件、清理，不计造文件和验正文。未优化测试构建，修前修后各三轮，每轮七次取中位，单位微秒。

| 架构 | 修前三轮 | 修后三轮 | 三轮中位 |
|---|---|---|---|
| aarch64 | 77026、84928、55875 | 88688、64228、80288 | 77026 → 80288 |
| x86_64 | 81085、94703、91402 | 96580、95486、92109 | 91402 → 95486 |

多查了父目录，改名也多找一次目标。两边分别多 4.2%、4.5%，各轮范围有交叠。没有测实际软件安装时间。

## 经共享映射改的稿（2026-12-30）

Apple mmap(2)：共享映射改过一字节，撤掉映射以前长度、修改时间、状态改变时间都不变，另一柄 fsync 也不会让它们变（实测）。上面只比状态，这种改稿看不出。
[映射题](../../base/crates/host/src/reboot/tests/mapped.rs)先建映射，第一件记好进度才改一个字节，不刷回。删、改名、盖的两头各 8 组（四种长度，当次和接手），修前 32 组全错：该留的稿删掉或盖掉了。

现在本地一兆以内的文件连正文的校验一起记，动手前再比一遍，界限和覆盖、打印那边同一个（[mapped-blocks](mapped-blocks.md)）。32 组全对。超过一兆的、云端还没下载的仍只比状态。
以前版本写到一半的进度只有状态，接手时照旧认。

代价（未优化的测试构建，微秒，各三轮，每轮九次或七次取中位）：

| 换的是什么 | 修前 | 修后 |
|---|---|---|
| 覆盖 8 对，各 16 字节 | 10908、11153、11714 | 18441、14649、13184 |
| 覆盖 8 对，各 64 KiB | 11767、11268、17969 | 26961、30823、25808 |
| 覆盖和删除各 32 件 | 58915、61522、61433 | 120090、72715、65523 |

只有装过东西、说好重启再换的那次开门才走到这里，平常开程序不经过。

## 沙盒外复跑

在备有 rt、timeout 和两套 MinGW-w64 的独立 Mac 验收树根，使用空的 target-cx。沿用[进度本验收](reboot-writing.md#沙盒外复跑)的临时环境，换成本文的故障题，再用 [restart.c](../../tools/milestones/install/restart.c) 按两种位数各登记 48 组，分别重开两次查文件和登记项。
只用 list 和 check，不请求系统重启。普通构建会探测系统卷，客体留沙盒外。这里只用同进程重开模拟中断，未验真实断电、外盘、跨进程同时写和新旧二进制混用。

~~~sh
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/reboot-writing.md | sed '1d;$d;s/reboot::tests::writing::/reboot::tests::edits::/;s/reboot050/reboot057/' | bash
~~~
