# 移开旧稿时，临时名被另一份文件占了（B141⑭）

2026-12-28。真 Windows Server 2025 的 [Rename/other_name_3](../../tools/nt-answers/rename/windows-2025.tsv)
答 `00000000 io=0:0 a=没有 b=aaa`，两个硬链接合成一个。同一卷的 readonly_1 答 `c0000022 io=c0000022:0 a=aaa b=bbb`。
[Swap/rename_across](../../tools/nt-answers/swap/windows-2025.tsv) 的线程和进程两题都答 0。
[ADR 0375](../adr/0375-rename-parent.md) 要求在认过的目录内动手。
以下临时名是底座在 Mac 上自己用的，真机答案没有规定这些中间步骤。

## 哪份文件丢了

复查 4f21a4d2 的[移开目标](rename-aside.md)和 5772e379 的临时硬链接。
后者建新链接时已查过临时名。这次查另一条路，合并硬链接名、目录盖文件时，先把目标移到旁边，
再把源改成目标名，最后收掉移开的旧稿。目录盖文件走已有的普通改名分支，带 POSIX 标志的 folder_over_file_3 仍在上层拒绝。

[回归题](../../base/crates/host/src/files/moves/aside_tests.rs)直接在临时目录调改名和移开两步。当前测试线程在固定位置换件，不拿名字锁。
第一题指定已写入 other 的候选名。其余四题把移开的旧稿另存为 kept，另一份 other 占用刚才的临时名。
让改名受阻时，另在目标名放入 taken。按文件号找回 other，核对内容和是否仍在临时名上，另验源、目标和 kept。
修前 aarch64 报 `test result: FAILED. 0 passed; 5 failed`。

| 时机 | 合并硬链接名 | 目录盖文件 |
|---|---|---|
| 移开前已经占名，两条路共用一步 | `(Some("old"), None, 1)`，other 被盖 | 同一题 |
| 源已改名，尚未收尾 | `None`，删掉了 other | `None`，删掉了 other |
| 目标又被占，改名失败 | `None`，删掉了 other | `Some((false, "other"))`，other 被搬成副本 |

## 改法和边界

按 Apple renameatx_np(2)、fstatat(2)、unlinkat(2)，改 [moves.rs](../../base/crates/host/src/files/moves.rs)。

- 拿走和放回共用 RENAME_EXCL。重名时仍在开着的目录里换号，最多试八个。全被占就报错，不能因重名改为就地删。普通删除用到拿走这一步也受益。
- 第一次核对通过后，收尾时再验。目录盖文件核对设备号、文件号和只读状态。合并硬链接还要认出是哪一个名字。换进来的文件、同一文件新加的另一个链接都不动。
- 旧稿变成只读，或硬链接只剩孤本，放回原处，重名留副本。另两题核对新增硬链接仍在原处、只读旧稿保留原文件号和内容。原有 whoever_is_there_after_the_move_stays 验孤本。
- 最后核对与删、改名分两次系统调用，期间仍能换件。初次拿走后第一次核对就对不上的，仍按原逻辑放回。保留在临时名的文件在底座列目录时可能暂时看不见，进程退出后仍走原有的残留处理。
- 不支持 RENAME_EXCL 的卷仍先查空再改。未测外接盘、断电、真实进程或原来 MoveFileEx 同时存盘的 1.8% 场景。

## 开销

aarch64 调试版，同一台 Mac、工作树内同一临时目录。改前改后交换先后跑八对，16 回都报 `1 passed; 0 failed`。
临时计时题每项七组，每组 50 次，去首组，取六组每次均值的中位数，表中再取八回的中位数。文件写入三个字节，目录为空。
计时只包 remove_file、take_place_of 或 rename，逐次核对原名消失、改名后的目标与句柄相符、清理后目录为空。临时计时题已撤。

| 操作 | 改前微秒 | 改后微秒 | 变化 |
|---|---:|---:|---:|
| 先拿走再核对删除 | 89.26 | 91.97 | +3.0% |
| 合并硬链接名 | 593.10 | 604.30 | +1.9% |
| 目录盖文件 | 187.41 | 190.67 | +1.7% |

## 沙盒外复测

带 rt、night-tools 和两套 MinGW 的 Mac 仓库根运行。扩展测试在沙盒内临时把 names::steady 对系统盘的两次探测限定到工作目录，已还原。
两架构分别报 `32 passed; 0 failed`、`整路径源 128 次，成功 128，核对不符 0`。其中 two_processes_never_lose_the_file 在同一进程用两张表。
下面按正常卷探测复跑，再对照 small.txt 的下限，rename 两份各 95，swap 两份各 22，跨进程存盘 save 一份 45。小题细账在脚本打印的 target-cx/small.*。

```sh
(
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/aside-reuse.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
for arch in aarch64 x86_64; do
  (cd base && cargo test -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
    files::moves:: files::nolinks::tests:: files::within::tests:: two_processes_never_lose_the_file \
    a_folder_takes_the_name two_names_made_one a_newcomer_on_the_other_name_stays folder_replace_rechecks \
    rename_rechecks link_rechecks a_newcomer_is_never_deleted another_link_moved_onto_the_name_is_not_deleted \
    a_newcomer_on_either_side_of_a_replace_stays names_near_the_longest_path_still_go \
    link_flags_replace_open_and_read_only_targets a_posix_rename_replaces_what_is_open \
    --skip what_a_dead_process --test-threads=1 --nocapture)
done
for q in rename.c swap.c two-files/save.c; do
  bash night-tools/small.sh "$q"
done
)
```
