# 改到空名时父目录被换走（B141⑭）

2026-12-29，起点 5b198960c。Server 2025 [原卷](../../tools/nt-answers/windows/windows-2025.tsv)和
[32 位卷](../../tools/nt-answers/windows32/windows-2025.tsv)的 rename_exists 拒绝覆盖，rename_case_only 只改写法，
link_then_rename 改掉打开的那一项。[Swap](../../tools/nt-answers/swap/windows-2025.tsv)用目录句柄换名时，rename 和 rename_across 错了零次。
这些答案没指定 Mac 端两次系统调用之间的次序。整路径和另一个线程换目录同时发生的组合[另问真机](questions-for-windows.md#self-d-098b141)。

[ADR 0375](../adr/0375-rename-parent.md)已管单段和明给目录句柄的改名，[ADR 0371](../adr/0371-cover-parent.md)已管覆盖已有目标。
这次查两条整路径改到空名、只改大小写。编辑器把临时稿改成正式名、安装器把旧目录改成备份名都会走到这里。

## 为什么不许覆盖也能盖掉新稿

按 Apple openat(2)、fstat(2)、renameatx_np(2)，RENAME_EXCL 能保证这一步不覆盖已有名字，却不能保证沿原路径找的还是原目录。
而在不能独占改名、也不能建占位链接的盘，先查目标没有，再普通改名。两步之间换掉父目录，原路径上新来的 doc 就被盖掉了。

[宿主测试](../../base/crates/host/src/files/moves/new_parent.rs)在同一线程搬走目录再换入 other，改名照常调用系统。
下表从 files::rename 进入，记录改名前后的内容。两条非独占路径用本机临时卷强制选分支，没接外盘。

| 调换时机 | 修前 aarch64 | 修后 |
|---|---|---|
| 同一父目录，临改名前换 | 新来的 tmp 变成 doc，原稿没动 | 原目录的 doc 是 ours，新来的 tmp 是 other |
| 跨目录换源 | 交出 other | 交出 ours |
| 改的是整个文件夹 | 搬走新来的文件夹 | 只搬已打开的文件夹 |
| tmp 改 Tmp | 原目录写法没变 | 原目录按要求拼写 |
| 查完空名换目标目录 | 新来的 newest 被 ours 盖掉 | 原目录收下 ours，newest 保留 |
| 原稿有硬链接，换目标目录 | 原句柄跟到了新目录 | 原句柄再改名、关时删除都认搬走的目录，另一名保留 |

修前包括一项临时计时，六项回归都失败。下面依次是查完空名、换源和总数。

~~~text
left: (None, Some("other"), Some("ours"))
right: (Some("ours"), Some("other"), Some("newest"))
left: (Some("other"), None, None)
right: (Some("ours"), Some("other"), None)
test result: FAILED. 1 passed; 6 failed; 0 ignored; 0 measured; 1226 filtered out; finished in 0.20s
~~~

[改名入口](../../base/crates/host/src/files.rs)把拿名字锁时用的目标目录号传给[改名步骤](../../base/crates/host/src/files/moves.rs)。
用不跟符号链接的方式打开目标父目录，能核对目录号时先核对。不相符交回原有的有限重试。确认源在同一目录就借同一个句柄，否则另开源目录核对。
从查空、占位到改名都用开着的目录，登记新名以后才放。先前已有目录句柄的路径继续用原句柄。

另验提前搬走目标目录得到 ENOENT，换入同样空着的目录交回重认，恢复后原句柄可再改名。占位链接建好后调换目录也保留新稿。
原有的换末段测试分开两种时机，核对前换上来会重认，核对后才换仍可能搬错。动完手不再去搬第二次。
这次没有消除单独换末段的空当，也没重测 B141⑭ 的旧比率和⑰ 的外盘双端换稿。

## 代价

aarch64 调试版在本机临时目录，把同一文件改到空名，再移回。只计改名步骤，开原文件、读回核对、移回不计。
每组 100 回取均值，共 9 组取中位。修后带目标目录号，包含核对和临时目录句柄的开关。临时计时题已撤。

| 每次纳秒 | 修前 | 修后 |
|---|---:|---:|
| 同目录 | 42720 | 50481 |
| 跨目录 | 51336 | 54935 |

## 回归

底座 x86_64、aarch64 各过宿主 134 项、NT 21 项、symlinks 入口 9 项。新加的 8 项在宿主组里。
rename.c 两种位数各 95/95，linkroot.c 各 139/139。64 位 two-files/corners.c 8/8，two-files/posix.c 51/51。
根和底座格式检查、底座两种架构全目标 Clippy 禁警告通过。没跑全仓。

[换目录题](../../tools/nt-answers/two-files/cover-parent.c)用一个工作线程搬走目录再换上另一目录，主线程用两条整路径调用 MoveFileExW。
加 `--new` 时原目录只有 tmp，换入的目录有 tmp，occupied=1 时另有 doc。不给覆盖标志。无参数复跑原来的覆盖两组。
A、B 是各自目录内改名成功次数。swapped 是两步目录改名均成功的次数，未测到每次改名实际交错在哪一步。
failed 是改名失败且两边都原样，其他组合记 other。先 64 位再 32 位，各组最多 500 回或 12 秒。

~~~text
x86_64 --new
new occupied=0 swapped=272 A=500 B=0 failed=0 other=0
new occupied=1 swapped=280 A=497 B=0 failed=3 other=0
x86_64
cover alias=0 swapped=296 A=498 B=0 failed=2 other=0
cover alias=1 swapped=253 A=499 B=0 failed=1 other=0
i686 --new
new occupied=0 swapped=284 A=498 B=0 failed=2 other=0
new occupied=1 swapped=279 A=499 B=0 failed=1 other=0
i686
cover alias=0 swapped=305 A=499 B=0 failed=1 other=0
cover alias=1 swapped=247 A=500 B=0 failed=0 other=0
~~~

改到空名共 2000 回，1994 回在原目录改成，6 回失败且两边都还在。原覆盖题共 2000 回，4 回失败且保留两边。没有看到跨目录串稿。
底座提示「别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验同进程，不据此判断真实跨进程存盘。

## 沙盒外复测

在有 rt、两套 MinGW、timeout 的干净 Mac 工作树根执行。swap.c 含跨进程，另验存盘卷。
Windows 的两份输出按[补题](questions-for-windows.md#self-d-098b141)收。外盘需另备空目录验证，不在这里自动选盘。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OTHER_VOLUME
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 SMALL_JOBS=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/new-parent.XXXXXXXX")
trap 'rm -r "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(
    cd base
    for a in x86_64 aarch64; do
        cargo test --locked --offline -j 3 --target "$a-apple-darwin" -p base-host --lib -- \
            files::tests::cross_volume:: \
            files::tests::changing_only_the_case_never_empties_the_name files::tests::a_rename_that_cannot_be_done_moves_nothing \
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
        cargo test --offline --locked -j 3 --target "$a-apple-darwin" -p base-host --test symlinks -- \
            renaming_ an_open_link_is_not_replaced other_names_stay_known_when_one_is_changed \
            hard_links_are_made_of_the_link_itself files_edges_empty_target_keeps_both_names --test-threads=1
    done
)
bash night-tools/small.sh rename.c linkroot.c two-files/corners.c two-files/posix.c swap.c two-files/save.c
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/two-files/cover-parent.c -o "$TMPDIR/$a.exe"
done
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME
export KEAINIE_HOME="$TMPDIR/windows"
mkdir "$KEAINIE_HOME"
for a in x86_64 i686; do
    for mode in --new ''; do
        echo "$a $mode"
        (cd "$KEAINIE_HOME" && timeout --foreground 40 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$TMPDIR/$a.exe" ${mode:+"$mode"})
    done
done
~~~

small.sh 的本轮细账另留，核对后清理其打印的本轮目录。
