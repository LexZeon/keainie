# 查占用时换回原稿，或在覆盖前对调硬链接名（B141⑭）

Server 2025 的 [SV/that_open_name_covered 和 other_open_name_covered](../../tools/nt-answers/two-files/save.windows-2025.txt)
给同一文件两个名字 a、b。用新稿盖 a，开着 a 答 5，两名都读出 x。只开着 b 答 0，a 读出 new、b 仍读出 x。
[Rename/open_1 和 open_3](../../tools/nt-answers/rename/windows-2025.tsv) 的普通覆盖答 C0000022，允许共享删除的 POSIX 覆盖成功，
旧句柄读到原文。[原生卷](../../tools/nt-answers/windows/windows-2025.tsv) 的 link_open_target_replace、link2_ex_open_target_posix 也这样答。
目标待删时，dispose2_target_simple_replace 和 link_pending_target_replace 都答 C0000056。

## 复现

[上轮](cover-check.md)把查占用和改名固定在同一个目录。目录里的 doc 仍可能在这几步之间换人。
[实盘回放](../../base/crates/host/src/files/tests/cover_check.rs)只让同一测试线程做预排的 Mac 改名。两种时机都走普通改名和建硬链接覆盖。

- Leaf 在查占用前把 doc 移走，让 other 暂时叫 doc，查完立即还原。原稿开着，查到的却是没开的另一个文件，最后看文件号又对得上，旧稿就被覆盖了。反过来，若查到临时换入的待删名，也会拒绝本来能成的保存。
- Late 给同一文件两个硬链接名，先开 other。查完 doc 没人占用以后，经第三个空名把两项对调。此时占用跟到了 doc 上，设备号、文件号、只读位却和原先一样。

[目标](../../base/crates/host/src/files/moves.rs)现在也记 Apple stat(2) 的 st_ctime 和纳秒部分。与[名字表](../../base/crates/host/src/files/names.rs)认改名的办法一致，
本机 APFS 改名也会改这个时间。它只用来发现变化，不拿相等当作同一个名字的依据。
普通改名和建硬链接沿用动手前的 fstatat。目录替换文件则在移开文件前比，移开后自己已经改过时间，照旧核对文件号和只读位。
[查占用](../../base/crates/host/src/files.rs)要答拒绝访问、待删或共享冲突时也核对一次，不能把临时换入者的占用算到原稿上。
对不上就沿原目录句柄重新找，重查共享和待删。沿用 [ADR 0375](../adr/0375-rename-parent.md) 的做法，最多 16 轮。

## 实测

修前基线 4d459096b。每格是错数除以组数。共享表用同一进程的另一份映射登记。核对返回值、文件号、正文、旧句柄读取、取消待删、目录项数和原句柄再改名。

| 打开方式 | aarch64 修前 Leaf | aarch64 修前 Late | 修后两种架构各自合计 |
| --- | ---: | ---: | ---: |
| 读，允许共享删除 | 6/8 | 2/2 | 0/10 |
| 带删除权限打开 | 6/8 | 2/2 | 0/10 |
| 已设待删 | 8/8 | 2/2 | 0/10 |
| 共享表有打开名 | 6/8 | 2/2 | 0/10 |
| 共享表有待删名 | 8/8 | 2/2 | 0/10 |
| POSIX 替换 | 0/8 | 0/2 | 0/10 |

修前误盖 30 组、误拒 14 组。下面是修前节选，末三项依次是建链接、同号、打开邻居。

~~~text
cover-check-Leaf-Read-false-false-false 答=Ok(()) 应答=Err(Status(3221225506)) 源、目标、邻居=(None, Some("ours"), Some("other")) 再改=Ok(())
cover-check-Leaf-Read-false-true-true 答=Err(Status(3221225506)) 应答=Ok(()) 源、目标、邻居=(Some("ours"), Some("old"), Some("old")) 再改=Ok(())
Late SharedPending 共 2 组，错 2 组
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 1374 filtered out; finished in 0.18s
~~~

另测目录盖文件时对调一次，移开前应拒绝，解除占用后原句柄能再改。没有占用时连续对调 15 次，第 16 轮成功；
对调 16 次，保留源、两个旧名字和正文，不漏共享占用，停止换名后能再存。改名、建硬链接各试普通和 POSIX，共 8 组。
这 9 组、上表 60 组和原来父目录及输出文件 52 组，两架构各另跑五轮，每轮 11 项全过。

根和底座格式、底座双架构全目标 Clippy 禁警告通过。宿主两架构各「169 passed; 0 failed; 5 ignored」，
三项并发读写另过，五项手动计时另过。跳过另起进程的 what_a_dead_process_left_aside_goes_back。NT 文件和共享各架构 21 过。
aarch64 调试版 rename_retry::elapsed 每组 48 次，七组取每次的中位纳秒。同目录覆盖 170663 → 183625，跨目录覆盖 265354 → 269082。
未走覆盖分支的同目录改名也从 103742 到 114184。修后与另外四项计时一起再测，两项覆盖为 198422、267737。波动大，不能由此分出新增判断的耗时。

## 还差什么

时间不变的卷、同一时间刻度内的换名，以及末次核对后到系统改名之间的换件仍可能漏掉。连续写入也能改时间，重试用完可能拒绝保存。
未验外盘、真实跨进程和编辑器。未跑全仓、真 Windows 和客体。客体启动会查树外字体，symlinks 集成测试用普通库会查系统卷和数据卷能力，均留外验。
[新题](questions-for-windows.md#self-d-122b141⑭)只用 MinGW-w64 双编，尚不据此定交换时的 Windows 答法。
在有 rt、timeout 和两套 MinGW-w64 的独立 APFS 工作树根复验，与真机输出比两种位数的 alias/ 行，再看含跨进程的 save 和 swap。组合脚本只查语法和 ShellCheck。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/cover-alias.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/trash"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--locked -j 3 --target "$arch-apple-darwin")
        cargo clippy "${args[@]}" --all-targets -- -D warnings
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --nocapture \
            files::tests::cover_check:: files::tests::rename_retry:: files::tests::replace_retry:: \
            files::tests::link_parent:: files::tests::open_parent:: files::tests::protect_open:: \
            files::names:: files::moves:: files::within:: files::tests::folder_replace_ \
            files::tests::rename_rechecks_ files::tests::link_rechecks_ files::tests::a_folder_takes_ \
            files::tests::a_posix_rename_ files::tests::link_flags_replace_ files::tests::what_is_being_replaced_ \
            files::tests::a_file_open_in_another_process_ files::tests::a_move_takes_along_ \
            files::tests::a_late_writer_ files::tests::a_newcomer_on_either_ files::tests::a_rename_that_ \
            files::tests::a_file_being_renamed_ files::tests::a_replaced_file_never_ files::tests::an_open_waits_for_
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --ignored --nocapture \
            files::tests::rename_retry::elapsed files::tests::link_parent::elapsed \
            files::moves::new_parent::aside_registration_cost files::tests::open_parent::cost files::tests::protect_open::opening_cost
        cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 file::tests:: share::tests::
        cargo test "${args[@]}" -p base-host --test symlinks -- --test-threads=1 \
            renaming_ an_open_link_is_not_replaced standard_link_waits_for_pending_names \
            other_names_stay_known_when_one_is_changed hard_links_are_made_of_the_link_itself \
            files_edges_empty_target_keeps_both_names linking_without_the_right_to_delete \
            an_open_without_delete_does_not_hold_a_name_added_later
    done
    cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
base="$work/bin/keainie-base"
for arch in x86_64 i686; do
    exe="$work/$arch.exe"
    "$arch-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/two-files/cover-alias.c -o "$exe" -lntdll
    mkdir "$work/$arch"
    (cd "$work/$arch" && KEAINIE_HOME="$work/$arch" timeout --foreground -k 5 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe")
done
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$base" "$PWD/rt" "$work/small" \
    linkroot.c deleting.c rename.c two-files/posix.c two-files/corners.c two-files/save.c swap.c
~~~
