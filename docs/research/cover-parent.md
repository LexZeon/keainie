# 覆盖存盘时父目录被换走（B141⑭）

2026-12-29，起点 a08c41999。Windows Server 2025 的 [Swap](../../tools/nt-answers/swap/windows-2025.tsv) 和
[32 位卷](../../tools/nt-answers/swap32/windows-2025.tsv) 用目录句柄换名时，rename_across 的线程组、进程组各错 0 次。
[改名卷](../../tools/nt-answers/rename/windows-2025.tsv)有目录盖空目录，[link_then_rename](../../tools/nt-answers/windows/windows-2025.tsv)有经一个名字改名后保留另一个。
[0371](../adr/0371-cover-parent.md) 把 [0375](../adr/0375-rename-parent.md) 的目录句柄用到整路径覆盖。
最后核对和改名之间是 Mac 特有的两步。以下换目录的时刻由测试固定，Windows 对整路径的并发先后另问。

## 一次覆盖怎样动到了两份别人的稿

[宿主回归](../../base/crates/host/src/files/moves/parent_tests.rs)在目标文件号、只读位都核对完时，搬走父目录，再搬入同名目录。
直接调用改名步骤，用底座已有的测试时钟让刚开即改那条路径稳定命中。换来的目录有 tmp 和 doc，内容分别是 unrelated 和 newest。
原目录的 tmp 是 ours，doc 是空文件。修前 aarch64 的四格依次为原 tmp、原 doc、换来的 tmp、换来的 doc。

~~~text
Fresh Source
  left: (Some("ours"), Some("unrelated"), None, Some("newest"))
Fresh Target
  left: (None, Some(""), Some("unrelated"), Some("ours"))
Fresh Both
  left: (Some("ours"), Some(""), None, Some("unrelated"))
test result: FAILED. 2 passed; 6 failed; 0 ignored; 0 measured; 1204 filtered out; finished in 0.77s
~~~

第三组把两条整路径写在同一目录。原稿没动，换进来的 tmp 却盖掉了那边的 doc。三组都返回成功。
另外三处失败是目录盖空目录、文件号不固定分支分别换源和目标。两项通过的是普通覆盖对照和临时计时题。
文件号不固定只切换宿主的判断分支，在本机卷上做，未接外盘。

再从 [files::rename](../../base/crates/host/src/files.rs) 进去。原先普通覆盖已经能把文件交到搬走的目标目录，
但新名登记会沿旧路径找。另有硬链接时原句柄的 own_name() 得到 None。
[改动](../../base/crates/host/src/files/moves.rs)在源和目标各自最后一次核对前开住父目录，同目录的两条整路径只开一次。
沿用原来的无链接打开和重试规则。目标父目录留到登记结束，关时删除或再改名都认得搬走的那一项。
两者各验三种布局，只有一个名字、还有另一硬链接、换进来的 doc 也是这个文件的硬链接。
源在打开目录前就换掉的另验交回重认，不动两份稿。

## 本机代价

aarch64 调试版，普通文件，预先建好 tmp 和 doc。只计 moves::rename，含打开和关掉临时目录句柄。
每组 80 回，逐回验源消失且原句柄指向目标，九组取每回均值的中位数。临时计时题已撤。
小幅差异可能受本机负载影响，没量真实软件的完整存盘。

| 路径 | 改前，纳秒 | 改后，纳秒 |
| --- | ---: | ---: |
| 刚开，同目录 | 91512 | 93628 |
| 刚开，跨目录 | 97686 | 101519 |
| 普通，同目录 | 114873 | 101760 |
| 普通，跨目录 | 110496 | 108086 |

## 本机复测

x86_64 和 aarch64 各过宿主 122、NT 21、symlinks 入口 9 项。新十题再用两个测试线程各跑五轮。
64、32 位的 rename.c 各 95/95，linkroot.c 各 139/139。64 位 two-files/corners.c 8/8、two-files/posix.c 51/51。
[补题](../../tools/nt-answers/two-files/cover-parent.c)在底座同进程另起一个线程，每轮试着搬走一次再搬入一次。
以下先 64 位后 32 位。A、B 各指在原目录或新目录里把自己的 tmp 盖到自己的 doc。alias=1 时两边原先的 doc 是同一文件的两个硬链接名。

~~~text
cover alias=0 swapped=330 A=500 B=0 failed=0 other=0
cover alias=1 swapped=307 A=496 B=1 failed=3 other=0
cover alias=0 swapped=329 A=498 B=0 failed=2 other=0
cover alias=1 swapped=298 A=499 B=0 failed=1 other=0
~~~

共 2,000 次，1,264 次两步目录改名都成功。6 次覆盖失败且两份原样，未发现串稿。没有量出两次系统调用之间实际换了多少次。
[Windows 答案待收](questions-for-windows.md#self-c-025b141)。底座提示「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，未验跨进程。
这个改动只管父目录。一边单独换掉末段文件，另一边已经核对完准备覆盖，仍可能丢稿。没有重测 B141⑭ 的 1.8% 或⑰ 的双卷备份存盘。

## 沙盒外复跑

在配好 rt、night-tools、timeout 和两种 MinGW 的独立 Mac 验收副本根目录运行，预留空的 target-cx。
下面加跑沙盒内跳过的进程结束残留题。新题看 other、退出码和目录实际换成的次数，原卷按底核对。
跨进程同时存盘和外接卷仍须另备隔离的验收环境。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OTHER_VOLUME
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/cover.XXXXXXXX")
trap 'rm -r "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(
    cd base
    for a in x86_64 aarch64; do
        cargo test --locked --offline -j 3 --target "$a-apple-darwin" -p base-host --lib -- \
            files::tests::cross_volume:: \
            files::tests::a_rename_that_cannot_be_done_moves_nothing \
            files::tests::a_folder_takes_the_name_of_a_file \
            files::tests::rename_rechecks_ \
            files::tests::link_rechecks_ \
            files::tests::replace_retry:: \
            files::tests::folder_replace_ \
            files::tests::link_flags_replace_open_and_read_only_targets \
            files::tests::a_posix_rename_replaces_ files::moves:: files::nolinks:: files::names:: files::within:: \
            files::tests::a_replaced_file_never_shows_on_the_name_it_came_from \
            files::tests::a_file_being_renamed_always_has_a_name \
            files::tests::names_near_the_longest_path_still_go \
            files::tests::b144_rotate_settings \
            files::tests::two_names_made_one_drop_delete_on_close_of_the_other \
            files::tests::renaming_to_the_same_name_spells_it_as_given \
            files::tests::links_are_made_by_class_11 --test-threads=1
        cargo test --locked --offline -j 3 --target "$a-apple-darwin" -p base-nt --lib -- file::tests:: share::tests:: --test-threads=1
        cargo test --locked --offline -j 3 --target "$a-apple-darwin" -p base-host --test symlinks -- \
            renaming_ an_open_link_is_not_replaced other_names_stay_known_when_one_is_changed hard_links_are_made_of_the_link_itself files_edges_empty_target_keeps_both_names --test-threads=1
    done
)
bash night-tools/small.sh rename.c linkroot.c two-files/corners.c two-files/posix.c
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/two-files/cover-parent.c -o "$work/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 40 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe")
done
~~~

small.sh 打印的本轮细账另留，核对完删除那一目录。Windows 命令见[补题](questions-for-windows.md#self-c-025b141)。
