# 拖入时核对原件和共享目录（B162）

> 以下是 70fc2c63 的原测记录。合入现树后的结果见第一批复测。

2026-12-28，复查 b25b9cb6 的普通文件拖放。[ADR 0327](../adr/0327-file-drop.md) 约定拖入文件时可以把它的目录长期共享给同一环境，读写都行。
[真 Windows](../../tools/nt-answers/dragreal/windows-2025.tsv) 在 Enter 就能读文件表，拒收也一样。所以拿到名字时就要核对，不能只在建盘时查。

## 两次查的是哪一份

[第四遍](daily.md#第四遍)在已有盘符上顺查了每一项。但 [Plan::prepare](../../base/crates/host/src/calls/file_drop/paths.rs) 先把链接解开，原来选中的路径已经丢了。
在隔离的假家里，docs 有一份普通文件和一个指向 more/third.txt 的符号链接。一起放下时，除了 docs 还给 more 分了盘。用 64 位程序在改前实测如下。第一行只悬停，第二行是批量松手，最后是检查盘符时的断言。当时还没直接拖过 more 里的原件。

~~~text
enter 505 140 keys=1 effect=7->1 files=1 [Y:\third.txt] open=0
wm legacy=1 30 43 client=1 files=2 [Y:\一 1.txt] open=1 [X:\third.txt] open=1
AssertionError: ['w:', 'x:', 'y:']
~~~

- 按 Apple fstatat(2) 的 AT_SYMLINK_NOFOLLOW_ANY，复用 [Metadata::direct](../../base/crates/host/src/files/nolinks.rs) 查原路径。只收普通文件和目录。末项或上级是符号链接就整批拒绝。仍用卷上的实际拼法，原件的硬链接可以交。
- Apple NSDraggingInfo.draggingSequenceNumber。AppKit 侧在一次拖放中复用 [Content](../../base/crates/host/src/calls/file_drop/content.rs)。底座每次收到点位都查路径、挂载和可用盘符，结果要与第一次相符。没有复用内容的台子命令各自独立。
- 依据 Apple stat(2)、link(2)，在程序回调之后、建盘之前复核整批的设备号、文件号和类型。拟共享目录另记这几项。把选中的文件硬链接进同名的新目录，文件号仍然相同，目录号能分出来。原生面板用同一套建盘检查，另存新文件仍只查父目录。

## 单元测试

aarch64 在改前，依次是原地改写、原稿移走后换入同名文件、换成指回原稿的链接。另一题里，文件链接、链接下的文件和目录链接都会报出目标名。

~~~text
  left: (true, true, false)
 right: (true, false, false)
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 777 filtered out; finished in 0.01s
~~~

只改一份计划还不够。重算时换入的文件又被当成新选择。依次为进入、原地改写后悬停、同名换入后松手、下一次重新拖入。

~~~text
  left: (true, true, true, true)
 right: (true, true, false, true)
~~~

改后按 aarch64、x86_64 排。宿主含文件拖入、粘贴、盘符和面板，另用 panels.mk 跑面板序列，最后跑 nt 剪贴板。

~~~text
test calls::file_drop::content::tests::drop_over_and_release_keep_the_first_selection ... ok
test calls::file_drop::paths::tests::drop_rechecks_the_directory_before_sharing ... ok
test calls::file_drop::paths::tests::drop_rechecks_the_selected_item_after_enter ... ok
test calls::file_drop::paths::tests::drop_rejects_redirected_items_before_enter ... ok
test result: ok. 34 passed; 0 failed; 0 ignored; 0 measured; 747 filtered out; finished in 1.38s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 780 filtered out; finished in 0.01s
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 1008 filtered out; finished in 0.02s
test result: ok. 35 passed; 0 failed; 0 ignored; 0 measured; 869 filtered out; finished in 1.53s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 903 filtered out; finished in 0.01s
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 1008 filtered out; finished in 0.04s
~~~

已有的 first_hour_drop_cost 在已映射目录投两项，aarch64 未优化，每组 1000 次，七组中位改前 105.994 微秒，改后 103.162 微秒。只量生成计划和提交，两次范围重叠，不能据此说变快。

## 无窗口台子

[drop-stage.py](../../tools/nt-answers/drop-stage.py) 增加四次检查。悬停文件链接、把原件和链接一起放下、放下目录链接、放下经过该目录链接的文件都答 `effect 0`，此时 dosdevices 只有 w:。原来的按键、顺序、客户区坐标和收件输出仍逐行比对。随后直接给原件，32、64 位都答下面这些行。

~~~text
wm legacy=1 30 43 client=1 files=2 [Y:\一 1.txt] open=1 [Y:\second.txt] open=1
enter 333 165 keys=1 effect=7->1 files=2 [Y:\一 1.txt] open=1 [X:\third.txt] open=0
drop 333 165 keys=0 effect=1->1 files=2 [Y:\一 1.txt] open=1 [X:\third.txt] open=1
drop-stage OK 0069
~~~

## 沙盒外复测

沙盒中报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验同进程。
在有配套 rt、两个 Rust 目标、MinGW 和 Python 3 的 Mac 仓库根运行，核对两次 OK 和传句柄提示是否消失。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/drop-selection.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_HOME="$work/home/base" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/trash"
(cd base
for arch in aarch64 x86_64; do
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- calls::file_drop:: calls::panels:: calls::clipboard::paste:: dosdevices:: --skip panel_sequence --test-threads=1 --include-ignored
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- clipboard:: --test-threads=1
done
cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
for arch in x86_64 i686; do
    "${arch}-w64-mingw32-gcc" -O1 -Wall -Werror -static tools/nt-answers/drop-stage.c -o "$work/$arch.exe" -lole32 -luuid -lshell32
    python3 -I tools/nt-answers/drop-stage.py "$work/bin/keainie-base" "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe"
done
~~~

实机另按[桌面手测](drop.md#沙盒外手测)用临时环境和非私密样本。在访达混选链接和原件拖入，检查盘符和收件记录，再直接拖原件。
让收件窗口跨两次悬停，在中间移开第二项、放入同名新文件，松手应拒收，重新拖应交新文件。另试不同进程的窗口。

只有底座收到的原路径可查。来源已解开链接、第一次取样前就换了文件、离开又进来重新取样、文件号被复用、最后一次检查以后换名都可能分不出来。
经过符号链接的目录也会拒收，需从实际目录拖入。拖动期间拟用盘符改变要重拖。没有改旧共享或收回已经给出的盘符。
