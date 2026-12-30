# 选完文件到建盘之间换盘符（B171、B162）

> 以下是 70fc2c63 的原测记录。合入现树后的结果见第一批复测。

2026-12-28。真 Windows 的 [drives](../../tools/nt-answers/drives/windows-2025.tsv) 答 `Drives/added_type 3 bare=3 mask=1`，
撤掉以后答 `Drives/removed_type 1 bare=1 mask=0`、`Drives/win_removed_inside open=0 err=3 attributes=none err=3`。
[dragreal](../../tools/nt-answers/dragreal/windows-2025.tsv) 的 Enter 已能拿两项文件，Over 在 Drop 前。
[ADR 0327](../adr/0327-file-drop.md) 和 [0350](../adr/0350-file-panels.md) 的新盘符是给整个环境的可读写共享，程序退出后还在。

## 复现

[上次面板混选](panel-selection.md)查选择时已经存在的遮挡。这次把变化放到 [Plan](../../base/crates/host/src/calls/file_drop/paths.rs)
准备好、尚未提交时。每次只用新建的假家，不靠延时撞时机。

- 只拖现有 S: 里的一份文件。取过文件表后撤盘，立即交付。原实现还沿用缓存，答成功。
- 选两个新目录，拟分 Y: 和 X:。给 X: 放一个断链，交付失败，但 Y: 已经指到第一个目录。此前只在每次创建时才知道这一项能否建成。
- 把 dosdevices 移开，原处先放到另一空目录的链接，再换成同名空目录。用原计划分别交付。原实现按路径调用 symlink，两处都得到了两个共享。

aarch64 原答如下。每对数是能否交付、检查的目录里有几项。占号时包含原断链。

~~~text
test calls::file_drop::paths::tests::drop_checks_revoked_drive_at_release ... FAILED
assertion failed: !sent
第二盘占用 (false, 2)，转向 (true, 2)，换目录 (true, 2)
~~~

## 建盘前查什么

1. 按 drives 的答卷，准备名字前和提交时立即查盘符表，沿用底座原来的目录修改时间判断。混选时先看旧名还能不能找到用户点的对象，新目录是否已有别的盘符。
2. 按 Apple openat(2)、fstat(2)、fstatat(2) 和 symlinkat(2)，[DriveLinks](../../base/crates/host/src/files/places.rs) 从本进程拿到的盘符表开一次 dosdevices，沿路不跟符号链接。拖动时重做计划，比目录位置、设备号和文件号。目录句柄留到计划释放。没有新增盘符时不开句柄。
3. 大小写两种拼法都查，只有查无此名才算空位。第一项动手前查全批，每次写之前再查这一项。只在开着的目录里建链接，不覆盖，最后复查目录和各个 Windows 名字。被换走的旧目录即使还开着，也不会把写入转给新目录。

[隔离题](../../base/tests/panels.mk)还验了混选期间撤掉旧盘、另一方给第二个目录先建了盘、原目录归位后正常提交。
单独给底层的题在最后一次核对后才换目录，直接按句柄建链接，确认只在原目录出现。再建同名链接失败，原目标不变。

## 实测

两架构都得到以下结果。原来的面板序列另跑一次，打开、选目录、另存为的盘符和内容不变。

~~~text
第二盘占用 (false, 1)，转向 (false, 0)，换目录 (false, 0)
test calls::file_drop::paths::tests::panel_sequence_drive_changes ... ok
test calls::file_drop::paths::tests::drop_checks_revoked_drive_at_release ... ok
test files::places::drive_links_stay_in_the_open_directory ... ok
~~~

宿主定向测试包括拖放、面板、剪贴板、盘符和不跟随链接的文件操作。依次为 aarch64 和 x86_64，手动计时的三项另外跑过。
两份隔离题每架构各过一次，另有 base-nt 剪贴板各 22 项通过。底座格式、两架构 build 和全目标 Clippy 禁警告通过。

~~~text
test result: ok. 54 passed; 0 failed; 3 ignored; 0 measured; 736 filtered out; finished in 0.37s
test result: ok. 55 passed; 0 failed; 3 ignored; 0 measured; 858 filtered out; finished in 0.52s
~~~

aarch64 未优化，前后版本按表头顺序串行跑。已有盘上各七组的单次中位微秒，拖入每组 1000 次，面板每组 500 次。
用 Drives::set 的固定盘，只含宿主核对，不含系统面板、回调、读环境的盘符目录或新建链接。两轮面板核对都略慢，未量整机负载，不能推算应用响应时间。

| 项目 | 旧 | 新 | 新 | 旧 |
|---|---:|---:|---:|---:|
| 拖入两项 | 101.472 | 104.549 | 100.921 | 99.583 |
| 打开两项 | 136.073 | 138.736 | 141.938 | 135.462 |
| 另存到已有文件 | 94.879 | 101.359 | 99.452 | 95.842 |

配套 rt、无窗口，32 位和 64 位的 [drop-stage](../../tools/nt-answers/drop-stage.py) 和 [filepanels](../../tools/nt-answers/filepanels.c) 都得到下列各行。
拖入时 X: 到松手才可用。面板第一回混到被挂载遮住的文件，取消后没有新盘，第二回同目录两项成功建 Y:。

~~~text
enter 333 165 keys=1 effect=7->1 files=2 [Y:\一 1.txt] open=1 [X:\third.txt] open=0
drop 333 165 keys=0 effect=1->1 files=2 [Y:\一 1.txt] open=1 [X:\third.txt] open=1
drop-stage OK 0069
ok=0 error=0 index=1 file=0 ext=0
ok=1 error=0 index=1 file=4 ext=0 zero=3 zero=9 zero=15 zero=16
~~~

## 外验和余项

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。以上程序只验同进程。
有 rt、两个 Rust 目标和 MinGW 的 Mac 仓库根运行下段复测，核对两次 OK 和传句柄提示是否消失。面板另用[混选复测](panel-selection.md#两种位数复测)。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
unset KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/drive-check.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/managed" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/trash" "$work/home" "$work/bin"
export KEAINIE_BASE_HOME="$KEAINIE_HOME/base"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib --no-run) >"$work/build" 2>&1 || { cat "$work/build"; exit 1; }
    bin=$(sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))$/\1/p' "$work/build")
    test -x "$bin"
    HOME="$work/home" "$bin" drop_checks_revoked_drive_at_release drive_links_stay_in_the_open_directory --test-threads=1
    make -j 3 -f base/tests/panels.mk sequence BIN="$bin"
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O1 -Wall -Werror -static tools/nt-answers/drop-stage.c -o "$work/$arch.exe" -lole32 -luuid -lshell32
    python3 -I tools/nt-answers/drop-stage.py "$work/bin/keainie-base" "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe"
done
~~~

另按[桌面手测](drop.md#沙盒外手测)用假家和非私密样本，从访达拖到接收窗口。悬停时让同环境另一进程改动第二个盘符，松手应整批拒收，原来的盘符保持不变。真面板、跨进程竞争、云端目录和区分大小写的卷还没验。

建盘不是一次原子操作。全批检查后仍可能有人占号、换名或遇到写入失败。已写入的共享按 ADR 0327 保留，其他进程可能已在用。
核对后目录才被移开，原目录可能留下链接。卷上修改时间没变时盘符缓存也可能没刷新。用经过符号链接的路径指向环境时，不会沿它新建盘符。
