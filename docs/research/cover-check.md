# 覆盖存盘查占用时，父目录换走又换回（B141⑭）

Server 2025 的 [Rename/open_1、open_3](../../tools/nt-answers/rename/windows-2025.tsv) 中，普通改名盖到已打开的目标答 C0000022。
按 POSIX 替换、原来允许共享删除时答成功，旧句柄读到原文。[真机原卷](../../tools/nt-answers/windows/windows-2025.tsv)
的 link_open_target_replace、link2_ex_open_target_posix 也这样答。dispose2_target_simple_replace 和 link_pending_target_replace 遇待删名答 C0000056。
[ADR 0254](../adr/0254-hard-links-and-delete-per-name.md) 按打开时的名字记待删，另一个硬链接名不跟着删。
[Swap](../../tools/nt-answers/swap/windows-2025.tsv) 的 rename_across、hard_link 按目录句柄给目标，两组都没动到换入的目录。

## 经过

[上次](rename-retry.md)已经固定目标目录，在查完占用后核对一次路径。若路径临时指向另一个目录，核对时刚好又指回原处，
底座就可能查到邻居的 doc 没人开着，把原目录里还开着的 doc 盖掉。反过来，只有邻居的 doc 待删，正常的保存也会被拒绝。
[输出到文件](../../base/crates/host/src/files/output.rs)也会按旧路径查共享删除和待删，在确认选好位置以后仍有这个风险。

依 [ADR 0375](../adr/0375-rename-parent.md) 和 Apple getattrlistat(2)、fstatat(2)，
[覆盖前](../../base/crates/host/src/files.rs)把已有的父目录句柄和末段名字一起交给[名字表](../../base/crates/host/src/files/names.rs)。
[查本地和共享记录](../../base/crates/host/src/files/names/others.rs)都从这个目录看目标，区分硬链接的凭据也从这里取。
两名合一时认目标、已定位文件的待删复查和输出文件占用一起用这个办法。原来的目录号复查和重试上限保留。
没有固定号的盘仍按路径和建立时间算号。有目录句柄时按 Apple fcntl(2) 的 F_GETPATH 取该目录现名，建立时间也在里面查。
没改共享表格式，没有给普通打开多留描述符。

## 实盘重放

基线 6e96d9ce2。[回归](../../base/crates/host/src/files/tests/cover_check.rs)用本线程做四次系统改名，在查占用前换走目录，返回前恢复。
改名和建硬链接各试原件或邻居被占用、邻居另有内容或同一文件的两个硬链接。核对状态、文件号、正文、目录项数、取消删除和原句柄再改名。
共享一栏用同一张表的另一份映射登记。输出题只写临时目录里的普通文件，检查拒绝后能重试、没留下草稿。错数是指定时间点的复现数。

| 占用情况 | 组数 | aarch64 修前错 | aarch64 修后错 | x86_64 修后错 |
| --- | ---: | ---: | ---: | ---: |
| 只读打开，允许共享删除 | 8 | 6 | 0 | 0 |
| 带删除权限打开 | 8 | 6 | 0 | 0 |
| 已设待删 | 8 | 8 | 0 | 0 |
| 共享表有打开名 | 8 | 6 | 0 | 0 |
| 共享表有待删名 | 8 | 8 | 0 | 0 |
| 输出文件遇不共享删除或待删 | 4 | 4 | 0 | 0 |
| POSIX 替换后从旧句柄读 | 8 | 未测 | 0 | 0 |

修前前六行共 22 组误盖、16 组误拒。首次输出题误盖后取消删除报 3221225763，中途停下，表中用改成逐组记录后的一整轮。原输出节选如下。

~~~text
cover-check-Named-false-false-false 答=Ok(()) 应答=Err(Status(3221225506)) 源、目标、邻居=(None, Some("ours"), Some("other")) 再改=Ok(())
输出 待删=false 邻居=false 答=Ok(()) 正文=ours
输出 待删=false 邻居=true 答=Err(PermissionDenied) 正文=old
查占用 SharedPending 共 8 组，错 8 组
test result: FAILED. 0 passed; 6 failed; 0 ignored; 0 measured; 1356 filtered out; finished in 0.15s
~~~

## 回归和耗时

两处格式和两架构底座全目标 Clippy 禁警告过。两架构各跑宿主相关题 188 过、5 个手动计时忽略，改名计时另跑。
另跳过要查进程的 what_a_dead_process_left_aside_goes_back。NT 的文件和共享各架构 21 过，symlinks 相关 12 过。
standard_link_waits_for_pending_names 仍提示「底座还没做这个系统调用的这种用法：NtQueryInformationFile（0x33）」。
两架构各再跑五轮新增八项，每轮 52 组错 0。第八项 number_in_moved_parent 在本机模拟按路径算号，只查移走后的现名。
没有测实际外盘。symlinks 用的是普通库，KEAINIE_BASE_TEST_LOCAL_VOLUME 只在单测生效，集成测试会查询系统卷和数据卷的能力。

沿用 [rename_retry::elapsed](../../base/crates/host/src/files/tests/rename_retry.rs)。aarch64 调试版，实盘每组 48 次，七组取每次的中位纳秒。
同目录覆盖 185293 → 208852，跨目录覆盖 282868 → 286762。同目录改到空名也从 110212 到 120177。
定稿单跑另三轮，同目录覆盖 189049、171760、167710，跨目录 246490、252708、254930。波动大，未能分出改动本身的耗时。

## 沙盒外复验

真实跨进程、外盘被 Mac 改目录后已登记的旧路径、只换末段又换回、最后核对到改名的空当和编辑器存盘还待验。
[新题](questions-for-windows.md#self-d-121b141⑭)已用 MinGW-w64 双编。客体启动会查工作树外的字体目录，本轮未跑客体、真 Windows 或全仓。
在有 rt、timeout 和两套 MinGW-w64 的独立 APFS 工作树根执行。对照新题的真机输出，重跑含跨进程的 swap。组合脚本只查语法和 ShellCheck。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/cover-check.XXXXXXXX")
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
            files::tests::cover_check:: files::tests::rename_retry:: files::names:: files::within:: \
            files::moves:: print::tests::print_
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --ignored --nocapture files::tests::rename_retry::elapsed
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
    "$arch-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/two-files/cover-check.c -o "$exe" -lntdll
    mkdir "$work/$arch"
    (cd "$work/$arch" && KEAINIE_HOME="$work/$arch" timeout --foreground -k 5 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe")
done
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$base" "$PWD/rt" "$work/small" \
    linkroot.c deleting.c rename.c two-files/posix.c two-files/corners.c swap.c
~~~
