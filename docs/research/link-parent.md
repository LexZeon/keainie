# 建硬链接时换父目录（B141⑭）

Server 2025 [原生卷](../../tools/nt-answers/windows/windows-2025.tsv)和 [32 位卷](../../tools/nt-answers/windows32/windows-2025.tsv)的
link_then_rename 建完链接后再从原句柄改名，结尾是 `mx=- my=X mz=X`。dispose2_link_a 设删除后关原句柄，结尾是 `mx=- my=X`。
[Swap](../../tools/nt-answers/swap/windows-2025.tsv) 用目录句柄建硬链接，线程和进程两组 hard_link 的错数都是 0。
沿用 [ADR 0254](../adr/0254-hard-links-and-delete-per-name.md)、[ADR 0375](../adr/0375-rename-parent.md)，建名、收尾要在同一目录，原句柄仍指原来打开的名字。

## 为什么会动错

在 [宿主回归题](../../base/crates/host/src/files/tests/link_parent.rs) 中，把 src 搬成 moved，另把 other 搬成 src。
以下两次在 linkat 刚成功、还没查新名时换位。原稿是 src/tmp，目标 src/doc 原来空着。换进来的目录自己有 tmp 和 doc 两个名字，指向同一个文件。

- 两个目录稿子不同。旧代码按整路径查到换进来的 doc，它和换进来的 tmp 同号，符合「给别的文件多建了一个名字」的收回条件。
  于是删掉它，再试一次，把自己的稿子放到了邻居的 doc 上。返回成功，两个目录都多了指向原稿的链接。
- 四个名字同号。新名核对通过，但重记原句柄时也走旧路径。再用原句柄改名或关时删，消失的是换进来的 tmp。
  目标原先有旧稿时，虽然临时链接已在打开的目录里，原句柄仍会记错。

从 621321fdf 起，2026-12-29，aarch64 修前输出节选。头一行两个文件号不同，第二行同号但 tmp 已没了。

~~~text
邻居=[Some((16777230, 293111309)), Some((16777230, 293111308))] 应留=(16777230, 293111309)
邻居=[None, Some((16777230, 293111341))] 应留=(16777230, 293111341)
test result: FAILED. 1 passed; 6 failed; 0 ignored; 0 measured; 1309 filtered out; finished in 1.16s
~~~

## 怎么改

- 按 Apple openat(2)、linkat(2)，[建链接](../../base/crates/host/src/files.rs)时为整路径目标打开父目录，沿途不跟链接。
  已有目录句柄就借用。能核对卷号和目录号时先核对，换了就重认，仍限 16 次。查目标、给目录记属性、建名、撤销和重试都用它。放锁后按该目录报告新名。
- 源目录也开着，核对末段后一直留到[重记原名](../../base/crates/host/src/files/names.rs)。同一文件另外开着的名字也要认准父目录。
  有固定文件号时，旧路径上看到的目录号不合，就在原目录里找。改名和删除也共用这一步。没有固定号的盘仍沿用原先的路径判断。
- 两头都只留到这次操作结束。目录里的末段单独换人，尤其是最后一次核对后才换，仍有空当。这里没有推断 Windows 同时收到两个整路径时先解析哪一头，另有[真机题](questions-for-windows.md#self-d-115b141⑭)。

## 实测

实际目录中，按当前线程预排在 linkat 前或后换位。各组交叉目标空名或覆盖、邻居同号或独立稿、原句柄再次改名或关时删。
检查返回值、原句柄路径、两边的设备号和文件号、目录项数。错误包含误报重名、建成后报错、错认句柄、改错和删错名。

| 换走哪个目录 | aarch64 修前错组（建前、建后） | aarch64 修后 | x86_64 修后 |
|---|---|---|---|
| 两头同一个 | 8/8、6/8 | 0/8、0/8 | 0/8、0/8 |
| 只有源 | 4/8、4/8 | 0/8、0/8 | 0/8、0/8 |
| 只有目标 | 4/8、2/8 | 0/8、0/8 | 0/8、0/8 |

另核三组。第三个目录里另开的别名关时只删原项。搬走的目录里又换只读稿时拒绝，0x41 重试成功。
提前换入同名空目录时拒用，带系统位的源建链接后在目标目录有子项记号，按名读到系统位。
两架构各跑一遍宿主相关测试和 NT 文件、共享测试。三项手动计时中只另跑这次的 elapsed。新增九项各架构另跑十轮。

~~~text
整路径源 128 次，成功 128，核对不符 0
test result: ok. 145 passed; 0 failed; 3 ignored
test result: ok. 21 passed; 0 failed; 0 ignored
test result: ok. 9 passed; 0 failed; 1 ignored
~~~

调试版同一源建 100 个链接，含按名查目标，不计预建旧稿和事后清理，七批取每次的中位纳秒。
aarch64 新建 422768→399197，覆盖 873485→822769。x86_64 只量定稿，新建 386658，覆盖 798103。两轮负载不同，不据此推算真实软件的速度。
没有实测外盘、跨进程、真实编辑器、Windows 新题或同时换目录的发生率。客体启动会查工作树外的卷和字体，留集成环境验。

## 沙盒外复测

在有 rt、MinGW-w64 两套编译器、timeout 和空 target-cx 的独立 APFS 工作树根跑。小题看原底，另看两份 --link 的 other 和 detail。
真机另按问题页在 NTFS 上运行。下面组合命令本轮只核语法。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/link-parent.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/trash"
(
    cd base
    cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host
    for arch in aarch64 x86_64; do
        args=(--locked -j 3 --target "$arch-apple-darwin")
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --nocapture \
            files::tests::link_parent:: files::tests::open_parent:: files::tests::cross_volume:: \
            files::tests::link_rechecks_ files::tests::replace_retry:: files::tests::links_are_made_by_class_11 \
            files::tests::link_flags_replace_open_and_read_only_targets files::tests::listings_see_the_records \
            files::tests::another_link_moved_onto_the_name_is_not_deleted files::tests::a_link_to_one_of_several_names_leads_to_that_one \
            files::tests::drives_given_by_the_environment_are_all_a_program_sees files::moves:: files::nolinks:: \
            files::names:: files::within:: watch::tests::a_hard_link_in_a_subfolder_has_a_new_name
        cargo test "${args[@]}" -p base-nt --lib -- file::tests:: share::tests:: --test-threads=1
        cargo test "${args[@]}" -p base-host --lib -- files::tests::link_parent::elapsed --ignored --nocapture --test-threads=1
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
    (cd "$work/$arch" && KEAINIE_HOME="$work/$arch" timeout --foreground -k 5 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe" --link)
done
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$base" "$PWD/rt" "$work/small" linkroot.c deleting.c rename.c two-files/posix.c two-files/corners.c swap.c
~~~
