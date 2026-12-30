# 目录覆盖文件时，经原句柄改写移开的旧稿（B141⑭）

Server 2025 的 [Rename/folder_over_file_3](../../tools/nt-answers/rename/windows-2025.tsv) 用第 65 类标志 3 覆盖文件，答 C0000103，目录和文件都还在。
[SV/that_open_name_covered、other_open_name_covered](../../tools/nt-answers/two-files/save.windows-2025.txt) 区分开着正名和开着另一个硬链接名。
[Swap/rename_across](../../tools/nt-answers/swap/windows-2025.tsv) 和 [ADR 0375](../adr/0375-rename-parent.md) 要求认准原目录。
这里沿用 [a_folder_takes_the_name_of_a_file](../../base/crates/host/src/files.rs) 已有的普通覆盖分支。没有根据 Mac 的中间步骤推断新的 Windows 答法。
第 10 类和第 65 类分别遇到写句柄时的组合另有[补题](questions-for-windows.md#self-d-123b141⑭)。

## 为什么会丢

底座在 Mac 上无法一步用目录替换普通文件，先把旧稿放到同目录的临时名，改成后再收掉。
[上次](aside-reuse.md)核对了临时名有没有换人。另一个程序早已打开文件时，即使原名没了，仍能把内容写进同一份文件。
文件号和只读位不变，改名就会答成功并删掉刚写好的内容。即使从另一个硬链接名打开，那个名字也可能已经删掉，临时名是最后一份。

按 Apple openat(2)、kqueue(2)、fstat(2) 和 renameatx_np(2)，只在[目录覆盖普通文件](../../base/crates/host/src/files/moves.rs)时
用 O_EVTONLY 打开旧稿，沿途不跟链接。[单独的队列](../../base/crates/host/src/files/moves/writes.rs)只看这份文件，
不取名字表的事件。先登记，再用打开的描述符核对文件号、状态改变时间和只读位。不符就从头认。队列和文件共多占两个描述符，用到收尾就关。

- 本机临时文件实测，单独改名报 NOTE_RENAME，等长写报 NOTE_WRITE，追加报 NOTE_WRITE 和 NOTE_EXTEND，截短报 NOTE_ATTRIB。
  改名自己会动 ctime，等长重写也能恢复 mtime。于是收尾时比长度和写入时间，再用零超时查写入、追加、属性变化。
- 听到变化或收尾查不清，沿用原有的放回办法。仍认得出临时名才动，原名被占就加号，已有「稿 (2).txt」就试「稿 (3).txt」。用原文件留存，没读正文。
  写入者只动属性也可能多留一份。普通文件盖文件、目录盖目录和合并硬链接名不登记。
- 若开始就无法监听，先报错，两个名字都没动。特意把测试文件设为仅本人可写、不可读（0200），本机登记时答 `Permission denied (os error 13)`。
  该路径过去不需要打开旧稿，现会返回拒绝访问。没有改权限重试。

## 实盘回放

起点 be8e8ec8b。[宿主题](../../base/crates/host/src/files/moves/aside_writes.rs)在同一线程预排系统文件操作。
刚移开、认过移开的文件、即将改名、改完还未收尾，四个时点都试同目录和跨目录，直接写原件或经另一硬链接写完再删掉该链接。
前三个时点还试另一个文件抢占目标。每组核对返回值、正文、编号副本的文件号、已有二号副本、剩余目录项及源句柄再次改名。
只读对照不加另一硬链接。下表是预排时点的错数，不能用来估实际发生率。

| 操作 | 组数 | aarch64 修前 | aarch64 修后 | x86_64 修后 |
|---|---:|---:|---:|---:|
| 只读不写 | 14 | 0 | 0 | 0 |
| 等长改写 | 28 | 16 | 0 | 0 |
| 等长改写后恢复写入时间 | 28 | 16 | 0 | 0 |
| 追加 | 28 | 16 | 0 | 0 |
| 截短 | 28 | 16 | 0 | 0 |

修前节选如下。64 组全是成功时丢稿。目标被抢占、改名失败时原来就会留副本。

~~~text
藏起来以后 Append 跨目录=false 另名=false 阻挡=false 答=Ok(()) 留稿=None 再改=Ok(())
动完手 Shorten 跨目录=true 另名=true 阻挡=false 答=Ok(()) 留稿=None 再改=Ok(())
移开后 Shorten 共 28 组，错 16 组
test result: FAILED. 1 passed; 4 failed; 0 ignored; 0 measured; 1389 filtered out; finished in 0.21s
~~~

另验登记时目标先消失、换件、变成指回原件的链接，旧稿只写不可读，以及覆盖时目标父目录被移走。
最后一项在目录改成后从原描述符改写并还原时间，原目录里的 doc 是新目录，doc (2) 是写过的旧稿，同名新目录里的 doc 仍是 neighbor。

## 开销和检查

aarch64 调试版同一临时目录，用 [aside_registration_cost](../../base/crates/host/src/files/moves/new_parent.rs) 量跨目录改名。
每轮九组，每组 64 次，只计每次 rename_to，取组均值的中位数。每次核对原句柄的新名。修前带相同的预排入口，未排改写。
新旧交替六对，每对调换先后。下表为每次纳秒。

| 操作 | 修前六轮 | 修后六轮 | 两边中位数变化 |
|---|---|---|---|
| 目录盖普通文件 | 447760、410910、434413、417123、396501、403963 | 443338、486647、442995、454507、458996、440374 | 414016.5 → 448922.5，慢 8.4% |
| 合并硬链接名，对照 | 920648、889436、911186、910146、951119、921355 | 909000、900615、911479、882464、897019、914735 | 915917 → 904807.5，快 1.2%，未改监听 |

根和底座格式、底座两架构全目标 Clippy 禁警告通过。aarch64、x86_64 各有宿主 186 项通过、跳过的 5 项计时另过，NT 文件和共享 21 项通过。
两种架构新增 8 项另各跑五轮。包含临时卷里模拟 EXDEV 的跨盘回退，未跑真双卷。以下节选自 x86_64。

~~~text
移开后 RestoreTime 共 28 组，错 0 组
test result: ok. 186 passed; 0 failed; 5 ignored; 0 measured; 1324 filtered out; finished in 6.57s
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 1507 filtered out; finished in 0.26s
~~~

## 还要验

最后一次查事件、认临时名和删除之间仍可能有新写入或换件。映射写入、外接盘和网络卷的事件、时间精度未验。
占号过多、盘满或不能独占改名时仍有[原来的留存限制](save-copies.md)。没复测其他类型的并发存盘、真实跨进程、断电或应用。
未跑全仓。跳过另起系统进程的 what_a_dead_process_left_aside_goes_back。普通库会查系统卷，客体会查树外字体，留外验。
真机题只在本机双编，尚无 Windows 答卷。以下命令在有 rt、timeout、两套 MinGW-w64 的独立 APFS 工作树根用普通用户跑。
比较两种客体的 folder-writer/ 与同位数真机结果，并看 save、swap 跨进程分数。组合命令只查语法和 ShellCheck。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/folder-writer.XXXXXXXX")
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
            files::tests::link_parent:: files::tests::open_parent:: files::tests::protect_open:: files::tests::cross_volume:: \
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
    "$arch-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/two-files/folder-writer.c -o "$exe" -lntdll
    mkdir "$work/$arch"
    (cd "$work/$arch" && KEAINIE_HOME="$work/$arch" timeout --foreground -k 5 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe")
done
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$base" "$PWD/rt" "$work/small" \
    rename.c two-files/posix.c two-files/corners.c two-files/save.c swap.c
~~~
