# 合并硬链接名后再用原句柄（B141⑭）

Server 2025 的 [Rename/other_name_3](../../tools/nt-answers/rename/windows-2025.tsv) 把同一文件的两个名字合成一个，原名消失，目标是原内容。
[link_then_rename](../../tools/nt-answers/windows/windows-2025.tsv) 从一个名字开来的句柄改名，另一个名字保留。
[Swap/rename_across](../../tools/nt-answers/swap/windows-2025.tsv) 按目录句柄改名，线程和进程两组各错 0 次。
[ADR 0254](../adr/0254-hard-links-and-delete-per-name.md) 把待删记在具体的名字上。
[ADR 0371](../adr/0371-cover-parent.md) 要求用改名时的目录登记新名。这里补上[先移开目标](rename-aside.md)的两条路径。

## 复现和修正

[宿主测试](../../base/crates/host/src/files/moves/new_parent.rs)在同一临时盘上建 tmp、dst/doc、alias 三个硬链接名。
把 tmp 改成 dst/doc。底座先把原 doc 移到旁边，核对完两头的目录后，测试把 dst 搬成 moved，把 other 搬成 dst。
换进来的 doc 分两种，一种也是这个文件的硬链接，另一种是独立的文件。
[改名](../../base/crates/host/src/files/moves.rs)一直用拿走目标时打开的目录，所以稿子确实落到了 moved/doc。
过去收尾就关了目录，[登记](../../base/crates/host/src/files.rs)又从旧路径找。另一个硬链接能对上文件号，于是认错了名字。

修前 aarch64，以下四格依次是 dst/doc、moved/doc、alias 和 next 的正文。第一行是源句柄带关时删，第二行是源句柄再改名，
第三行是原目标句柄再改名，第四行换入独立文件后用源句柄再改名。前两种再次改名均拿走了别人的名字，后一种没有得到 next。

~~~text
merged_close         left: (None, Some("ours"), Some("ours"), None)
merged_rename        left: (None, Some("ours"), Some("ours"), Some("ours"))
merged_other_handle  left: (None, Some("ours"), Some("ours"), Some("ours"))
merged_unrelated     left: (Some("other"), Some("ours"), Some("ours"), None)
test result: FAILED. 0 passed; 4 failed
~~~

按 Apple openat(2)、renameatx_np(2)、getattrlistat(2)，收尾只借用目录，成功后把原目录句柄交给登记步骤。无需再开一次。
改名失败或需要重查时照旧放回或保留副本。目录盖普通文件也经过同一处，另测拿到的目录内确实有改过去的目录及原文。
没有改变合并两个句柄、撤掉原目标的关时删除、认不清时的处理。没有消除最后核对后单独换掉文件的空当。

## 2026-12-29 本机结果

- x86_64 和 aarch64 各过宿主 129 项、NT 21 项。合并名覆盖换入两种 doc、源或原目标句柄再改名、源关时删且目标开或没开，共 8 组。
  原四组都过。新增五项回归在两种架构又各跑 10 轮，每轮都是 `5 passed; 0 failed`。另有一项计时单跑，跳过会另起系统程序的旧稿恢复。改名前换目录的时刻由宿主预排，没有从锁内回调客体。
- 调试版 aarch64，跨目录。每组 64 次只计 rename_to，9 组平均值取中位数。合并硬链接名 824.30 → 830.90 微秒，
  目录盖文件 369.68 → 361.68 微秒。初测前后沿用默认的系统卷属性缓存。后来禁用缓存，修后复测分别为 865.02 和 370.11 微秒。
  不据此判断提速。没有量软件整次存盘。
- [补题](../../tools/nt-answers/two-files/merge-parent.c)用普通替换和第 65 类标志 3，分别在第一次改名返回后搬目录。底座两种位数各 20 行，cmp 相同。
  目录里还有打开的文件，20 次 shift 都答 5，所以只验到合并、原句柄再改名和关闭。第 011 组通过原目标句柄改名，第 012 组源关时删。
  这里记录底座现状，组合行为等[真机答案](questions-for-windows.md#self-d-105b141⑭)。

~~~text
merge/011 first=00000000 shift=5 swap=ffffffff again=00000000 left=---AAA
merge/012 first=00000000 shift=5 swap=ffffffff again=ffffffff left=---AA-
~~~

- 客体宿主临时把卷属性缓存、卷时间和字体目录限在工作树内，三份源码已还原并逐一 cmp，正式版重编通过。
  SMALL_STRICT=1，64/32 位各 rename 95、deleting 18、linkroot 139。64 位 corners 8、posix 51。均达原底。
  Linkroot/itself_dot_dot 仍答 c0000033，真机 00000000。没改旧题和门槛。
- 沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没有验真跨进程、外接盘、真实软件并发存盘或断电。
  下面在有 rt、night-tools、timeout 和两套 MinGW-w64 的独立 Mac 集成树根执行。swap 和旧稿恢复留外验。真 Windows 另见补题。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 SMALL_JOBS=1 SMALL_STRICT=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/merge-parent.XXXXXXXX")
trap 'rm -r "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(
    cd base
    for arch in x86_64 aarch64; do
        cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
            files::moves:: files::names:: files::nolinks:: files::within:: files::tests::two_names_made_one \
            files::tests::a_folder_takes files::tests::deleting_belongs files::tests::rename_rechecks \
            files::tests::link_rechecks files::tests::replace_retry:: files::tests::folder_replace files::tests::cross_volume:: \
            --test-threads=1
        cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- file::tests:: share::tests:: --test-threads=1
        cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- new_parent::aside_registration_cost --ignored --nocapture --test-threads=1
    done
)
bash night-tools/small.sh rename.c linkroot.c two-files/corners.c two-files/posix.c deleting.c swap.c
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/two-files/merge-parent.c -lntdll -o "$work/$a.exe"
    (cd "$KEAINIE_HOME" && timeout --foreground 30 "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe") > "$work/$a.txt"
    cat "$work/$a.txt"
    test "$(wc -l < "$work/$a.txt")" -eq 20
done
cmp "$work/x86_64.txt" "$work/i686.txt"
~~~

small.sh 另留的本轮细账核对后清理。
