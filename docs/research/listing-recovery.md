# 列目录中途换位，恢复旧稿动到了邻居（B141⑭）

2026-12-28。真 Windows Server 2025 的 [swap.c](../../tools/nt-answers/swap.c) 先开 x、y 两个目录，再边换目录名边用原句柄列目录。
[64 位](../../tools/nt-answers/swap/windows-2025.tsv)和 [32 位](../../tools/nt-answers/swap32/windows-2025.tsv)
的 `Swap/a_thread/list`、`Swap/a_process/list` 错误数都是 0。
[ADR 0375](../adr/0375-rename-parent.md) 也要求动名字跟着原目录。临时名和占位链接是底座自己的做法。

## 改前

复查 e83c170c5 的[旧稿识别](aside-names.md)。[列目录](../../base/crates/host/src/files.rs)用打开的目录读名字和大小，
恢复旧稿却沿用读属性时记下的目录路径。中途移走目录，另一目录占了原路径，两边又有同名项，就会在另一边改名或清理链接。
另外，临时名上是占位链接时，读完链接就直接删，读和删之间换入的文件也会消失。

[目录题](../../base/crates/host/src/files/tests/aside_names.rs)在同一线程取完路径、读目录前换位，直接调用 entries 列 `*.TMP`。
用本进程号和早于进程启动的时刻模拟遗留临时名。[换件题](../../base/crates/host/src/files/moves/aside_tests.rs)直接调用清理步骤。
改前 aarch64 首轮八题里，原四题通过，新增四题全失败。下表列出断言和临时目录实物。

| 变化 | 改前 | 修后核对 |
|---|---|---|
| 两个目录各有同名旧稿 | `Draft 邻居原名消失，邻居改成原稿=Some("邻件")`，两边都改名 | 原目录恢复原件，邻件保留临时名。分别核对文件号和正文 |
| 各有临时名上的占位链接 | `Holding 邻居原名消失，邻居改成原稿=None`，两边都空了 | 只收原目录的链接，邻居文件号和链接原文不变 |
| 原目录是普通断链，邻居是同名占位链接 | `Link 邻居原名消失，邻居改成原稿=None` | 列出自己的断链名和文件号，邻居不变 |
| 读完占位链接后，普通文件占了临时名 | `left: (Back, None)`，新稿消失 | 答 Stays，原处读到新稿，文件号不变 |

## 改动和边界

- 按 Apple readlinkat(2)、renameatx_np(2)、unlinkat(2)，[恢复旧稿](../../base/crates/host/src/files/moves.rs)借用打开的目录，原名和临时名都只用最后一段。普通目录项里的占位链接也用该目录识别、取锁和清理。
- 清理占位链接沿用先移开再核对的删除步骤。移开前后都比链接原文，换件或清理失败时不继续当旧稿改名。第五题在移开后用指向同一处的 `./稿` 替换 `.//.//./稿`，核对普通链接留在原处。Rust 的 Path 比较会忽略重复斜杠，所以这里比 OsStr。
- 两种架构各单独跑五题十轮，100/100 通过。各架构宿主 `103 passed; 0 failed`，NT `48 passed; 0 failed; 2 ignored`（发布版手工计时）。只查测试目录所在卷，跳过另起进程的 what_a_dead_process_left_aside_goes_back。
- 同一目录里恰好符合完整临时名或占位格式的用户项仍可能误认。没有消除末次核对到系统调用之间的换件机会，盘满等移不开时仍沿用核对后就地删。未测真断电、外接卷、跨进程或真实应用。

## 沙盒外复测

在有 rt、night-tools、两种 MinGW 和 timeout 的 Mac 验收副本根目录执行。用正常卷探测，加上子进程题，再核对两种位数的原卷，均应为 `swap.c 22 22`。
原卷测目录换位，五个定点用例另测底座恢复步骤。小题脚本会打印细账目录，验完清理本次的那一份。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OTHER_VOLUME
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/listing-recovery.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(
    cd base
    for arch in aarch64 x86_64; do
        cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
            files::tests::aside_names:: watch::streams::aside_names_keep_user_events files::tests::listing \
            files::tests::a_folder_knows_when_an_exact_name_is_surely_missing files::tests::rename_rechecks_ \
            files::tests::link_rechecks_ files::tests::folder_replace_ files::tests::a_held_name_is_not_the_file_it_points_at \
            files::tests::the_drive_root_lists_no_dots files::tests::a_new_name_is_held_before_moving \
            files::moves:: files::nolinks:: files::names:: files::within:: --test-threads=1
        cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- \
            listing::tests:: file::tests:: share::tests:: --test-threads=1
    done
)
bash night-tools/small.sh swap.c
~~~
