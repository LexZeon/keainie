# 覆盖前连续换稿（B141⑭）

Windows Server 2025 的[改名题](../../tools/nt-answers/rename/windows-2025.tsv)中，there_1 和 there_3 都能替换原稿。
readonly_1 留下两稿，readonly_41 换成新稿。[硬链接题](../../tools/nt-answers/windows/windows-2025.tsv)的
link2_ex_replace、link2_ex_readonly_target 和 link2_ex_ignore_readonly 也区分是否允许覆盖只读文件。
[ADR 0375](../adr/0375-rename-parent.md)规定，查到的名字换人时重认，次数有上限。
[宿主](../../base/crates/host/src/files.rs)两个入口原来各写 16 次，含第一次。这次共用同一个常量。
次数和用尽时的 C0000022 是底座本来的选择，真机卷只回答稳定下来以后能不能换。

## 每轮怎么验

[只读](replace-target.md)和[开着的目标](replace-open.md)原来都只换一次。
[新题](../../base/crates/host/src/files/tests/replace_retry.rs)在本线程预排一列文件操作，每次核对目标前移一份到 doc，
不在持锁时调用测试程序。每份稿子写上序号，在 saved 里另留一个硬链接。这样能查每稿的文件号、内容和名字数，文件号也不会被回收。
改名和建硬链接各走下表五组。测试独立写明轮数，免得实现改了上限，题也跟着改。

| 换稿安排 | 标志 | 第一次操作 | 再用原句柄 |
|---|---|---|---|
| 换 15 次，第 16 轮不换 | 1、3 各一次 | 成功，doc 是我们的稿 | 不再操作 |
| 连续换 16 次 | 1、3 各一次 | 拒绝，tmp 和第 16 稿都在 | 不换稿，沿用原标志，成功 |
| 换 15 次，第 15 稿只读 | 1 | 拒绝，tmp 和只读稿都在 | 给 0x41，成功 |

每次拒绝都查原句柄还指向 tmp。成功后改名的句柄跟到 doc，硬链接的仍指向 tmp，两个名字同号。
目录中不许多出临时名。每份旧稿都查本进程共享表，尤其是标志 3 取得的删除占用。

## 反例

2026-12-28，基线 c950247c1。aarch64 原来相关宿主题 100 项通过。加题后，先把改名临时改成只试 15 次，
硬链接试 17 次。前者少试一次，能存的没存。后者多试一次，本应停下时盖了第 16 稿。六项单次换稿题仍通过。
以下是反例原输出节选，随后撤回了这两处改动。

~~~text
test files::tests::replace_retry::link ... FAILED
test files::tests::replace_retry::rename ... FAILED
assertion `left == right` failed: retry-true-1-16-false
  left: Ok(())
 right: Err(Status(3221225506))
assertion `left == right` failed: retry-false-1-15-false
  left: Err(Status(3221225506))
 right: Ok(())
test result: FAILED. 6 passed; 2 failed; 0 ignored; 0 measured; 1042 filtered out; finished in 0.09s
~~~

## 终版复测

宿主含新题、目录、临时名、硬链接和跨盘失败替身，NT 测 file 和 share。依次是 x86_64 宿主、NT 和 aarch64 宿主、NT。

~~~text
test result: ok. 102 passed; 0 failed; 0 ignored; 0 measured; 1059 filtered out; finished in 1.95s
test result: ok. 20 passed; 0 failed; 0 ignored; 0 measured; 1122 filtered out; finished in 0.00s
test result: ok. 102 passed; 0 failed; 0 ignored; 0 measured; 948 filtered out; finished in 1.79s
test result: ok. 20 passed; 0 failed; 0 ignored; 0 measured; 1122 filtered out; finished in 0.00s
~~~

各架构再用两个测试线程跑十项换稿题，五轮各过 10 项。每项仍只由本线程换稿，两个线程各用自己的目录。
本机单测设 KEAINIE_BASE_TEST_LOCAL_VOLUME=1，只问测试文件所在卷。没有复现新的丢稿，未验跨进程、外接卷或真实编辑器。
这批只换在末次核对之前。核对之后到改名之间的空当仍在，不能据此更新 B141⑭ 的并发覆盖率。

## 沙盒外

在有 rt、night-tools、两套 MinGW 和 timeout 的 Mac 验收副本根跑。用默认的卷探测，另跑两种位数的改名和硬链接题。
后两题由脚本输出「题 得 底」，核对每行得分不低于下限。脚本打印的细账另留，验完清掉本次的细账目录。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OTHER_VOLUME KEAINIE_BASE_TEST_LOCAL_VOLUME
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/retry.XXXXXX")
trap 'rm -r "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(
    cd base
    for a in x86_64 aarch64; do
        cargo test --locked --offline -j 3 --target "$a-apple-darwin" -p base-host --lib -- \
            files::tests::cross_volume:: files::tests::a_rename_that_cannot_be_done_moves_nothing \
            files::tests::a_folder_takes_the_name_of_a_file files::tests::rename_rechecks_ files::tests::link_rechecks_ \
            files::tests::replace_retry:: files::tests::folder_replace_ files::tests::link_flags_replace_open_and_read_only_targets \
            files::tests::a_posix_rename_replaces_ files::moves:: files::nolinks:: files::names:: files::within:: \
            --skip what_a_dead_process_left_aside_goes_back --test-threads=1
        cargo test --locked --offline -j 3 --target "$a-apple-darwin" -p base-nt --lib -- file::tests:: share::tests:: --test-threads=1
    done
)
bash night-tools/small.sh rename.c linkroot.c
~~~
