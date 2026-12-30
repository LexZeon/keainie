# 改到空名时源稿被换走（B141⑭）

Server 2025 [Rename/then_rename_old、then_c](../../tools/nt-answers/rename/windows-2025.tsv) 的原句柄仍能写，
可它打开的名字已经被替换，再改到空名答 C0000022，新位置没有文件。
[原卷](../../tools/nt-answers/windows/windows-2025.tsv)的 rename_simple_name、rename_case_only 和 link_then_rename
分别改到空名、只改大小写、改有硬链接的文件。delete_on_close_folder_not_empty 关后非空目录还在。
[Swap/rename_across](../../tools/nt-answers/swap/windows-2025.tsv) 按目录句柄改名没动错过别的目录。

## 父目录没换，源文件换了

[固定父目录](new-parent.md)能保证只在认过的目录里改名。可是认完源还要读源属性，有记录时还得给目标目录打记号。
在这期间，另一个程序可以把自己的文件放到原路径。Apple renameatx_np(2) 的 RENAME_EXCL 只要求目标名空着。
于是按旧句柄把 tmp 改成 doc 答成功，doc 里却是别人新放的稿件。安装包搬走整个文件夹也会遇到。

沿用 [ADR 0375](../adr/0375-rename-parent.md) 的有界重认和[名字凭据](../../base/crates/host/src/files/names.rs)。
[改名时](../../base/crates/host/src/files/moves.rs)在已打开的源目录里核对文件和打开的那一项，能分辨加入时间时一起核对。
核对失败从原句柄重找。原稿只是另取名字的，可以找到后再改。原名已失效的，不拿另一条硬链接顶上。
合并两个硬链接名时已经移开的那份，照原来的规矩核对后放回。

不支持独占改名时，改大小写在普通改名前再认。改到空名的试过 symlinkat(2) 后再认源，然后照旧查占位或空名。
两头都换时仍由目标检查报重名。只换了源时，先按原文核对和收回这次建的占位链接，再交回上层重认。
按名字恢复中断的操作没有源句柄，仍照旧办。

## 实盘复现

起点 a1ccdafd0。[宿主测试](../../base/crates/host/src/files/moves/source_tests.rs)由本线程按预排做真实改名，换入另一份文件或非空目录。
修前只加相同的测试入口和强制分支。普通改名从 files::rename 走，覆盖原稿、另有硬链接、移走原稿、移走非空目录各试同目录和跨目录、普通关闭和关时删。
每次再用原句柄改一次名，查内容、文件号和剩下的名字。大小写只试前两种源，合并直接从 take_place_of 走。

| 换源时点 | 组数 | aarch64 修前错 | aarch64 修后错 | x86_64 修后错 |
| --- | ---: | ---: | ---: | ---: |
| 处理完属性，改到空名 | 16 | 16 | 0 | 0 |
| 同上，只改大小写 | 4 | 4 | 0 | 0 |
| 只改大小写，独占改名答不支持 | 4 | 4 | 0 | 0 |
| 尝试占位后 | 18 | 16 | 0 | 0 |
| 不能占位，查目标前 | 18 | 16 | 0 | 0 |
| 合并两个名字，移开目标后 | 1 | 1 | 0 | 0 |

两条回退路径用本机卷选分支，目录都不建链接。各有两组两头都换，修前也保住了两份，只核对失败和文件，错误优先级[另问真机](questions-for-windows.md#self-d-119b141⑭)。
旧的合并题仍测最后核对后才换稿，保留盖错后的副本。以上是固定时点的错数，不能用来估实际丢稿率。末次查源到系统改名之间仍可能被换。
没有重测外接卷、真实并发存盘和带备份替换两头同时换件。

修前输出节选，最后一行是合并两个名字，原稿只剩副本。

~~~text
source-New-Moved-false-false-false 答=Ok(()) 源、目标=(None, Some("other")) 再改=Ok(())
换源 New 共 16 组，错 16 组
  left: (Some(()), (None, Some("other"), 2))
~~~

aarch64 调试版实盘，沿用 [rename_retry::elapsed](../../base/crates/host/src/files/tests/rename_retry.rs)。每组 48 次取平均，再取七组中位数，只计改名。
同目录改到空名每次 107780 → 100473 纳秒，跨目录 193243 → 192500。未改的同目录覆盖也从 188188 变成 175523。实测有波动，不能据此认定提速。

## 本轮回归

根和底座的格式及两架构全目标 Clippy 禁警告通过。两架构各跑五轮新增六项，61 组每轮错 0。
另在宿主试了改名、链接、目录句柄、按名字认文件和存盘通知，各 180 过、10 忽略（五个真事件流、五个计时，改名计时另跑）。
另跳过要查进程的 what_a_dead_process_left_aside_goes_back。各架构 NT 文件和共享 21 过，symlinks 相关 9 过。

用本树的 rt 和 x86_64 底座跑同进程小题，得分和底如下。linkroot 仍提示「底座还没做这个系统调用的这种用法：NtDeviceIoControlFile（0x7）」。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，未跑跨进程题。新题只双编，尚未跑客体或真 Windows。

~~~text
deleting.c 18 18
deleting.c 18 18
linkroot.c 139 139
linkroot.c 139 139
rename.c 95 95
rename.c 95 95
two-files/corners.c 8 8
two-files/posix.c 51 51
~~~

## 沙盒外复验

在有 rt、timeout 和两套 MinGW-w64 的独立 APFS 工作树根执行。swap 包括跨进程。新题另在真机对照。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/rename-source.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/trash"
(
    cd base
    cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host
    for arch in aarch64 x86_64; do
        args=(--locked -j 3 --target "$arch-apple-darwin")
        cargo clippy "${args[@]}" --all-targets -- -D warnings
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --nocapture \
            files::moves:: files::tests::rename_retry:: files::within:: files::names::
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --nocapture --ignored files::tests::rename_retry::elapsed
        cargo test "${args[@]}" -p base-host --test symlinks -- --test-threads=1 renaming_ an_open_link_is_not_replaced
    done
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
base="$work/bin/keainie-base"
for arch in x86_64 i686; do
    exe="$work/$arch.exe"
    "$arch-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/two-files/rename-source.c -o "$exe" -lntdll
    mkdir "$work/$arch"
    (cd "$work/$arch" && KEAINIE_HOME="$work/$arch" timeout --foreground -k 5 45 "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe")
done
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$base" "$PWD/rt" "$work/small" linkroot.c deleting.c rename.c two-files/posix.c two-files/corners.c swap.c
~~~
