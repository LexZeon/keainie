# 快速删除时换入同名新稿（B141⑭）

据 Server 2025 的[保存卷](../../tools/nt-answers/two-files/save.windows-2025.txt)，旧句柄关掉以后，替换上来的文件还在。
[第五十三批](../../tools/nt-answers/windows/windows-2025.tsv)的 dispose2_link_a 和 [ADR 0254](../adr/0254-hard-links-and-delete-per-name.md)
还要求只删打开的那一项。同一文件另一个名字换进来，也要分得开。

~~~text
SV/own_open_deleted_other_moved_in	0,0 a=y
SV/own_on_close_link_over	0,0 a=x
~~~

## 同一个目录里的最后一段

[固定父目录](open-parent.md)能防住整层换位。还有一种丢稿发生在原目录里。打开时只要删除和同步权限，没问过句柄、没人共用，
从打开到删除不到 50 微秒，原来可能在认完名字后直接 unlinkat。这时 Mac 程序刚把新文件改到原名，删掉的就是新稿。
Mac 程序没有拿底座的名字锁。它也能观察到换名已经成功，不能一概当成先换稿再打开。

据 Apple renameatx_np(2)、unlinkat(2)，[关句柄](../../base/crates/host/src/files/moves.rs)仍可从登记的名字开始找。
第一轮借原目录时，拿打开的文件和目录里的名字核对，沿用 Live::same_age 的文件号、名字编号、单名或多名、有据可比的加入时间。
对不上就结束这一轮，按原句柄重找。即使核对通过也走普通删除，移到同目录的独占临时名后再核对，拿错了就放回。
目录依旧只删空的。没改删除权限、分享方式和跨进程交接。

## 复现和验证

[宿主题](../../base/crates/host/src/files/moves/close_name.rs)在临时目录里实际改名。只在固定顺序题里把快速查名期限延后 10 秒。
每种关闭方法各验两种路径查找方式，每种含独立稿覆盖、原件改名再换稿、别的文件的硬链接、原文件的另一硬链接、符号链接和不换稿。
关完查内容、文件号、同目录剩余项数和旁边一份的内容。原件被移走时，原句柄应跟过去删。下表按错组数记，不能据此推断平常的误删率。

| 何时换入 | 打开时要求关时删 | 另设删除 | 另设 POSIX 删除 |
|---|---:|---:|---:|
| aarch64 修前，查名后 | 10/12 | 10/12 | 10/12 |
| 定稿，两架构各自查名后 | 0/12 | 0/12 | 0/12 |
| 定稿，两架构各自移开前复核后 | 0/12 | 0/12 | 0/12 |

修前 aarch64 摘录，None 是没能读回正名，末列是目录中还剩几项。末两行是定稿 x86_64。
~~~text
Mark 12 组，错 10 组 [(true, Replace, None, 1), (true, Move, None, 2), (true, Alias, None, 1), (true, SameFile, None, 1), (true, Symlink, None, 1), (false, Replace, None, 1), (false, Move, None, 2), (false, Alias, None, 1), (false, SameFile, None, 1), (false, Symlink, None, 1)]
OnClose 复核后=false 12 组，错 0 组 []
OnClose 复核后=true 12 组，错 0 组 []
~~~

另用一个工作线程直接改名覆盖，主线程用正常的 50 微秒期限，三种关闭各 100 次，等两边结束后逐次核对新稿的文件号和内容。
两架构各一次回归通过后，新增四项又各单跑四轮。双线程题没有统计快慢两条路径分别命中几次。
宿主各 201 项通过，另跑 6 项手动计时和独立临时家待删表 512 项用满再试。NT 的 file、share 各架构合计 21 项通过。
首次宿主回归包含 5 项虚拟打印，漏设 KEAINIE_BASE_PRINT_TEST。print_while 用临时文件和虚拟设备，单测构建也禁交真实队列。设好后两架构重跑通过。

## 多花的时间

aarch64 调试版，先建好 200 份，再量逐个查、开、关到删除完成，POSIX 一列含设删除。每次核对目录已空。
每轮七批取中位，交替先后顺序跑六对，再取六个中位数的中位。下表单位为每份微秒。

| 轮次 | 关时删原来 | 关时删现在 | POSIX 原来 | POSIX 现在 |
|---|---:|---:|---:|---:|
| 1 | 125.629 | 203.355 | 139.678 | 212.855 |
| 2 | 125.239 | 208.370 | 139.495 | 214.499 |
| 3 | 133.459 | 219.462 | 138.093 | 213.721 |
| 4 | 124.312 | 203.960 | 136.089 | 214.651 |
| 5 | 122.394 | 219.424 | 138.903 | 226.408 |
| 6 | 122.033 | 225.694 | 133.477 | 209.329 |
| 中位 | 124.776 | 213.897 | 138.498 | 214.110 |

关时删多约 71%，POSIX 多约 55%。保留这笔开销，避免在查名和删名之间换件时删掉最后一份新稿。
没有测整次安装、实际软件清理目录或外盘。盘满等原因导致移不开时仍有核对后就地删的退路。
临时名最后一次核对到删除之间仍能换件，进程中断时临时名也可能留下，恢复办法和限制见[旧稿重名](aside-reuse.md)。

## 沙盒外复测

在有配套 rt、timeout、两套 MinGW-w64 的独立 APFS 验收树根运行。用空 target-cx。
下列脚本另跑要开系统进程的旧题、集成题、两种位数的补题和含跨进程的原卷。新题只记实答，
[等真 Windows](questions-for-windows.md#self-d-130b141⑭)核对权限、改名能否成功和状态码。真实外盘和跨程序同时存盘仍需另验。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 RUST_TEST_THREADS=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/close-name.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_RT="$PWD/rt"
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/trash"
(
    cd base
    for arch in x86_64 aarch64; do
        args=(--locked -j 3 --target "$arch-apple-darwin")
        cargo clippy "${args[@]}" --all-targets -- -D warnings
        cargo test "${args[@]}" -p base-host --lib -- --nocapture files::moves:: files::names:: files::lent:: \
            files::tests::open_parent:: files::tests::delet files::tests::a_newcomer_is_never_deleted
        cargo test "${args[@]}" -p base-host --lib -- --nocapture --ignored files::moves::close_name::cost
        cargo test "${args[@]}" -p base-nt --lib -- file::tests:: share::tests::
        cargo test "${args[@]}" -p base-host --test symlinks -- deleting_a_link hard_links_are_made standard_link_waits_for_pending_names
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
    "$arch-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/two-files/close-name.c -lntdll -o "$exe"
    mkdir "$work/$arch"
    (cd "$work/$arch" && KEAINIE_HOME="$work/$arch" timeout --foreground -k 5 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe")
done
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$base" "$PWD/rt" "$work/small" \
    deleting.c two-files/posix.c two-files/corners.c two-files/save.c swap.c
~~~
