# 写入成功，关掉后却找不到稿件（B141⑧）

据 [Server 2025 的并发答卷](../../tools/nt-answers/two-files/race.windows-2025.txt)，
[一个进程读写打开 doc，另一个反复覆盖或删它](../../tools/nt-answers/two-files/race.c)。
前者只共享读写，开成后写一个字节。原卷里没有一次失去名字，也没有一次从同名读到另一份文件号。
[新建题](../../tools/nt-answers/windows/windows-2025.tsv)另给了重查时该按什么处置办。

~~~text
RC/opened_while_replaced	unnamed=0 other=0
RC/opened_while_deleted	unnamed=0 other=0
NtCreateFile/full_create_existing	C0000035 handle=untouched iosb_untouched=1
NtCreateFile/full_open_missing	C0000034 handle=untouched iosb_untouched=1
NtCreateFile/open_if_keeps	00000000 info=1 text=abc
NtCreateFile/overwrite_if_empties	00000000 info=3 text=
~~~

## 哪一步丢了

从 805968e97 起。Apple unlink(2)、rename(2)、fstat(2) 说明，文件失去最后一个名字以后，已经打开的描述符还能用，链接数是零。
Mac 程序不记底座的改名次数。在底座开完文件到交出句柄之间，Mac 程序把它删了或用另一份稿盖住，
即使底座已经登记了不许共享删除，原来仍可能交出指向无名文件的写句柄。写进去也答成功，最后关掉就没了。

[宿主打开和新建](../../base/crates/host/src/files.rs)仍先登记、查共享、等底座正在动的名字。
等完从原描述符取链接数，不凭原路径判断。普通文件新建时，即使底座没记到改名也查。
普通文件写开或追加而不要求先清空时也查。零个名字就退掉登记和共享，交还[原来的限次重试](../../base/crates/host/src/calls.rs)。
新建沿用内部的名字冲突，打开已有文件沿用要求重找的空结果。重查按 [ADR 0168](../adr/0168-create-files.md) 的处置表走。
已经清空的不能据此再清一次，仍在[截短前查名](overwrite-name.md)。只读打开、目录和交给程序以后的操作没改。

## 实盘回放

[宿主题](../../base/crates/host/src/files/tests/orphan.rs)让本线程用 Mac 接口在打开之后登记之前、查完共享之后各做一次操作。
整路径和目录句柄、带不带关时删都测。查首次返回、描述符的链接数、写入结果、关后共享登记和剩余文件内容。
以下为 aarch64 修前，首错末尾的 0 是名字数，Ok(()) 是写入结果。

~~~text
Create [Unlink, Replace] 共 16 组，错 16 组，首错 Some((Unlink, false, false, false, Ok(true), Some((0, Ok(())))))
Write [Unlink, Replace] 共 16 组，错 12 组，首错 Some((Unlink, false, false, false, Ok(true), Some((0, Ok(())))))
Append [Unlink, Replace] 共 16 组，错 12 组，首错 Some((Unlink, false, false, false, Ok(true), Some((0, Ok(())))))
~~~

另有 48 组把文件改名、或建硬链接再删原名。首次对照误以为都要一次打开成功，Write 错 4 组。
按[记名规矩 4](../../base/crates/host/src/files/names.rs)，带删除权开已有文件，登记前原名已失应该重找。改了这项预期。
其余已能跟着原文件走的仍可写，没因改名多建一份。定稿两种架构各 96 组全过。

[系统调用题](../../base/crates/host/src/calls/orphan.rs)从 NtCreateFile 和 NtOpenFile 的宿主入口问 14 组。
失败时句柄和状态块保持全一，成功时查做了什么，再用 NtWriteFile 写 OK，NtClose 后从 Mac 读回。
对换入的 other，只开已有件得到 OKher，要求覆盖才得到 OK。处置 None 是 NtOpenFile，按并发原卷共享读写。
下面摘自 aarch64。

~~~text
已有=false 处置=Some(2) 换稿=true 答 C0000035 info=18446744073709551615
已有=false 处置=Some(3) 换稿=true 答 00000000 info=1
已有=false 处置=Some(5) 换稿=true 答 00000000 info=3
已有=true 处置=None 换稿=false 答 C0000034 info=18446744073709551615
已有=true 处置=None 换稿=true 答 00000000 info=1
~~~

## 开销和边界

调试版 aarch64，先修前再修后，各起五次测试。每次七批，每批 300 次，先取批中位再取五次中位。单位为纳秒。
新建从给定目录建普通文件、关掉、删掉，写开和追加从盘符查名到关掉，不写数据。两轮都没安排删名或换稿。

| 操作 | 修前五次 | 修后五次 | 中位 |
|---|---|---|---|
| 新建 | 90478 89029 97033 89696 90537 | 88626 90463 86531 90572 92202 | 90478 → 90463 |
| 写开 | 44263 42212 55132 47908 44240 | 44436 44358 44342 44708 45037 | 44263 → 44436 |
| 追加 | 44287 45695 49832 46419 44630 | 44309 44407 43968 43567 42184 | 45695 → 43968 |

多一次 fstat，几组时间重叠，不能据此说有提速。没量实际应用。
本轮只防交出句柄前能看到的零链接。保留硬链接、原稿另存到其他名字，或最后一次 fstat 之后再动，仍可能写不到预想的路径。
没有固定文件号的盘删了仍可能报一个链接，见 MacFile::disk_standard。重查时原请求允许覆盖或关时删除的，仍能覆盖或删除换入的稿件。
回放用一个进程，不能从固定时机的错数推断实际概率。没验真实跨进程、外盘或断电。

## 沙盒外复跑

在有 rt、timeout、两套 MinGW-w64 的独立 APFS 验收树根执行。单测按手上文件查卷。
满表题要各自的新家，首次和计时题合跑，五项都停在测试家检查，分开后通过。
集成测试会查系统卷，客体还会找树外字体，跨进程卷留在沙盒外。组合脚本只查了 bash 语法和 ShellCheck。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/open-removed.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_RT="$PWD/rt"
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/trash"
(
    cd base
    checks=(
        calls::orphan:: files::tests::orphan:: files::tests::open_parent:: files::tests::open_writer::
        files::tests::overwrite_name:: files::tests::protect_open:: files::tests::empty_link:: files::tests::redirect::
        files::tests::section_size:: files::names:: files::within:: files::nolinks::
        files::tests::an_open_waits_for_the_rename_under_way files::tests::a_name_that_keeps_changing_is_asked_again
        files::tests::opened_files_stay_out_of_child_processes files::tests::new_files_take_the_given_attributes
        files::tests::a_disposed_file_is_pending_until_its_last_open_closes files::tests::delete_on_close_
        files::tests::deleting_follows_batch_53 files::tests::deleting_belongs_to_the_name
        files::tests::a_posix_rename_replaces_what_is_open files::tests::deleting_on_close_never_takes_a_newcomer
        files::tests::a_late_writer_keeps_its_name files::tests::a_name_found_just_before_it_was_deleted_is_gone
        files::tests::a_file_open_in_another_process_is_not_replaced files::tests::rename_rechecks_open_draft
        files::tests::link_rechecks_open_draft files::tests::a_move_takes_along_what_other_processes_have
    )
    for arch in aarch64 x86_64; do
        args=(--locked -j 3 --target "$arch-apple-darwin")
        cargo clippy "${args[@]}" --all-targets -- -D warnings
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --nocapture "${checks[@]}"
        cargo test "${args[@]}" -p base-host --lib -- --ignored --skip record_exhaustion --skip full_names_ --test-threads=1 --nocapture "${checks[@]}"
        for q in full_names_writer full_names_link link_record_exhaustion overwrite_record_exhaustion section_record_exhaustion; do
            fresh=$(mktemp -d "$work/room.XXXXXX")
            KEAINIE_HOME="$fresh" cargo test "${args[@]}" -p base-host --lib -- "$q" --ignored --test-threads=1
            rm -r "${fresh:?}"
        done
        cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 file::tests:: share::tests::
        cargo test "${args[@]}" -p base-host --test symlinks -- --test-threads=1 \
            opening_while_the_names_change deleting_follows_the_name_it_was_opened_by opening_the_name_left_is_another_name
    done
    cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh \
    "$work/bin/keainie-base" "$PWD/rt" "$work/small" two-files/race.c two-files/save.c two-files/posix.c
~~~
