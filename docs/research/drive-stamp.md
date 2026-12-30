# 撤盘后恢复原修改时间（B162、B164、B168、B171）

2026-12-28。Server 2025 的 [drives](../../tools/nt-answers/drives/windows-2025.tsv) 答
`Drives/removed_type 1 bare=1 mask=0`、`Drives/win_removed_inside open=0 err=3 attributes=none err=3`。
[dragreal](../../tools/nt-answers/dragreal/windows-2025.tsv) 在 Enter 和 Drop 都拿到了文件表。
按 [ADR 0320](../adr/0320-one-home-per-environment.md)，环境把可用盘符摆在 dosdevices 里。
[ADR 0327](../adr/0327-file-drop.md) 和 [0350](../adr/0350-file-panels.md) 规定新共享给整个环境读写，不能共享管理目录及其上下级。
已经建成的共享可能有别的程序在用，不能擅自回删。

## 修前怎样复现

复查 81e01de6 的同批拖入、[建盘前复查](drive-changes.md)和[重开粘贴](paste-drives.md)。
它们都会要求立即刷新。但当盘符目录的修改时间与上次相同，[盘符表](../../base/crates/host/src/files.rs)仍会复用旧结果。
直接在隔离目录中安排先后次序，没靠延时撞回调。下表是 aarch64 调试版的修前输出和修后断言。

| 场景 | 修前 | 修后 |
|---|---|---|
| 拖入同一工程的两份文件和 S 盘原件。准备后撤掉 S，恢复目录修改时间。能否交付、残留链接数 | `(false, 1)` | `(false, 0)`。同次拖动拒收，重新拖动可建 Y、X |
| 面板选两个目录。提交前，假家里的默认管理目录改指第二处的子目录。能否交付、残留链接数 | `(false, 1)` | `(false, 0)`。撤去测试链接后两处都能建盘 |
| 保留访达的两条路径，撤 S、把 S 指到别处、把原件改挂 T，每次恢复修改时间。前两次能否粘贴、第三次是否改答 T、链接数 | `(true, true, false, 2)` | `(false, false, true, 2)` |
| 替换整个盘符目录，保留修改时间，D 改为 T。旧名能否交给 Mac、能否移入假废纸篓、原件还在、盘符字节 | `(true, true, false, [67, 68])` | `(false, false, true, [67, 84])` |

最后一题修前 T 指原目录，两个入口共用旧表。修后还把 T 指向别处，两个入口各用一份旧表，避免先查的入口替另一个刷新。
只调交给 Mac 的资格检查。回收只用替身，修前在假废纸篓中找到了 5 字节的 one.pdf。

## 改动和代价

- 按 Apple stat(2)、futimens(2)，从[同一次查询](../../base/crates/host/src/dosdevices.rs)取设备号、文件号、修改时间和状态变更时间。原目录恢复修改时间还会更新状态变更时间。换整个目录另有目录号可比。普通文件调用的查盘间隔不变。
- [建盘](../../base/crates/host/src/calls/file_drop/paths.rs)时，先确认后续各处仍可共享，再按原次序逐处核对并创建。第一处紧接着就要核对，单盘不增加检查。
- aarch64 调试版交替八对，奇数对先旧，偶数对先新。每次取组内中位数，再取八次的中位数。两处新共享每次 7 组、每组 40 批，含选名、写链接、诊断重定向到文件和顺查，清理另计。重开粘贴每次 9 组、每组 1000 批，含查盘，不读系统剪贴板。

| 每批微秒 | 修前 | 修后 |
|---|---:|---:|
| 两处新共享 | 1380.35 | 1522.10 |
| 重开粘贴两个文件 | 71.65 | 70.98 |

两处新共享八对都慢，中位数增加约 0.14 毫秒。粘贴有快有慢。没测桌面应用耗时。
同一目录的两种时间都没变时仍可能漏掉，尤其要验时间精度低的卷。只改链接那一头也可能不改目录时间。
最后核对后仍可换名、占号。多盘写入中途出错，已建共享仍保留。

## 复测

aarch64、x86_64 宿主分别 88、89 过，另各过一题隔离盘符变动。四个场景各架构连跑十次都过。
NT 的剪贴板、启动各架构合计 43 过。另把系统卷探测临时限在工作目录，补跑盘符、卷名和挂载各架构 9 过，已还原。
沙盒外在 Mac 仓库根执行下段，用原卷探测复测，计时只跑当前版本。假家、假废纸篓和临时目录均在 target-cx。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/drive-stamp.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/managed" KEAINIE_BASE_HOME="$work/managed/base" TMPDIR="$work"
export KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/home" "$work/trash"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib --no-run) >"$work/build" 2>&1 || { cat "$work/build"; exit 1; }
    bin=$(sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))$/\1/p' "$work/build")
    test -x "$bin"
    HOME="$work/home" "$bin" --test-threads=1 calls::file_drop:: calls::panels:: calls::clipboard:: calls::workspace:: cocoa::panels:: dosdevices:: files::places:: \
        files::tests::workspace_ files::tests::trash_revoked_drive files::tests::replaced_drives_with_same_mtime files::tests::a_drive_ files::tests::windows_names_drop_the_drive \
        files::tests::drives_given_by files::tests::plain_drives files::tests::a_file_carried_off files::tests::a_folder_hung files::tests::the_drive_root files::tests::unix_file_names
    HOME="$work/home" make -j 3 -f base/tests/panels.mk sequence BIN="$bin"
    HOME="$work/home" "$bin" --test-threads=1 --ignored --nocapture two_share_cost paste_cost 2>"$work/diagnostics" || { tail "$work/diagnostics"; exit 1; }
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- clipboard:: start:: --test-threads=1)
done
~~~

另按[拖入](drop-nested.md#沙盒外复测)验 32、64 位接收程序。隔离桌面用自造样本，拖动中从另一进程撤第二个盘再松手，核对没有新增共享。
在测试卷上重跑同一段，记录时间精度和撤盘后的结果。未验真访达、面板、系统废纸篓、跨进程和外接盘。
