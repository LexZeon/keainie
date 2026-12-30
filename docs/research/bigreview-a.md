# 复查 c 线的文件、注册表、安装、服务、网络和网页控件

2026-12-28，B137、B175。依据仓库里的微软和 Apple 公开文档出处、Server 2025 答卷和底座已有的存盘约定。
重点查误删或损坏文件、断电坏账、隐私、崩溃或死锁、行为依据。按任务名取 30 个提交，合批只看相关部分，侧重写入、撤单、清理和回调。
这里记录的是从这些改动追到的路径，有些问题在本轮提交之前已经存在。

## 看过哪些

`git log 5f013922..4307dfc5e --format='%h %s' --grep='-c-' --grep='night \(webmore\|files\|installs\|services\|net\)$'`。
数字为 self-c 后缀，015 是 re-self-c-015。keys 是键盘，没计入。

| 任务、提交 | 复查位置 | 核对的依据和边界 |
|---|---|---|
| webmore 1b2444ed0、re-salvage-c-1 c09264e0c | WebKit 下载、Windows 保存、拖放凭据、改名、续装中断 | [WKDownload 与取消](web-download.md)、[WebView2 接口](webmore.md)、dragreal、reboot.c。动了 Mac 下载和续装 |
| files 65f90a84b、re-salvage-c-3 761465f86、salvage-c-4 541cdb78c | 数据流、隐藏和只读属性、卷及链接、短答、共享删除、目录通知、父键视图 | [文件题](file-edges.md)、第三批、第四批。没审面板、通用等待和内存计时 |
| net 64bdf2e2c、020 0df0c88b4 | 0601～0605 的接收、地址、DNS、Cookie 和响应结束，管道可写余量 | [net、adapters 答卷及协议出处](net.md)、[管道](pipe-quota.md)。未接外网、未动代理 |
| services 1c770c5f8、009 9704cc788 | 0606、0607、0610 的依赖排序、恢复命令、任务 XML 存取及启停 | [服务](services.md)、[同名写](task-store.md)。没启动服务和计划任务 |
| installs a0e5b367e、004 3bbc72714、008 bb08c2363、012 d8d8fc3c4 | 安装测试、0608 选范围、0609 条件移除、0611 快捷方式属性读写 | [安装范围](msi-dual.md)、[Component 表](msi-transitive.md)、[属性存储](link-properties.md)。区分真机原卷与脚本推算 |
| 001 d4fa75711、003 71c891c30、019 c244e48c0、021 db8cdecff | 短写、带描述符建键、公布位置、原账和副本换件 | [0318](../adr/0318-one-registry-as-a-ledger.md)、[账尾](ledger-published-end.md)、[换账](ledger-replace.md)。补第二棵树 |
| 002 e7d39b954、005 8ce5bfc81、010 79e7d5f38、016 e9b5ba42f、017 61d91ee02 | 名字筛选、恢复旧稿、新建、EOF、改名 | [目录筛选](listing-once.md)、[创建](create-small.md)、[空间](eof-space.md)、[无占位改名](unheld-move.md) |
| 006 a6322e786、014 aa8c839ab、018 da3ba8c1a、022 e30e16836 | 分视图、补值判断、值大小、最长子键和类名 | wowmark、[视图](key-view.md)、[最长项](child-max.md)。核对短缓冲和增删后长度 |
| 007 dd2552ab1、011 663034666、013 d47859cc9、015 0033a755b | 续装停点、留底、盘根身份、登记丢行 | [0321](../adr/0321-restart-when-nothing-is-running.md)、[0376](../adr/0376-reboot-root.md)、[盘符写入](reboot-drive-write.md)。补登记和接手两边 |

## 改了哪些

[64 位](../../tools/nt-answers/reboot.windows-2025.txt)与 [32 位](../../tools/nt-answers/small32/reboot.windows-2025.txt)的「接着登记四回」只证明追加格式。
断后次序按 ADR 0321，盘根按 0370、0376。每题只在自己的临时目录跑。表中列修前输出摘录和修后检查，未实际断电。

| 可重现的题 | 修前 | 修后 |
|---|---|---|
| `append_after_copy_runs_prefix_once` 抄完删除旧版、换新版两步后停，接着登记第三步 | `left: {}`，旧单重做又删了新版 | 没写过进度且登记值完整追加时，只撤旧抄本。子进程留单，下次开门整单做一次，留下 app 新版 |
| `missing_rows_in_pending_list`、`missing_rows_after_taken`、`missing_rows_after_table_loss` 把 Y 行或整表拿掉，换盘再登记 | `left: {}`，新盘的 doc 和 other 都没了 | 先查旧单和进度本各自的盘，缺行留底，保留新旧两边。另用 `missing_rows_in_same_process` 检查同进程等长换行后拒绝续写 |
| `occupied_draft_keeps_other_files` 给 reboot.new 放原件，.2 放链接 | `left: None`，按草稿名删原件 | Apple open(2) 独占新建，遇占用另取空名，两个原名都在 |
| `private_reboot_records` 查进度本、盘符表、留底的组及其他人权限 | `left: 36`，十进制 36 即 044 | 新建用 0600，三份均无组及其他人权限。没有证据表明他人读过，没改旧文件权限 |
| `pending_until_synced_book`、`pending_until_synced_aside` 对首次发布和复用的目录模拟 EIO | `left: None`，登记提前消失 | 记录和目录先同步，留底再核原文。两次失败均保留登记，恢复后再撤 |
| `stop_at_unsynced_move` 改名后和接手时连续让目录同步失败 | `left: None`，应报 `Some(5)` | 第一件停住，目录仍能定位时补同步。接手不再挪走同名新稿，成功后再做下一件 |
| `rewritten_progress_stays`、`rewritten_marks_stay` 等长改写后恢复修改时间 | 两题均 `left: (false, None, false)`，改过的记录和 doc 都丢了 | 依 Apple stat(2) 增核状态改变时间和长度。两份记录各试五个停点，停止并留下改稿，放回原件能接手 |
| `same_boot_tree_beyond_published_end` 树头指向已公布位置之后的整棵树 | `left: Ok(65536)`，读到了没公布的值 | 同次开机只读到首树，续写后重开也读不到越界值。另模拟换次开机，按原规则核到整笔末尾 |
| `replacedDuringCancel` 取消回报前换稿或原地等长改写，`linkedDownload` 放入双名文件 | `失败 355 [[NSData dataWithContentsOfURL:file] isEqual:other]`，另有等长改写丢稿、硬链接正文被交付 | 取消前打开，留句柄到完成。依 Apple openat、fstatat、link 核对本人、单名普通文件及变化，再交付或清理。换入的稿子和两个链接都在，未回传正文 |

题在 [recovery.rs](../../base/crates/host/src/reboot/tests/recovery.rs)、[hive.rs](../../base/crates/host/src/hive.rs)、[webview-state.m](../../base/tests/webview-state.m)。
另在第一版核账改动上补 `same_boot_first_tree_at_zero_end`，手动把首页账尾清零，读 v 得 `left: Err(Status(3221225524))`。
这是本轮改动带来的退步。独占压短在换账前已经写好首树，共享压短只接在非空账后。零账尾和整树同时出现仍按旧办法从树恢复。

## 放心哪些

| 范围 | 本轮可以确认 | 还不能下结论 |
|---|---|---|
| 文件、拖放、管道 | 两架构跑过旧稿另存、长名字、占位和链接换件、拖入后改写、属性记录坏掉、卷名回调撤共享、xgone 同进程模拟交接、通知换流和管道余量。换流丢事件时等待者能醒 | 最后一次核对到改名或删除之间仍有间隔。真跨进程占用和通知、网络卷、跨进程管道没测 |
| 注册表、续装 | 两架构跑过登记通知、WOW 父键视图、键和值的长度、带描述符建键中断、账尾、短写、换账和续装停点。写登记前已放开进程锁 | 目录同步失败用单测返回 EIO，没试物理掉电、真满盘和多进程抢占。原盘或父目录失踪时无法补同步。状态时间精度取决于卷 |
| MSI、快捷方式 | 抽查 0608、0609 的作用范围与条件，未安装或已停用的组件不进新增移除分支。0611 检查块长、读回字节和短写。keep、linkprops 两个位数编过 | 未执行 MSI 和快捷方式。共享组件、局部修复、取消回滚、第三方包及属性真机输出待验 |
| 服务、任务 | 静查依赖环、服务等待、删除后重建、任务写入锁及 XML 快照。0610 在锁外交 COM 解析，写回前复核。服务函数题与 taskrace 两个位数编过 | 未实跑服务、COM 并发、任务跨进程。四次重试是本地冲突处理，不能当成 Windows 的精确错误答卷 |
| 网络 | 跑过 NT 套接字和适配器题。抽查 localhost、NO_WIRE_QUERY、跳转重选 Cookie、压缩响应中止。内存响应题两个位数编过 | 未接系统解析器、回环服务器、真实网卡和代理。压缩、跳转、超时及断开重试仍需实跑 |
| 网页 | 两架构跑过 ObjC 下载和拖放替身，另跑脚本替身和 108 槽次序检查。32、64 位探针和两套 DLL 编过 | 未跑真实 WebKit。首次打开前被换成同一用户的单名文件无法区分，包括取消时还没有稿、回报前才建稿。取消期间变化的临时文件可能留下。未验新增接口的独立 SDK 布局 |

未找到可确认必须撤下的 Windows 行为。缺失或重名的 GetHeader 等仍答未实现。沿用[真机题单](questions-for-windows.md)里的 webmore、net、services、self-c-008、009、012、020，不把本地推算写成 Windows 答案。
本轮未新增补丁、ADR 或待办编号。交接测试原有 `BACKLOG.md 同一编号有多条记录`，B137、B139、B140 各合成一行，核对旧链接分别保留 39、17、2 个。

## 复测

首次 x86_64 基线编译通过。跳过 400 线程、字体、两项忙循环和手动计时。通知单独跑，两个键集成测试各架构分别通过 1 和 12 项。
宿主最终组合输出摘录为 x86_64 `208 passed; 0 failed; 5 ignored`、aarch64 `207 passed; 0 failed; 4 ignored`，两边单跑通知各 `1 passed; 0 failed`。
新增的 12 项续装和 2 项账本测试单独重跑，两架构各 `14 passed; 0 failed`。两种架构的 NT 各 `170 passed; 0 failed; 3 ignored`。网页和拖放替身输出摘录如下。

~~~text
下载换目录、取消重入、关闭、迟到通知、空文件、满队列和 32 MiB 边界通过
承诺回报：接齐、首件失败、回报不足、登记拒绝各收尾一次
脚本替身通过，字符串、JSON、宿主方法、定位拒绝、通知拒绝
原表 108，已接 35，本轮第一档 24，第二档 31，第三档 18
~~~

以下在有 rt、配套 wine 构建树、现成工具链和空 target-cx 的验收副本根目录用 bash。先离线重跑新增题，再执行沙盒外的 PE、服务、回环和真实网页组。
只在验收副本运行，后半段未在本轮执行。真实掉电、真实下载和 Windows 答卷另验。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/bigreview.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
export CLANG_MODULE_CACHE_PATH="$work/modules"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_TEST_LOCAL_VOLUME
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
        --test-threads=1 reboot::tests::recovery:: same_boot_tree_beyond_published_end same_boot_first_tree_at_zero_end)
    clang -target "$arch-apple-darwin" -mmacosx-version-min=15.0 -fobjc-arc -fblocks -Wall -Werror \
        -framework WebKit -framework AppKit -framework Foundation base/tests/webview-state.m -o "$work/state"
    "$work/state"
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
(cd base && cargo test --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --test file_identity --test symlinks -- files_edges_ --test-threads=1)
bash base/tests/installs.sh
for mode in --dual --conditions --process; do bash base/tests/installs.sh "$mode"; done
bash base/tests/services.sh
bash base/tests/services.sh --process
python3 -I base/tests/net-loop.py --loop
python3 -I base/tests/webview.py --real
~~~
