# 拖入临时稿的两条清理路径（B174）

> 以下是 70fc2c63 的原测记录。合入现树后的结果见第一批复测。

2026-12-28。[真机 dragreal](../../tools/nt-answers/dragreal/windows-2025.tsv) 的 Enter 就能取文件表。
[上轮](drop-enter.md)解决了登记太晚的问题。这次按 [ADR 0353](../adr/0353-first-hour.md) 核对登记后谁能删哪个名字。
Apple link(2)、stat(2) 给出硬链接数和文件状态改变时间。微软 [SetFileTime](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfiletime) 允许改写后恢复末次写入时间。
如何收临时副本是底座在 Mac 上的决定。

## 同样的稿子，留下的名字不同

[拖入](../../base/crates/host/src/calls/file_drop/content.rs)原来在内存里比七项，没看硬链接数、归属和创建时间。
[下次启动](../../base/crates/host/src/files/remains.rs)只认本用户名下只有一个名字的普通稿件，另比创建时间。
交出前给同一个文件取两个名字，只交第一个。旧实现正常退出时删了交付名，下次按凭据收却保留。第二个名字和内容都在，按交付名就找不回了。

现在两边都用同一组条件。八项按原次序写入 pending-1，依次为设备号、文件号、创建时间（纳秒）、长度、修改时间（秒、纳秒）、状态改变时间（秒、纳秒）。
删前也共用 fstatat(2)、unlinkat(2) 的核对，沿途有链接就不删。通知附件仍记六项，目录、打印稿、套接字仍记三项。
写不了凭据时正常退出仍可核对。没交付的目录、已有文件直接拖入的盘符、Windows 接口和运行时都没改。

逐件收稿前核过目录，收完时却只凭名字删空目录。把最后的删除动作单独提出来，先移走原目录，再在同名位置建一个空目录。
正常清理会删掉新目录，凭据清理会留下。按 Apple fstat(2)、unlinkat(2)，正常清理现在也在最后用一直开着的原目录
核对设备号、文件号和创建时间，核对通过后只删空目录。试验固定换名在最后一步之前，没有用并发碰时机。

| 定点题 | 预期和实测 |
|---|---|
| 交出前已有硬链接，或交出后才加 | 两个名字都在 |
| 改写、同名换入 | 分别读回 edited、mine |
| 未动的单名文件 | 正常放开时收走，留凭据的原主还在时不收，退出后第一次清理收走，空目录也消失 |
| 再收一次 | 留下的稿子和名字不变，第一遍已收完两批遗留凭据 |
| 三项、旧六项、七项及末尾混入字母 | 文件都在。另按原布局逐字节核对八项，完整凭据能收走未改稿 |
| 上层目录搬走再用符号链接指回去 | 八项全对也留下。分别调用正常核对和凭据清理，后者报错 |
| 同名换入空目录 | 两条路径都保留新目录。另将原目录的实际路径交给同一删除函数，能收掉原来的空目录 |

子进程跑同一份 Rust 测试，用独立家，正常释放一批，另两批跳过析构。父进程等它自行退出才清理。
没有真实强杀、掉电或 AppKit 交付。文件系统时间精度不足、最后核对到删除之间又写入或换名仍有风险。
多名、缺创建时间、归属核不准的文件可能留在环境的 Temp。

## 输出节选

中断前记录的 aarch64 硬链接反例，布尔值依次表示正常放开和原主退出后，交付名是否还在。

~~~text
  left: [false, true]
 right: [true, true]
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 771 filtered out; finished in 0.02s
~~~

续验 aarch64 空目录反例。三项依次为正常清理留下新目录、凭据清理留下新目录、能收走原空目录。只把原删除语句提成函数时失败，补核对后通过。

~~~text
  left: (false, true, true)
 right: (true, true, true)
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 774 filtered out; finished in 0.01s
test files::remains::tests::drop_cleanup_keeps_replaced_empty_directory ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 774 filtered out; finished in 0.00s
~~~

改后依次为 aarch64 和 x86_64。每边宿主含原先忽略的拖入计时和假队列 PDF 内存题，另跑 nt 剪贴板。

~~~text
test calls::file_drop::content::tests::drop_cleanup_agrees_after_exit ... ok
test files::remains::tests::drop_cleanup_does_not_follow_moved_parent ... ok
test files::remains::tests::drop_cleanup_keeps_replaced_empty_directory ... ok
test files::remains::tests::drop_ticket_needs_all_eight_fields ... ok
test result: ok. 42 passed; 0 failed; 0 ignored; 0 measured; 733 filtered out; finished in 1.83s
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 1008 filtered out; finished in 0.01s
test result: ok. 42 passed; 0 failed; 0 ignored; 0 measured; 856 filtered out; finished in 1.90s
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 1008 filtered out; finished in 0.01s
~~~

## 沙盒外复测

在有两个 Rust 目标的 Apple 芯片 Mac 上，从仓库根运行。下面只用独立目录和测试进程，不需要打开窗口。两段复测都跳过需要 [panels.mk](../../base/tests/panels.mk) 单独准备 HOME 的面板换盘题。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/drop-cleanup.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_HOME="$work/home/base" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
cd base
for arch in aarch64 x86_64; do
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- calls::file_drop:: files::remains:: print::tests:: --test-threads=1 --include-ignored --skip panel_sequence_drive_changes
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- clipboard:: --test-threads=1
done
~~~

实机另按[桌面手测](drop.md#沙盒外手测)的收件步骤，在隔离的测试环境分别验 32、64 位。用松手才生成文件的来源，先确认文件确实在本环境的 Temp/Drop-…。
对一份临时稿另加硬链接，改写第二份，第三份不动。分别验正常退出和收件测试程序被强退后重开同一环境。前两份及别名都应在，第三份应消失。
这一步加名发生在交付后。交付前已经多名的情形由上面的定点题覆盖。

## 混合批次清理（B162）

> 两线合并后，接收、预览和两种清理都核对归属和创建时间，仍按原目录句柄删文件，删空目录前另查身份。见合并复测。
> 以下实测和输出来自 `e49210e3`。合入当前树后重跑的范围见第 1 批夜报。

根据 [ADR 0353](../adr/0353-first-hour.md)、微软 [SetFileTime](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setfiletime)
和 Apple stat(2)、fstatat(2)、unlinkat(2)，等长改写后还能还原写入时间，所以另比状态改变时间。
[上一轮](drop-receipt.md)测了接收时机。这次让一批已经登记的文件各有不同的经历，比较两种清理的结果。
这是 Keainie 在 Mac 上保管临时文件的规则。没有改 Windows 的拖放协议。

### 一份记录用到退出

[接收、预览和交付](../../base/crates/host/src/calls/file_drop/content.rs)与[清理](../../base/crates/host/src/files/remains.rs)
原来各写一遍判断。合并后用 DropStamp 记设备号、文件号、创建时间、长度、修改时间和状态改变时间，三项时间都保留纳秒。
只接受单个硬链接的普通文件。预览在读的前后各查一次文件句柄，正常退出仍按打开的目录句柄查最后一段名字。
纯图片写完、登记前已被加上硬链接时，登记就拒绝，保留两处名字。原来要到交付前复查才拒绝。
正常清理与中断后按 pending-1 凭据清理都核对创建时间。格式、目录范围和原进程是否退出的判断都没改。

### 样本和结果

改实现前先加混合批次和新旧凭据两题。aarch64 连同原有定向测试得到 `test result: ok. 11 passed; 0 failed`，没有复现误删。
下表两列用两份独立目录。第一列直接调用正常退出逐件清理的函数。第二列直接读凭据，先处理目录，等文件都处理完再试一次目录。
第一次答 DirectoryNotEmpty 并保留目录凭据，第二次只撤凭据。两边都核对凭据目录已空。

| 登记时内容均为 ours | 原目录句柄 | 按凭据清理 |
|---|---|---|
| 原稿没改 | 删除 | 删除 |
| 原地改成 edited | 留 edited | 留 edited |
| 改名后在原处写入 mine | 两份都留 | 两份都留 |
| 多加一个硬链接 | 仍有两个名字 | 仍有两个名字 |
| 换为指向另存稿的符号链接 | 链接和 keep 都留 | 链接和 keep 都留 |

凭据题独立按旧格式拼出路径、零字节和六个数，核对六项都对仍留稿。再补状态改变时间的秒和纳秒，
逐字节比对新凭据。八个数每次只改一个的末位，八次都留稿，最后给全对的凭据才删除。
另用还原修改时间的等长改写题查交付和预览都拒绝。登记前增加硬链接的题用已打开的图片句柄固定次序。

### 复测

从仓库根用 bash 运行。只在临时家和临时目录内写样本，用完清掉。默认跳过使用模拟进程号的两题，仍跑自建子进程的退出清理。

```bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/drop-cleanup.XXXXXX")
trap 'rm -r -- "${d:?}"' EXIT
export KEAINIE_HOME="$d" KEAINIE_BASE_HOME="$d/base" TMPDIR="$d/tmp"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_TRASH_TEST="$d/trash" KEAINIE_BASE_OPEN_TEST=1
mkdir "$d/base" "$d/tmp" "$d/trash"
cases=(files::remains::tests::drop_ files::remains::tests::first_hour_collect files::remains::tests::review_replaced_ticket)
if [[ ${FULL:-0} = 1 ]]; then cases=(files::remains::tests::); fi
cd base
for arch in aarch64 x86_64; do
    cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
        calls::file_drop:: "${cases[@]}" --test-threads=1 --include-ignored --skip panel_sequence_drive_changes
done
```

本轮先用默认测试选择，两个架构各过 25 项，已有盘符的计时题默认跳过。再按上面命令带上它，各过 26 项。
下面依次是 aarch64、x86_64 的输出和两架构相同的 [AppKit 回调替身](../../base/tests/drop-receipt.m)输出。
替身按[上一轮的命令](drop-receipt.md#本地复测)编译，不读系统拖放板。

```text
test result: ok. 26 passed; 0 failed; 0 ignored; 0 measured; 785 filtered out; finished in 0.97s
test result: ok. 26 passed; 0 failed; 0 ignored; 0 measured; 890 filtered out; finished in 1.13s
承诺回报：接齐、首件失败、回报不足、登记拒绝各收尾一次
```

### 还要验

沙盒外在允许用信号 0 查询进程存活的测试机上，把上面脚本交给 `FULL=1 bash`，另验扫目录时跳过在用凭据和无关文件。
这两题用模拟进程号。未验证实际强退、真实文件承诺来源和外接卷。真窗口多选和中断沿用[手验方法](drop-receipt.md#沙盒外手验)。
首次登记前就被改写、时间戳不足以分辨两次写入，或最后一次核对和删除之间再换稿，仍可能认不出用户的改动。
