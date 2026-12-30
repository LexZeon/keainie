# 跨盘改名和建硬链接失败后还剩哪份稿（B141⑩）

2026-12-28。依据 Apple rename(2)、link(2) 的 EXDEV、微软 [MS-ERREF] 2.3.1 的 STATUS_NOT_SAME_DEVICE
和 [ADR 0241](../adr/0241-first-real-programs-lua-sqlite.md)。只测底座已有的改名和硬链接，不推断上层跨盘复制后删除的行为。

## 动手前定的判据

旧题拿 /dev 当另一个盘，改名只看失败，权限不足也能过。硬链接把 /dev/null 当目标。工作树内无法按原样跑。
用两个临时子目录，让跨目录那一次改名或建链接收到 EXDEV。同目录移开旧稿和放回必须照实做。
关掉替身时同盘应能成功。开着时只接受 C00000D4，名字、文件号、正文和链接数不变，不能留下临时名，
同一源句柄还得能在本盘重试。至少验新名、覆盖旧稿和目录盖文件时的回退。真跨卷另验。

## 怎样把两步分开

[原来误跑的记录](rename-aside.md)和[临时改卷探测的记录](drive-stamp.md)里有旧题的限制。
现在 [三处测试](../../base/crates/host/src/files.rs)共用创建临时目录的代码，改名和硬链接共用目标查找。
[单测开关](../../base/crates/host/src/files/names.rs) KEAINIE_BASE_TEST_LOCAL_VOLUME 让文件号是否固定只问手上的 fd，
不预读两个系统卷根。它只管这一项探测，不能用来限制其他题访问的路径。

[新题](../../base/crates/host/src/files/tests/cross_volume.rs)分两处验。

- 已经知道目标在另一卷。把不同和相同的设备号分别交给 Found::replacement，普通替换和 POSIX 替换各一次，
  异卷答 C00000D4，同卷放行。直接验这一层，免得提前检查被删，后面的系统调用照旧答跨盘，测试看不出来。
- 到系统调用才知道。按本线程两个父目录的设备号和文件号，在 [renameatx_np 或 linkat 前](../../base/crates/host/src/files/nolinks.rs)
  代答 EXDEV。改到空名、覆盖文件、目录盖文件、建硬链接、建硬链接盖文件各一题。最后一题故意让前面的设备号检查通过。
  硬链接两题都沿用旧题的 SYNCHRONIZE 权限，源没有申请 DELETE。
  目录盖文件会先把旧稿改成临时名，失败后要放回。这两次同目录改名都照常交给 Mac。
  改到空名保留旧题连续 300 次旁观。其余各做一次。失败后检查源句柄认的名字、两头的内容、文件号、链接数和目录项数，
  再用同一源句柄在本盘改名或建链接，核对内容、文件号、源名去留和链接数。

没有改发布版的文件操作。真 Windows Server 2025 的既有答案和 Mac 上另测的边界见
[改名](../adr/0241-first-real-programs-lua-sqlite.md)和[父目录](../adr/0375-rename-parent.md)。
这里没有拿 Mac 的结果当作真 Windows 的新答案。

## 本机结果

Apple 芯片 Mac，8bc421bf 起，单个 Cargo 作业组，测试串行。没有测速度。先在 aarch64 用带 DELETE 权限的源句柄，暂不接 EXDEV，
五种操作实际都在本卷做成，只有单独比较设备号那题通过。以下为原输出节选。

~~~text
  left: Ok(())
 right: Err(Status(3221225684))
test result: FAILED. 1 passed; 5 failed; 0 ignored; 0 measured; 974 filtered out; finished in 0.01s
~~~

接上以后，硬链接源也带 DELETE 的第一轮开 KEAINIE_BASE_TEST_LOCAL_VOLUME，跳过要起子进程的遗留临时名题，按 aarch64、x86_64 顺序。
另故意把本卷临时家交给真双卷入口，aarch64 的 link_over_file 拒跑。

~~~text
test files::tests::cross_volume::folder_restores_displaced_file ... ok
test result: ok. 96 passed; 0 failed; 0 ignored; 0 measured; 884 filtered out; finished in 1.70s
test result: ok. 96 passed; 0 failed; 0 ignored; 0 measured; 995 filtered out; finished in 1.71s
Error: Custom { kind: Other, error: "跨盘题需要另一卷上的临时目录" }
~~~

最后恢复硬链接原题只要 SYNCHRONIZE 的条件，两架构再跑一次。按同样顺序列宿主原输出。
NT 的 file 和 share 两边各 20 题通过。另在 cargo test 的 -- 后只给
`files::tests::cross_volume:: --test-threads=2`，两架构各连跑五次，六题每次都过。
首次重复命令给了两遍 quiet，测试程序拒绝参数，未计入。

~~~text
test result: ok. 96 passed; 0 failed; 0 ignored; 0 measured; 884 filtered out; finished in 1.73s
test result: ok. 96 passed; 0 failed; 0 ignored; 0 measured; 995 filtered out; finished in 1.66s
~~~

## 复测

在 Mac 仓库根执行。默认用单卷替身和正常系统卷探测。复现本轮的卷探测范围先设
`export KEAINIE_BASE_TEST_LOCAL_VOLUME=1`。验真双卷时用另一个可写的 APFS 测试卷，在运行前将
`KEAINIE_TEST_OTHER_VOLUME` 导出为该卷的空临时目录绝对路径，保持当前工作树在原卷。
这时五题会在指定目录下新建各自的目录，建不成就停。设备号不同才会往里写，不再代答 EXDEV。
成功后只收走各自的测试稿和空目录。若中断，请检查该临时目录下的 keainie-*。回到单卷先 unset KEAINIE_TEST_OTHER_VOLUME。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_NAMES_AT
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
h=$(mktemp -d "$CARGO_TARGET_DIR/cross-volume.XXXXXX")
trap 'rm -r "${h:?}"' EXIT
export KEAINIE_HOME="$h" TMPDIR="$h"
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$h/trash"
cd base
for a in aarch64 x86_64; do
    cargo test --locked --offline -j 3 --target "$a-apple-darwin" -p base-host --lib -- \
        files::tests::cross_volume:: files::tests::a_rename_that_cannot_be_done_moves_nothing \
        files::tests::a_folder_takes_the_name_of_a_file files::tests::rename_rechecks_ files::tests::link_rechecks_ \
        files::tests::folder_replace_ files::tests::link_flags_replace_open_and_read_only_targets \
        files::tests::a_posix_rename_replaces_ files::moves:: files::nolinks:: files::names:: files::within:: \
        --skip what_a_dead_process_left_aside_goes_back --test-threads=1
    cargo test --locked --offline -j 3 --target "$a-apple-darwin" -p base-nt --lib -- file::tests:: share::tests:: --test-threads=1
done
~~~

本轮没有跑真双卷、跨进程或 Windows 程序。单卷替身验证失败后的处理，不能说明其他文件系统实际返回什么错。
旧稿回退只验操作结束后的状态，不能排除目录盖文件时旧名短暂空缺。覆盖最后一次核对到改名之间仍有 B141⑭。
