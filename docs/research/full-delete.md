# B141　共享表满时，不能在最后关文件时删掉新稿

> 这里记录的是原分支的实测。本次合入和复测见第 1 批夜报。

2026-12-28，5c064e6c 加工作树已有改动。依据微软 FILE_DISPOSITION_INFORMATION、FILE_DISPOSITION_INFORMATION_EX、
NTSTATUS Values、[第 53 批真卷](../../tools/nt-answers/windows/windows-2025.tsv) 的 dispose2_cancel、dispose2_cancel_reset
和 [xgone](../../tools/nt-answers/chromium/xgone.windows-2025.txt) 的 unmarked_there。一个打开设了删除，另一个有权取消。
取消后两个都关了，原名还在。打开时带 FILE_DELETE_ON_CLOSE 的约定另见 [ADR 0249](../adr/0249-dispose-on-close.md)。

## 复现和修正

[上次](keep-close.md)查的是交出去的文件对象。这次看按名字分别打开的两方。用一个进程、同一张表的两份映射。
一边还开着时设删除，另一边撤掉它能看到的待删记录，往同一个文件里写入「新稿」，先关。最后关设删除一边的句柄。
[三题](../../base/crates/host/src/files/tests/full_delete_table.rs)只让本线程申请不到新的待删项或打开名，不影响旁边的单测。
改前 x86_64 的显式删除和关句柄时触发的删除分别得到

```text
设删除 Some(Ok(()))，本地 (true, 1)，另一边 0 条
设删除 None，本地 (true, 1)，另一边 0 条
  left: None
 right: Some("新稿")
test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 930 filtered out
```

[登记](../../base/crates/host/src/files/names/others.rs)原先只改本地就能答成功。新设删除先用预留的打开名。
打开名连预留也用尽或待删表放不下时，撤掉本地标记，[第 13、64 类](../../base/crates/host/src/files.rs)返回
STATUS_INSUFFICIENT_RESOURCES（C000009A）。这是底座的资源限制，真卷没有 512 项这个上限。
[带关时删除的先关](../../base/crates/host/src/files/names.rs)，本地还有人拿着，登记失败就留文件，也不通知目录正在删。
已登记的仍可取消。最后一个打开当场收尾、复制句柄的交接号和表格式不变。

扩大测试时 a_name_is_known_while_another_open_is_listening 报错。多个名字的符号链接可能没有可共享的凭据，
只能靠本地监看认出（Apple kqueue(2)，names.rs 规矩 2）。已把这个情况与表满分开，照旧只删原名。
这类链接和完全打不开共享表时仍只管本进程，跨进程取消没有保证。关时删除遇到满表可能留下临时文件。

## 核对

x86_64 和 aarch64 各自的结果如下。先验常规宿主题，再验 NT 文件接口，最后用新家单跑忽略的那题。

```text
test result: ok. 73 passed; 0 failed; 1 ignored
test result: ok. 16 passed; 0 failed; 0 ignored
test files::tests::full_delete_table::retry_after_freeing_one_of_512_names ... ok
test result: ok. 1 passed; 0 failed; 0 ignored
```

普通删除和 POSIX 删除各试过待删表满、打开名满。预留位恢复后，另验取消、本进程最后关、另一边最后关三种次序。
先关的测试核对了文件和待删记录，没实测目录通知。

## 复跑

从仓库根执行。最后一题要独占临时家，以免占满别的测试的表。它为 512 个真文件逐一登记打开名和删除，
并未同时持有 512 个描述符。核对第 513 项失败、第一项能重复设和取消、腾出一格后重试成功、另一边能取消，
再查 513 份内容、其余 511 条记录及收尾后表空。

```bash
(set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/full-delete.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(
    cd base
    for arch in x86_64 aarch64; do
        opts=(--offline --locked -j 3 --target "$arch-apple-darwin" --lib)
        cargo test "${opts[@]}" -p base-host -- \
            files::names:: files::lent:: shared::opens:: files::tests::full_delete_table:: \
            files::tests::delet files::tests::a_delete files::tests::a_disposed files::tests::the_last_process \
            files::tests::no_name_is_left files::tests::what_a_dead files::tests::posix_belongs \
            files::tests::two_names_made files::tests::read_only_files files::tests::a_file_with_every \
            files::tests::image_section files::tests::image_in_the_other files::tests::a_move_takes \
            files::tests::a_file_open_in files::tests::a_name_found files::tests::a_name_just_gone --test-threads=1
        cargo test "${opts[@]}" -p base-nt -- file::tests:: --test-threads=1
        KEAINIE_HOME="$(mktemp -d "$TMPDIR/only.XXXXXX")" cargo test "${opts[@]}" -p base-host -- \
            retry_after_freeing_one_of_512_names --ignored --test-threads=1
    done
)
if [ "${1:-}" = outside ]; then
    bash night-tools/small.sh chromium/xgone.c two-files/handed.c two-files/corners.c deleting.c
fi
)
```

沙盒外在带 rt、night-tools 的工作树把这段交给 `bash -s -- outside`，另查 xgone 两种位数各 22、handed 9、corners 8、deleting 各 18。
这些小题只验原有行为。真实 Windows 程序跨进程填满后再关、强退和外接盘未验。
