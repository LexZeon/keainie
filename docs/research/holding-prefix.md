# 列目录时误删同前缀的符号链接（B141⑭）

2026-12-28。真 Windows Server 2025 [64 位](../../tools/nt-answers/linkroot/windows-2025.tsv)和
[32 位](../../tools/nt-answers/linkroot32/windows-2025.tsv)的 `Linkroot/followed_open` 都答成功，
`itself_empty_attributes` 和 `file_link_empty_attributes` 对目录链接、文件链接分别答 410、400。
[列目录](../../tools/nt-answers/windows/windows-2025.tsv)的 `NtQueryDirectoryFile/c63_exact` 交回原名和文件号，
[创建通知](../../tools/nt-answers/window/windows-2025.tsv)的 `Window/watch_create` 答 `ok=1 1:a.txt`。
占位前缀是底座自己的约定。哪些字节可能由底座写出，按 [holding](../../base/crates/host/src/files/moves.rs) 和 Apple readlinkat(2) 判断。

## 只读一次也会丢链接

复查 8ce5bfc81 的[目录换位修复](listing-recovery.md)。它在清理前后比较了链接原文。再往前看，认领链接的旧判断只看开头的 `.//.//./`。
这个开头也能出现在用户的相对链接里。在测试目录摆五个 Mac 符号链接，开头之后依次为空、`d/`、`./稿`、`d/../稿`、`d//缺`。
前两份指向目录，接着两份指向同一份正文，最后一份是断链。文件名末尾统一加 `.lnk` 供筛选，没有创建 Windows 快捷方式。

aarch64 调试版，改前只加测试。下列输出依次来自[列目录、查名](../../base/crates/host/src/files/tests/aside_names.rs)、
[恢复旧稿](../../base/crates/host/src/files/moves/aside_tests.rs)、[过滤通知](../../base/crates/host/src/watch/streams.rs)。

~~~text
  left: ([], 0, "正文")
  left: [(false, false), (false, false)]
  left: (Back, None, None, "正文", 1)
  left: []
test result: FAILED. 0 passed; 5 failed; 0 ignored; 0 measured; 1021 filtered out; finished in 0.02s
~~~

- [列目录](../../base/crates/host/src/files.rs)返回空表。随后在 Mac 逐个读原路径，五个链接都没了，目标文件还在。
- 两个指向 `in//a.txt` 的同前缀链接，分别按盘符查目标、查链接自己。两次都没找到要查的文件号，原链接也都丢了。
- 模拟删链接时中断。旧稿恢复答 Back，实际只剩正文，没把原链接放回去。
- 四条创建事件送入过滤步骤。应留下 2、4，实际一条不剩。只测了收到事件之后的处理。

## 认完整的相对路径

占位链接指向要改名的文件。去掉固定开头，先略过开头连续的 `../`，其余须为一段或多段普通名字。
按原字节拆，空段、单点、折返上级都不是生成器会在这里写的。用 Path 的组成段会漏掉空段和单点。
不要求 UTF-8，也不靠目标还在不在来判断。原来收占位时的锁和移开前后复核保留。

修后五份链接的名字、文件号、属性位和链接原文都对，两种查名都能认出原件，旧稿恢复保留原链接的文件号，创建通知只留下 2、4。
另用生成器实际写出 20 种相对路径和一份非 UTF-8 路径，均认得出。原有真占位清理和改名题也过。
如果链接的整段原文恰好与占位完全同形，仍可能误认。未改变最后一次核对到删除之间的换件风险。

x86_64、aarch64 五题各十轮，100/100。各架构宿主 111 过，NT 89 过、两项发布版计时忽略。
沙盒内只问测试文件所在卷，未跑另起进程的旧稿题、真实 FSEvents、外接卷或 Windows 程序。

## 沙盒外复测

在备有 rt、night-tools、两种 MinGW 和 timeout 的 Mac 验收副本根目录跑。加回正常卷探测、子进程恢复和真实监看。
小题两种位数的 linkroot.c 各应至少对 139/140，旧差异是 [itself_dot_dot](replace-open.md)，另验 watched.c 的 27 行。
小题脚本打印细账目录，验完只清本次那一份。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OTHER_VOLUME
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/holding.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(
    cd base
    for arch in aarch64 x86_64; do
        cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
            files::tests::aside_names:: watch::streams::holding_prefix watch::streams::aside_names_keep_user_events \
            files::tests::listing files::tests::a_folder_knows_when_an_exact_name_is_surely_missing \
            files::tests::rename_rechecks_ files::tests::link_rechecks_ files::tests::folder_replace_ \
            files::tests::a_held_name_is_not_the_file_it_points_at files::tests::a_new_name_is_held_before_moving \
            files::tests::the_drive_root_lists_no_dots files::tests::looking_up_the_link_itself_ \
            files::tests::a_link_to_one_of_several_names_ files::tests::plain_drives_still_work_through_links \
            files::moves:: files::nolinks:: files::names:: files::within:: \
            a_rename_in_steps_is_still_one --test-threads=1
        cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- \
            listing::tests:: notify::tests:: file::tests:: share::tests:: --test-threads=1
    done
)
bash night-tools/small.sh linkroot.c two-files/watched.c
~~~
