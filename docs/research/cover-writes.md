# 普通覆盖时保住从旧句柄写进来的稿件（B141⑭）

Server 2025 的 [SV/writing_7_MoveFileEx 和 writing_7_posix](../../tools/nt-answers/two-files/save.windows-2025.txt)
在 doc 打开写句柄，允许共享读、写和删除。普通移动答 5，之后写入的 later 留在 doc 上。显式 POSIX 替换成功，
旧句柄还能写，doc 只读出 new。[Rename/open_1、open_3](../../tools/nt-answers/rename/windows-2025.tsv)
及 [link_open_target_replace、link2_ex_open_target_posix](../../tools/nt-answers/windows/windows-2025.tsv) 也区分普通和 POSIX。
[RC/saving_together](../../tools/nt-answers/two-files/race.windows-2025.txt) 没有正名空缺或读到半份。另名删除和写入的组合见[补题](questions-for-windows.md#self-d-124b141⑭)，未据此改 Windows 答法。

## 这次保住的是哪一份

Mac 上的编辑器先打开 doc，底座的共享表看不到。Windows 程序拿 tmp 改名或建硬链接盖 doc。
最后一次核对完 doc，到覆盖刚结束这段时间里，编辑器仍可经先前打开的描述符写入。
即使 tmp 和 doc 的名字、文件号都没认错，doc 的旧文件也可能失去最后一个名字，关掉就再也读不回刚写的内容。

沿用[盖错后留副本](save-copies.md)和 [ADR 0375](../adr/0375-rename-parent.md)。副本是 Mac 端的补救，真机答卷没有规定副本名。
和[目录盖文件](aside-writes.md)不同，这里仍用一次改名完成覆盖。既不先移走 doc，也不在覆盖后把 doc 搬回来。

- 据 Apple openat(2)、fstat(2)、kqueue(2)，在文件号固定的盘上，[普通改名及硬链接覆盖](../../base/crates/host/src/files/moves.rs)先开着目标本身，不跟符号链接。只给常规文件[登记](../../base/crates/host/src/files/moves/writes.rs) NOTE_WRITE 和 NOTE_EXTEND。
  复用原来改名时为盖错准备的只读描述符。刚开即改和硬链接覆盖原先没开，现在多开一个。队列另用一个描述符，单独登记，不从名字表取消息。
- 本机用临时文件单独听写、追加、删除、改名、属性和链接数。仅用另一份覆盖，事件位为 0x1。等长写后覆盖或覆盖后等长写为 0x3，截短后覆盖和仅改权限后覆盖同为 0x9。故另比长度和写入时间，权限变化本身不作写入。等长写再恢复时间靠写事件识别。
- 覆盖成功后，按原描述符查到链接数为零、且内容可能变过才留副本。用零超时取事件。听到变化或取事件出错时按 Apple clonefile(2)，用 fclonefileat 克隆到改名时开着的父目录，已有二号就试三号。与盖错补救同时命中也只留一次。
- 仍有别名能读到新内容，不另存。普通覆盖仍查占用，显式 POSIX 替换沿用旧行为。没有改变空名、目录、合并同一文件的两个硬链接名或跨卷复制的处理。

## 实盘回放

起点 813207c3b。[宿主题](../../base/crates/host/src/files/moves/aside_writes.rs)在同一线程排好写入动作，在最后一次目标核对之后、系统改名前或刚返回时执行。
每路 2 个时点 × 5 种操作（只读、等长写、等长写再恢复写入时间、追加、截短）× 同目录或跨目录 × 3 种名字（只有正名、另名保留、经另名操作后删另名）。
普通改名和建链接走宿主上层入口。刚开即改直接给改名层一个只要 DELETE 的未查询句柄，延长测试时限，固定走这一支。
逐组查正名内容及文件号、源名、链接数、原有二号副本、三号副本内容及独立文件号、另名和目录项总数。这些是指定时序下的错数，不代表实际发生率。

| 入口 | aarch64 修前 | aarch64 修后 | x86_64 修后 |
|---|---:|---:|---:|
| 普通改名 | 32/60 | 0/60 | 0/60 |
| 刚开即改 | 32/60 | 0/60 | 0/60 |
| 硬链接覆盖 | 32/60 | 0/60 | 0/60 |

修前每路都是四种改写且没有另名留下时丢稿。另测两路覆盖时同时换掉父目录，新副本跟原目录。
从底座打开写句柄后普通覆盖答 ACCESS_DENIED，显式 POSIX 覆盖可从旧句柄读回 old+，正名为 ours，没有副本。

~~~text
Fresh 覆盖前 RestoreTime 跨目录=false 另名=None 留稿=None
覆盖 Fresh 共 60 组，错 32 组
覆盖 Link 共 60 组，错 32 组
覆盖 Rename 共 60 组，错 32 组
~~~

## 成本和限制

aarch64 调试版，修前也有相同的预排入口，计时时不安排写者。交替六对，偶数轮先跑修后。
[改名](../../base/crates/host/src/files/tests/rename_retry.rs)每组 48 次，[硬链接](../../base/crates/host/src/files/tests/link_parent.rs)每组 100 次，七组取每次平均耗时的中位数。单位为纳秒。

| 操作 | 修前六轮 | 修后六轮 | 六轮中位数 | 变化 |
|---|---|---|---|---:|
| 新建硬链接 | 410356、405793、397436、416902、441482、445726 | 413652、398003、399875、407689、454990、437790 | 413629.0 → 410670.5 | -0.7% |
| 硬链接覆盖 | 845205、841400、852932、881032、987746、943155 | 885350、886732、877385、898517、954701、987525 | 866982.0 → 892624.5 | +3.0% |
| 同目录覆盖 | 198116、194226、191890、208069、252987、246545 | 222088、230615、220487、218963、240904、287362 | 203092.5 → 226351.5 | +11.5% |
| 同目录空名 | 112642、114095、116050、124188、129627、119718 | 116853、124756、117842、110052、123324、127597 | 117884.0 → 120583.0 | +2.3% |
| 跨目录覆盖 | 264962、265421、258357、309849、323610、295571 | 288565、288767、297278、290946、329669、423547 | 280496.0 → 294112.0 | +4.9% |
| 跨目录空名 | 201076、200772、192756、215978、224245、207239 | 201793、198031、204367、196825、241739、220748 | 204157.5 → 203080.0 | -0.5% |

同目录普通覆盖中位多约 23 微秒。没有另一个写者时也要登记和查事件。空名是对照，未加监听。各轮有波动，没有量实际应用或发生冲突时的克隆用时。

- 最后一次检查后仍能继续写，克隆只是当时的一份快照。目标在末次核对后换成另一文件时，开着的描述符也找不回那一份。若另名在检查后才消失，仍可能丢稿。
- Apple mmap(2)、msync(2)。单独用临时文件做四次 MAP_SHARED 等长写，分别在覆盖前后写，查 NOTE_WRITE、NOTE_EXTEND 和写入时间。两次没刷时旧描述符都读到 new，但没有事件，时间也没变。两次 MS_SYNC 都有事件且时间已变。这只量了系统提示，**未刷的映射改写可能漏掉**。
- 后来[监听准备失败](cover-watch.md)时停在改名前，缺读权限仍按原规则。只改写入时间、取事件失败可能多留副本。盘满、无法克隆和候选号用尽都可能留不下副本。文件号不固定的盘未启用。
- 没跑真实跨进程、断电、外盘、实际应用或全仓。未跑另起系统进程的 what_a_dead_process_left_aside_goes_back、查系统卷的集成测试和会访问树外字体的客体。补题仅双编，没有真 Windows 答卷。

## 复验

根和底座格式、底座两架构全目标 Clippy 禁警告通过。每架构另跑五轮移开和直接覆盖的 13 项。以下节选自 x86_64。

~~~text
test files::moves::aside_writes::cover_link ... 覆盖 Link 共 60 组，错 0 组
test result: ok. 191 passed; 0 failed; 5 ignored; 0 measured; 1335 filtered out; finished in 6.55s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 1526 filtered out; finished in 4.50s
test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 1231 filtered out; finished in 0.00s
~~~

沙盒外用有 rt、timeout 和两种 MinGW-w64 的独立 APFS 工作树，在根目录复跑。比两种位数的 cover-writer/ 与对应真机卷，查 save 和 swap 的跨进程结果。
组合命令只检查过 Bash 语法和 ShellCheck。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/cover-writer.XXXXXXXX")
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
    "$arch-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/two-files/cover-writer.c -o "$exe" -lntdll
    mkdir "$work/$arch"
    (cd "$work/$arch" && KEAINIE_HOME="$work/$arch" timeout --foreground -k 5 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe")
done
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$base" "$PWD/rt" "$work/small" \
    rename.c two-files/posix.c two-files/corners.c two-files/save.c swap.c
~~~
