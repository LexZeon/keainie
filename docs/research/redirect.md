# 打开文件后符号链接换了方向（B141⑧）

据 Server 2025 的 [Linkroot](../../tools/nt-answers/linkroot/windows-2025.tsv)，整路径和相对路径都能经链接操作那一头的文件。
[Swap/open](../../tools/nt-answers/swap/windows-2025.tsv) 用的是目录句柄，原目录改名后仍认原目录。
[NtCreateFile](../../tools/nt-answers/windows/windows-2025.tsv) 覆盖已有文件会清空，共享冲突不能清空。原卷摘录如下。

~~~text
Linkroot/whole_delete_file_link	00000000 F=no LF=link
Linkroot/below_delete_mid	00000000 D\in=no
Linkroot/below_delete_read_only_link	c0000121 R="read only" LR=link
NtCreateFile/overwrite_empties	00000000 info=3 text=
NtCreateFile/share_read_then_overwrite	C0000043 text=0123456789abcdef
~~~

## 原稿没动，为什么也会丢

从 679250544 起。[前一轮](overwrite-name.md)解决的是 doc 被移到备份名。这次有两份文件 old/doc 和 new/doc，
程序经 via/doc 打开，via 指向 old。Mac 上的程序把 via 换成指向 new 的链接，old/doc 还在原处。
据 Apple openat(2)、rename(2)、ftruncate(2)，原描述符仍能清空 old/doc。按原目录复查 old/doc 的文件号也能对上。
如果还要求最后关闭时删除，原稿连名字都可能留不住。两个 doc 是同一文件的硬链接时，写哪一头都会改内容，但不能删错名字。

这里处理的是 Mac 端从查名到截短或登记关时删之间的变动，真机原卷没有给出中途换向的时序。
[补题](questions-for-windows.md#self-d-126b141⑧)另问顺序做时两个名字各剩什么，尚无答卷。

## 宿主怎么认

- [按目录句柄走](../../base/crates/host/src/files/within.rs)时，先禁止跟链接打开中间路径。遇到 ELOOP，允许跟过去且第二次打开成功才记下经过链接。分大小写盘逐段找的，各段合起来记。末段和多重链接沿用原有记录。
- [整路径](../../base/crates/host/src/files.rs)在环境盘上解开链接时也记下经过上层链接。普通盘上要删除的在固定父目录时记下原路径，只清空的已有原路径复核。
- [NtCreateFile、NtDeleteFile](../../base/crates/host/src/calls.rs)借原请求给打开过程。查完共享，若要清空或关时删除普通文件，经链接的再从原盘符或 RootDirectory 找一次。重查只作核对，不按重查来的路径写。找不到、换了文件或新位置受保护，撤掉本次登记，交还原有的限次重试。重查通过后仍复核描述符的属性，截短前仍检查原名。
- 关时删按 [ADR 0254](../adr/0254-hard-links-and-delete-per-name.md) 区分硬链接名。第一版总要父目录号和末段名一致，旧题 [through_link_or_itself](../../base/crates/host/src/files/tests/open_parent.rs) 失败。目录搬走、另一个硬链接占回原路径时，重试会删换进来的名字。按 [ADR 0375](../adr/0375-rename-parent.md)，整路径解出来仍是同一路径和同一文件，继续用固定的父目录。相对路径从原句柄查，不能靠原先的路径字符串认。

## 实盘回放

[宿主题](../../base/crates/host/src/files/tests/redirect.rs) 在同一线程查完共享后只改一次链接。末段相对链接、绝对链接、两段链接、上层目录链接、上层和末段都有链接共五种。
每种交叉整路径或目录句柄、环境盘或普通盘。独立文件试普通覆盖、加删除权、再加关时删、只关时删。硬链接试两种关时删。
先核对第一次要求重找、原稿内容、文件号、链接数和共享登记，再重试，核对实际清空或删除的名字。只关时删走 open_once。

~~~text
链接换向 硬链接=false 共 80 组，错 65 组，首错 Some((Leaf, false, false, false, true, true, Ok(true), None))
链接换向 硬链接=true 共 40 组，错 40 组，首错 Some((Leaf, false, false, true, true, true, Ok(true), None))
~~~

以上为 aarch64 修前。首错依次是链接形式、相对路径、环境盘、清空、删除权、关时删、是否交出句柄和旧稿。另有同目录不同硬链接名 2 组、断链和只读 4 组、根目录句柄跟着改名 6 组。

第一版扩大回归时 aarch64 答 `open_parent::through_link_or_itself ... Error: Kind(NotFound)`。上面那项整路径修正后，原题保持不动，定稿双架构各过。
修前只关时删和覆盖一样直接调查名与打开两步，定稿单独走 open_once。双架构各五轮换向题，下面摘自一轮和同架构的回归汇总。固定时机的错数不能折算成平时丢稿的概率。

~~~text
test files::tests::open_parent::through_link_or_itself ... ok
test files::tests::redirect::other_file ... 链接换向 硬链接=false 共 80 组，错 0 组，首错 None
test files::tests::redirect::other_name ... 链接换向 硬链接=true 共 40 组，错 0 组，首错 None
test result: ok. 96 passed; 0 failed; 8 ignored; 0 measured; 1322 filtered out; finished in 6.66s
test result: ok. 96 passed; 0 failed; 8 ignored; 0 measured; 1440 filtered out; finished in 6.98s
~~~

两架构分别另跑满表 3 项、计时 5 项、链接与删除补测 8 项、NT 文件与共享 21 项，全过。根与底座格式、底座两架构全目标 Clippy 禁警告通过。

## 代价

aarch64 调试版，环境盘，同一空文件反复查名、覆盖、关句柄。改前只加测试和换向时机，改后用定稿，计时时没有安排换向。六对交替先后，每轮七批，每批 300 次。表中每次微秒数取每轮中位数的中位数。

| 打开方式 | 改前 | 定稿 | 变化 |
|---|---:|---:|---:|
| 整路径直达 | 56.69 | 56.90 | +0.37% |
| 整路径经目录链接 | 82.70 | 114.66 | +38.65% |
| 按目录句柄经目录链接 | 81.04 | 112.42 | +38.72% |

直达没有重走路径，两边测值重叠。经目录链接多查一次，每次多约 31～32 微秒。未量真实软件或发布版。

## 边界和沙盒外复测

末次核对与改动之间仍能换件。换向后重新打开遇到可写的新目标，仍会按原请求清空或删它。硬链接共用内容，保留名字不代表保留旧字节。
未改替换符号链接本身、目录删除、收到句柄以后的写入和改名。非固定文件号盘、跨进程换向和真正应用待验。

在有 rt、timeout、两种 MinGW-w64 的独立 APFS 验收树根跑。这里先复跑相关单测，再跑会查系统卷的集成测试和会查树外字体的客体题。组合命令只查了 bash 语法和 ShellCheck。
Windows 上另按[问题单](questions-for-windows.md#self-d-126b141⑧)取答，新 C 题本机仅双编通过。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/redirect.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_RT="$PWD/rt"
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/trash"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--locked -j 3 --target "$arch-apple-darwin")
        cargo clippy "${args[@]}" --all-targets -- -D warnings
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --nocapture \
            files::tests::redirect:: files::tests::overwrite_name:: files::tests::protect_open:: \
            files::tests::open_parent:: files::tests::empty_link:: files::within:: files::names::
        cargo test "${args[@]}" -p base-host --lib -- --ignored --test-threads=1 --nocapture files::tests::redirect::cost
        cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 file::tests:: share::tests::
        cargo test "${args[@]}" -p base-host --test symlinks -- --test-threads=1 \
            ordinary_use_still_follows_links files_edges_normal_overwrite read_only_belongs_to_the_link
    done
    cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh \
    "$work/bin/keainie-base" "$PWD/rt" "$work/small" linkroot.c two-files/save.c two-files/posix.c swap.c
~~~
