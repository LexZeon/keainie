# 关时删移不开旧稿时，保住后来换入的文件（B141⑭）

移开旧稿遇到读写或权限错误时停止删除。临时名太长或盘满时先缩短，第二次动手仍用原目录。
[快速删除](close-name.md)已经核对移开前后的原件，这次补的是移开失败的分支。

[Server 2025 换位卷](../../tools/nt-answers/swap/windows-2025.tsv)的 Swap/a_thread/delete 和 Swap/a_process/delete 都答 0。
[保存卷](../../tools/nt-answers/two-files/save.windows-2025.txt)的 SV/own_open_deleted_other_moved_in 答 `0,0 a=y`。
[第五十三批](../../tools/nt-answers/windows/windows-2025.tsv)的 dispose2_link_a 删除 x 后，y 仍有内容 X。
由此定验收条件，关掉旧句柄不能删掉新稿，另一个硬链接仍须可读。Mac 的错误和重试只在宿主测，不据此推 Windows 错误码。

## 移开失败后的第二步

按 Apple renameatx_np(2)、unlinkat(2)、openat(2)，[删除](../../base/crates/host/src/files/moves.rs)先在同目录用独占改名移开，
到临时名再认一次。原来除名字消失、路径出现链接和重名外，移不开就按来路重查再删。查完以后换掉父目录或同名文件，删的就是新稿。

- 第一次打开的目录留到最后。临时名默认带原名，便于中断后恢复。空间不足、配额耗尽或名字太长时，在原目录认准原件才试不带原名的临时名。短名重名仍用短名，最多试八个。
- 已经是短名时，只有 ENOSPC 和 EDQUOT 才保留腾空间的退路，在原目录重认后就地删。认不准就交给外层按句柄重找。移开成功后认错了，放回去就结束这一轮。
- 多建的硬链接、占位链接和空白临时件只在能移开并核对时清掉。失败可能留下多余名字。关句柄时的删除失败也可能留下原件，先前登记删除的成功不能保证最后删成。

## 预排错误和实际换件

[宿主题](../../base/crates/host/src/files/moves/delete_room.rs)在当前测试线程预排改名错误，不填盘，不改进程配额。
普通题经打开、设删除和关闭，分别试打开时带关时删、另设删除、另设 POSIX 删除。刻意不留打开时的目录句柄。
在移开返回错误的当口，或下一次真正动手前，按 Mac 路径实际换文件或换父目录。按文件号、内容、剩余项数和动作顺序判断。任何一项不对就算错。
停止后没有下一次动作的，预排的换件也不发生，核对所有文件仍在原处。以下是错组数，不能推算日常误删率。

| 情形 | 修前 aarch64 | 定稿每架构 |
| --- | ---: | ---: |
| 第一次报 EMFILE、ENFILE、EIO、EACCES、EPERM 或 EROFS | 18/18 | 0/18 |
| 第二次报上述错误 | 54/54 | 0/54 |
| 长名失败，下一步换入新稿 | 9/9 | 0/9 |
| 长名失败，短名仍缺空间，下一步换目录 | 18/18 | 0/18 |
| 短名仍太长 | 另见下文 | 0/9 |
| 换短名时换目录、没有换件 | 未测 | 0/18 |
| 报错当口换稿，分别在长名、短名时 | 未测 | 0/18 |

修前没有短名重试，第二个预排错误不会用到。换目录原测 27 组都错，含第二次预排 ENAMETOOLONG 的 9 组。
定稿把这 9 组改验短名仍太长时停止。第一版另用 80 个「稿」作原名，已是短名仍报太长时走了 `["短", "原地"]`，定稿只试短名。
另验这个长原名遇到盘满、连续占用 1、7、8 个短名、9 种错误下的多余硬链接和占位链接清理，均不计入表内 144 组。

修前 aarch64 输出摘录，None 表示读不回正名。

~~~text
OnClose [28, 28] Parent 动作=["长", "原地"] 正名=None
盘满换目录 共 27 组，错 27 组
短名换稿 共 9 组，错 9 组
移开报错 共 18 组，错 18 组
短名报错 共 54 组，错 54 组
~~~

## 正常删除的开销

本机 macOS、aarch64 调试版，[close_name::cost](../../base/crates/host/src/files/moves/close_name.rs)先建 200 份，再量每份查找、打开到删除，POSIX 含设删除。
每轮七批，下面为每份纳秒，已排序。修前和定稿两次计时之间任务中断过，负载未记录，不能据此断言提速。

| 路径 | 修前 | 定稿 |
| --- | --- | --- |
| 关时删 | 225461, 230118, 232278, **239165**, 239557, 240206, 297052 | 175668, 176512, 177992, **180979**, 182637, 189585, 265195 |
| POSIX | 217311, 221367, 221771, **227299**, 230957, 235220, 236601 | 180988, 187055, 188434, **188595**, 189045, 189269, 193972 |

x86_64 只测了定稿。关时删为 198076, 201638, 203336, **203940**, 210240, 220507, 228848，POSIX 为 214090, 214974, 218950, **220039**, 223944, 224451, 246680。
两架构各过 197 项宿主测试，另单跑 6 项计时和 1 项独立临时家的满表测试。NT 文件和共享各架构合计 21 项通过。

## 还要验

短名移不开时最后一次核对到就地删除之间仍可能换入同名文件。临时名核对后也有同样空当。
短名不含原名，中断后可能无法自动还原。没有独占改名支持的卷，查空到改名仍有间隔。
未在真满盘、配额耗尽、外盘、断电、跨进程或客体下验证。先在独立验收树按下段跑宿主题，再按[快速删除的外验步骤](close-name.md#沙盒外复测)跑集成和客体题。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 RUST_TEST_THREADS=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/delete-room.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_BASE_TRASH_TEST"
cd base
for arch in aarch64 x86_64; do
    export KEAINIE_HOME="$work/home-$arch"
    mkdir "$KEAINIE_HOME"
    args=(--locked -j 3 --target "$arch-apple-darwin")
    cargo test "${args[@]}" -p base-host --lib -- --nocapture files::moves:: files::names:: files::lent:: \
        files::tests::open_parent:: files::tests::link_parent:: files::tests::empty_link:: \
        files::tests::full_delete_table:: files::tests::delet files::tests::a_newcomer_is_never_deleted \
        files::tests::another_link_moved_onto_the_name_is_not_deleted
    cargo test "${args[@]}" -p base-host --lib -- --nocapture --ignored files::moves:: files::tests::open_parent:: files::tests::link_parent::
    KEAINIE_HOME="$work/full-$arch" cargo test "${args[@]}" -p base-host --lib -- --ignored files::tests::full_delete_table::
    cargo test "${args[@]}" -p base-nt --lib -- file::tests:: share::tests::
done
~~~
