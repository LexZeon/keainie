# 清空文件前原稿被移成备份（B141⑧）

据 Server 2025 的 [NtCreateFile](../../tools/nt-answers/windows/windows-2025.tsv)，覆盖已有文件会清空，缺名时三种处置的结果不同，
共享冲突时保留原文。[SV/read_7_to_bak](../../tools/nt-answers/two-files/save.windows-2025.txt) 里原稿移成备份，再给原名写新稿，
关完句柄两份内容也都在。[Swap/open、create](../../tools/nt-answers/swap/windows-2025.tsv) 按目录句柄操作，目录改名也跟着它。
下面摘的是原卷。Mac 端拿到描述符后再截短，两步之间的保护是宿主的处理，这几题没有指定中途改名的先后。

~~~text
NtCreateFile/overwrite_missing	C0000034
NtCreateFile/overwrite_empties	00000000 info=3 text=
NtCreateFile/share_read_then_overwrite	C0000043 text=0123456789abcdef
SV/read_7_to_bak	0,0 doc=new bak=old closed doc=new bak=old
~~~

## 错在什么时候

从 02e6509b2 起。[上次](protect-open.md)查了开到的文件号和保护属性。这次看共享方式已经查过，即将按描述符清空的那一刻。
例如程序要覆盖 doc，Mac 端把 doc 改成 old，另写一份 doc。Apple rename(2)、ftruncate(2) 规定原描述符仍指向同一个文件。
原稿有写权限，属性复核通过，结果 old 反而空了。若还要求关时删除，old 可能连名字也留不住。底座的改名计数看不见外面的操作。

[打开已有文件](../../base/crates/host/src/files.rs)时只在普通文件要清空的分支加检查。

- 从已打开的文件复核属性后，用同一次 fstat 的设备号和文件号比名字。按 Apple fstatat(2)，环境盘沿用已经解开的路径，禁止再经过链接，普通盘按打开时的办法查。没有固定文件号的盘，查名后再比一次原描述符。
- 有 RootDirectory 的按原目录句柄查。程序给了完整路径，底座为登记 DELETE 临时固定了目录的，两处都要对上。只认固定目录会清空整个移走的备份目录里的文件。
- 文件号不同、名字消失、上层变成普通文件或遇到不许走的链接，就撤掉这次登记和共享，交给 [NtCreateFile](../../base/crates/host/src/calls.rs) 已有的限次循环从头找。其他查名错误报给调用方。重试仍按新目标的种类、属性、共享方式和程序给的处置办，可写新稿仍可能被覆盖。
- 不改打开链接本身时[换成空文件](empty-link.md)的处理，不替程序保留一份额外副本，不改变拿到句柄后的写入和截短。

## 本机回放

[宿主题](../../base/crates/host/src/files/tests/overwrite_name.rs)在本线程查完共享、复核属性前做真实改名，不借系统事件的快慢定时。整路径或目录句柄、环境盘或普通盘、直达或经链接、普通写或加 DELETE 或再加关时删除，共 24 种开法。
把 doc 移成 old，正名留空或放入可写文件、只读文件、符号链接、目录，各试一遍。查首次打开有没有要求重找、备份文件号、内容、共享登记、另一个文件和新名字。可写和只读的再按原请求试一次。

~~~text
移成备份 120 组，错 120 组，首错 Some((Missing, false, false, false, false, false, Ok(true), Some("")))
整路径上层换位 6 组，错 4 组 [(true, true, false, Ok(true), Some("")), (true, true, true, Ok(true), None), (false, true, false, Ok(true), Some("")), (false, true, true, Ok(true), None)]
~~~

第一行是 aarch64 改前。第二行是第一版只核对打开时目录，另把整个父目录改名时的结果。四组都带 DELETE，关时删除的两组备份没了。
定稿两架构分别再跑五轮，下面是其中一次。固定时序的错数不能当成日常发生率。

~~~text
test files::tests::overwrite_name::moved_to_backup ... 移成备份 120 组，错 0 组
test files::tests::overwrite_name::whole_path_moved_to_backup ... 整路径上层换位 6 组，错 0 组 []
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 1415 filtered out; finished in 0.12s
~~~

另测同一文件用硬链接补回正名、目录句柄下整目录改名，四组仍清空原文件，移入的邻居原样。换入指向独占文件的链接，第二次查共享拒绝，放开后才清空。
两架构各过宿主 91 项，忽略的满表 3 项分家单跑、手动计时 4 项另过，NT 文件和共享各 21 项过。

## 代价和余项

用[打开计时](../../base/crates/host/src/files/tests/protect_open.rs)在 aarch64 调试版交替六对，偶数轮先跑定稿。每轮七组，各 500 次，取每次平均纳秒的中位数。
改前也编入同一时点的测试入口，计时时没有安排换件。普通覆盖是查名、打开、清空空文件和关闭，关时删除不清空、含重建，是对照。

| 操作 | 改前六轮 | 定稿六轮 | 六轮中位数 | 变化 |
|---|---|---|---:|---:|
| 普通覆盖 | 49515、51068、50384、50158、49853、50575 | 52081、53844、52706、52085、52436、52309 | 50271 → 52372.5 | +4.18% |
| 关时删除 | 159277、163338、158710、160656、157952、159390 | 161720、162210、158662、158714、159167、158896 | 159333.5 → 159031.5 | −0.19% |

最后一次查名到 ftruncate 之间仍能改名。原地写、换走又换回同一文件、只改上游链接但已解开的目标还在，都可能通过检查。
按名覆盖映射着的文件后来照[真机答案](questions-for-windows.md#self-d-093b200)拒绝。本次的[目录改名组合题](questions-for-windows.md#self-d-125b141⑧)只用 MinGW-w64 双编，未据此更改 Windows 返回值。

## 沙盒外复测

在有匹配 rt、timeout 和两套 MinGW-w64 的独立 APFS 验收树根运行。集成测试会查系统卷，客体启动会找树外字体，留在外面跑。
另在非固定文件号的测试卷和真实编辑器并发保留备份的场景复核。组合题输出保存在终端，和 NTFS 原卷逐行比。整段只验过语法和 ShellCheck。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/overwrite-name.XXXXXXXX")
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
            files::tests::overwrite_name:: files::tests::protect_open:: files::tests::empty_link:: \
            files::tests::open_parent:: files::tests::cover_check:: files::tests::section_size:: \
            files::names:: files::within:: files::tests::an_empty_file_ files::tests::a_link_to_one_of_ \
            files::tests::reading_an_existing_file_ files::tests::nobody_slips_ files::tests::delete_on_close_ \
            files::tests::an_open_waits_for_ files::tests::a_name_found_ files::tests::a_newcomer_ \
            files::tests::a_disposed_file_ files::tests::a_delete_on_close_
        for item in overwrite section link; do
            KEAINIE_HOME="$TMPDIR/$item-$arch" cargo test "${args[@]}" -p base-host --lib -- \
                --ignored --test-threads=1 "files::tests::section_size::${item}_record_exhaustion"
        done
        cargo test "${args[@]}" -p base-host --lib -- --ignored --test-threads=1 --nocapture \
            files::tests::section_size::section_size_cost files::tests::section_size::writing_cost \
            files::tests::open_parent::cost files::tests::protect_open::opening_cost
        cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 file::tests:: share::tests::
        cargo test "${args[@]}" -p base-host --test symlinks -- --test-threads=1 \
            files_edges_normal_overwrite read_only_belongs_to_the_link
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
    "$arch-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/two-files/overwrite-name.c -o "$exe" -lntdll
    mkdir "$work/$arch"
    (cd "$work/$arch" && KEAINIE_HOME="$work/$arch" timeout --foreground -k 5 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe")
done
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$base" "$PWD/rt" "$work/small" \
    linkroot.c rename.c two-files/save.c two-files/posix.c swap.c
~~~
