# 覆盖改名重试时换父目录（B141⑭）

Server 2025 的 [Swap](../../tools/nt-answers/swap/windows-2025.tsv) 用目录句柄改名，两组 rename_across 都错 0 次。
[Rename](../../tools/nt-answers/rename/windows-2025.tsv) 的 there_1、there_3 可以替换普通目标。readonly_1 拒绝，readonly_41 成功。
open_1 不替换已打开的目标。open_3 允许替换，旧句柄还能读原文。open_no_delete_3 答 C0000043。
沿用 [ADR 0371](../adr/0371-cover-parent.md)、[0375](../adr/0375-rename-parent.md)，底座从认准目录开始，核对、改名和登记用同一个目录。
两条完整路径和另一线程同时换稿、换目录时，Windows 先认哪一头另有[真机题](questions-for-windows.md#self-d-117b141⑭)。

## 哪里会盖错

[原来的改名](cover-parent.md)已经固定了最后一次核对和动手时的目录。可是按目录号拿锁后，查目标还会走完整路径。
动手前发现 doc 换了人，又从旧路径重来。原目录搬成 moved，另一个目录搬到原处，重试会把稿子交到从没锁过的目录里。
即使两个 doc 指着同一文件，也不能拿邻居的那个名字来换。

基线 c2118a60d。用[宿主题](../../base/crates/host/src/files/tests/rename_retry.rs)在本机真实目录里安排换位，不开后台线程碰运气。
源和目标在同一目录或分开，邻居的 doc 是独立稿或旧稿的另一个硬链接。旧稿还留 bak。
下表每种安排都走这四种组合。最后都用同一源句柄再改一次名，核对打开名、内容、文件号、共享占用和剩下的名字。

| 换目录的时点 | 组合 | aarch64 修前错数 | 定稿 |
| --- | --- | ---: | ---: |
| 拿了锁，还没开目标目录 | 普通和 POSIX | 8/8 | 0/8 |
| 查完共享，还没动手 | 普通和 POSIX | 8/8 | 0/8 |
| 最后核对前先换稿，再搬目录 | 普通和 POSIX、只读和忽略只读、已有打开三种 | 28/28 | 0/28 |
| 已查到 doc，还没查共享 | 目标已打开，普通改名 | 初修后 4/4 | 0/4 |
| 同上 | 目标已打开，建硬链接 | 未测 | 0/4 |

修前输出节选。三个位置依次为源、搬走的原目录、换进来的邻居。原目录的新稿不共享删除，底座却盖掉了邻居的文件。

~~~text
rename-parent-2-false-false-3-Open(3) 答=Ok(()) 应答=Err(Status(3221225539)) 源、原目录、邻居=(None, Some("next"), Some("ours")) 再改=Ok(())
换位 2 共 28 组，错 28 组
~~~

## 怎么改

1. 依 Apple openat(2)、fstat(2) 和 renameatx_np(2)，[改名入口](../../base/crates/host/src/files.rs)和建硬链接共用打开目标目录的步骤。
   程序已经给了句柄就沿用。整路径在重查目标前开目录，沿途不跟链接，卷号和目录号都要对上。原来没认到目录，后来才出现的也不接手。
   核不准沿用 16 次上限。目录打开报错仍交原错误处理。每轮从同一目录重查末段，源在同目录也借这份句柄。打属性记号和登记沿用它。
2. 仅固定句柄还不够。普通覆盖会按路径查有没有人打开这个名字。查完目标、查共享前搬走目录，看到的是邻居没开着，改掉的却是原目录里开着的文件。
   初修后这四组全错。按 Apple fstatat(2)，改名和硬链接准备替换已有目标时，再对路径的父目录号。对不上就放掉本轮占用，从句柄取新路径再查。
   另测原目录缺失后才出现，初修拿到了目录，定稿拒绝。

仍有空当。查共享期间换走又换回，单次核对看不出。末次核对后只换末段，Mac 上仍可能盖错。
用完整路径核对父目录时，无法取得可用路径也可能让替换失败。外接盘、真实跨进程、编辑器保存和系统事件流未测。

## 两种架构复测

2026-12-29，调试版。本机同进程，按预定时点做系统改名，没有模拟改名的返回值。两架构各跑一轮，输出节选相同。
宿主 172 项里含新增的五项。另一次连同手动计时一共六项。宿主八项略过的是四项手动计时和四项真实事件流，
其中这次的计时已单跑。需要另起系统程序的旧题 what_a_dead_process_left_aside_goes_back 也排除。

~~~text
换位 AfterLookup 共 8 组，错 0 组
换位 BeforeHold 共 8 组，错 0 组
换位 BeforeSharing 共 8 组，错 0 组
换位 Replace 共 28 组，错 0 组
test result: ok. 6 passed; 0 failed; 0 ignored
test result: ok. 172 passed; 0 failed; 8 ignored
test result: ok. 21 passed; 0 failed; 0 ignored
~~~

新增五项在两架构又各过五轮。x86_64 的 symlinks 另有 `9 passed; 0 failed`，含链接本身、合并名字、待删和空目标。
为控制编译产物大小，aarch64 的 symlinks 留到外验。客体启动会查工作树以外的卷和字体，未运行。

每批 48 次完整路径改名，七批每次平均耗时的中位数，单位纳秒。计入找目标，不计创建、打开源和清理。
前后各跑一次，负载会变，不能据此推算编辑器速度。x86_64 只量定稿。

| 目标 | aarch64 修前 | aarch64 定稿 | x86_64 定稿 |
| --- | ---: | ---: | ---: |
| 同目录覆盖 | 173741 | 179160 | 181100 |
| 同目录空名 | 115307 | 104491 | 105982 |
| 跨目录覆盖 | 266840 | 268943 | 306013 |
| 跨目录空名 | 194053 | 197096 | 235461 |

## 沙盒外复测

在有 rt、timeout、两套 MinGW-w64 和空 target-cx 的独立 APFS 工作树根执行。核对小题原底、换位错数和两份 --draft 的逐行记录。
Windows 另按[补问](questions-for-windows.md#self-d-117b141⑭)复验。下列组合脚本只过 bash -n 和 ShellCheck。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/rename-retry.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/trash"
(
    cd base
    cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host
    for arch in aarch64 x86_64; do
        args=(--locked -j 3 --target "$arch-apple-darwin")
        cargo clippy "${args[@]}" --all-targets -- -D warnings
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --include-ignored --nocapture files::tests::rename_retry::
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 \
            files::tests::rename_retry:: files::tests::replace_retry:: files::tests::link_parent:: \
            files::tests::open_parent:: files::tests::cross_volume:: files::tests::rename_rechecks_ \
            files::tests::link_rechecks_ files::tests::folder_replace_ \
            files::tests::link_flags_replace_open_and_read_only_targets files::tests::a_posix_rename_replaces_ \
            files::tests::a_folder_takes_the_name_of_a_file \
            files::tests::two_names_made_one_drop_delete_on_close_of_the_other \
            files::tests::renaming_to_the_same_name_spells_it_as_given files::tests::b144_rotate_settings \
            files::tests::names_near_the_longest_path_still_go files::tests::links_are_made_by_class_11 \
            files::tests::listings_see_the_records files::tests::another_link_moved_onto_the_name_is_not_deleted \
            files::tests::a_link_to_one_of_several_names_leads_to_that_one \
            files::tests::drives_given_by_the_environment_are_all_a_program_sees \
            files::tests::changing_only_the_case_never_empties_the_name \
            files::tests::a_file_being_renamed_always_has_a_name \
            files::tests::a_replaced_file_never_shows_on_the_name_it_came_from \
            files::tests::a_rename_that_cannot_be_done_moves_nothing files::tests::guarded_files_get_no_second_name \
            files::moves:: files::nolinks:: files::names:: files::within:: watch::tests::save:: --skip \
            what_a_dead_process_left_aside_goes_back
        cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 file::tests:: share::tests::
        cargo test "${args[@]}" -p base-host --test symlinks -- --test-threads=1 renaming_ an_open_link_is_not_replaced \
            other_names_stay_known_when_one_is_changed hard_links_are_made_of_the_link_itself files_edges_empty_target_keeps_both_names
    done
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
base="$work/bin/keainie-base"
for arch in x86_64 i686; do
    exe="$work/$arch.exe"
    "$arch-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/two-files/cover-parent.c -o "$exe"
    mkdir "$work/$arch"
    (cd "$work/$arch" && KEAINIE_HOME="$work/$arch" timeout --foreground -k 5 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe" --draft)
done
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$base" "$PWD/rt" "$work/small" linkroot.c deleting.c rename.c two-files/posix.c two-files/corners.c swap.c
~~~
