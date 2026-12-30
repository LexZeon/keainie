# 拖进窗口的临时稿，接到哪件才收哪件（B162）

> 以下实测和输出来自 `e49210e3`。合入当前树后重跑的范围见第 1 批夜报。

Apple 的 [NSFilePromiseReceiver](https://developer.apple.com/documentation/appkit/nsfilepromisereceiver) 通过 reader 回报每个文件。
微软的 [IDropTarget::DragEnter](https://learn.microsoft.com/windows/win32/api/oleidl/nf-oleidl-idroptarget-dragenter) 已把数据对象给程序。
按 [ADR 0327](../adr/0327-file-drop.md) 和 [0353](../adr/0353-first-hour.md)，放下前就可能有人拿到文件名、在同一目录保存。
复查的是[从 Mac 拖入](drop.md#从-mac-拖入)时为图片和承诺文件建的临时目录。访达给出的现有文件不在这个清理范围里。

## 改前

复查 b25b9cb6 和 5f013922 所在的拖放和清理流程。旧版在接收时用 `contains` 查文件，放下时才用 `hand_over` 清点整个目录。
用同一临时目录里的样本分别模拟以下三种时序。旧版 aarch64 三项都是退出后读到 `None`。

| 时序 | 旧版误删的内容 | 现在的断言 |
|---|---|---|
| 收到第一件后、放下前改写 | 改成 edited 的那份 | 放下前核对不通过，读回 edited |
| 接收后另存，随后交付 | 同目录里写了 mine 的另一份 | 临时原稿消失，另存稿仍是 mine |
| 接收中断，还没交付 | 新建的整个工程子目录 | 原稿消失，子目录里的新稿仍是 mine |

```text
test calls::file_drop::content::tests::promise_cleanup_early_edit ... FAILED
test calls::file_drop::content::tests::promise_cleanup_only_received ... FAILED
test calls::file_drop::content::tests::promise_cleanup_partial ... FAILED
test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 779 filtered out; finished in 0.00s
```

## 改后

1. [拖放板](../../base/crates/host/src/cocoa/drag.m)串行回报成功的每一件。[接收端](../../base/crates/host/src/cocoa/incoming.rs)按原顺序记路径，首次登记即记文件状态和强退凭据。接不齐、同一路径重复回报或有一件被拒，整批不交。即使前面已失败，后面回报成功的原稿也有清理记录。
2. [临时目录](../../base/crates/host/src/calls/file_drop/content.rs)只收目录里的普通单链接文件。接齐及[放下](../../base/crates/host/src/calls/file_drop.rs)时核对，单件的图片预览从核对过的句柄读，最多 128 MiB。纯图片按自己写 Image.png 的句柄登记。
3. 按 Apple fstatat(2)、unlinkat(2)、rmdir(2)，[清理](../../base/crates/host/src/files/remains.rs)在原目录句柄下逐件比设备号、文件号、链接数、长度、修改和状态改变时间。无论在哪一步中断，最后只尝试删除空目录。强退后仍按旧凭据格式验收。没回报成功的半份、来源附带的文件会留下，位置在环境的 `C:\Users\Keainie\AppData\Local\Temp\Drop-…`。
4. 时间戳精度、第一次成功回报前的写入和最后核对到删除之间再换名仍是限制。只有文件系统模拟和回调替身的结果。没有验证实际进程强退、真实来源、窗口线程时序和外接卷。

## 本地复测

在仓库根执行。测试只用新目录、内存数据和[回调替身](../../base/tests/drop-receipt.m)。包括原来三题，另测移动目录、同名替换、重复登记、硬链接和预览。默认跳过的拖放耗时题只量已有盘符，与这次的临时稿无关。

```bash
(set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/receipt.XXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_HOME="$d/home" TMPDIR="$d"
export KEAINIE_BASE_HOME="$d/home/base" KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_TRASH_TEST="$d/trash" KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$KEAINIE_BASE_HOME" "$KEAINIE_BASE_TRASH_TEST"
for arch in aarch64 x86_64; do
  (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- calls::file_drop:: files::remains::tests::first_hour_collect_keeps_edits --test-threads=1)
  (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- clipboard:: --test-threads=1)
  clang -arch "${arch/aarch64/arm64}" -mmacosx-version-min=15.0 -fobjc-arc -fblocks -Wall -Werror base/tests/drop-receipt.m -framework AppKit -o "$d/drop-$arch"
  "$d/drop-$arch"
done)
```

两架构重编后各一轮，下面依次是 aarch64、x86_64。首次 x86_64 测试时 target-cx 整个消失，原因不明，那次没计入。

```text
test result: ok. 21 passed; 0 failed; 1 ignored; 0 measured; 762 filtered out; finished in 0.21s
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 1002 filtered out; finished in 0.01s
test result: ok. 21 passed; 0 failed; 1 ignored; 0 measured; 867 filtered out; finished in 0.16s
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 1002 filtered out; finished in 0.01s
承诺回报：接齐、首件失败、回报不足、登记拒绝各收尾一次
```

## 沙盒外手验

仅供测试人员在带 rt 的测试机仓库根亲手运行，会开窗口。只用自制样本。每轮从支持文件承诺的来源拖入两件，再试中断第二件。
检查第一件、收件顺序和未接齐时是否整批拒收。另拖一张纯图片，到打印出的临时目录里改写 Image.png、留一份新稿，再关窗口。
核对改过的和新添的都在，未改的原稿已清。按 W 切换到只收文件消息的窗口复做。不操作其他功能。命令保留测试目录，核对后由测试人员清掉。

```sh
(set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/drop-real.XXXXXX")
export KEAINIE_HOME="$d/home" KEAINIE_BASE_HOME="$d/home/base" TMPDIR="$d" KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_TRASH_TEST="$d/trash" KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$KEAINIE_BASE_HOME/dosdevices" "$KEAINIE_BASE_HOME/drive_c/test" "$d/trash"
(cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host)
echo "$d"
temp="$KEAINIE_BASE_HOME/drive_c/Users/Keainie/AppData/Local/Temp"
echo "$temp"
for cpu in x86_64 i686; do
  exe="$KEAINIE_BASE_HOME/drive_c/test/macfeel-$cpu.exe"
  "$cpu-w64-mingw32-gcc" -Wall -Werror -O1 -static -o "$exe" base/tests/macfeel.c -lole32 -lshell32 -luuid -lgdi32 -ladvapi32
  (cd "$KEAINIE_BASE_HOME/drive_c/test" && env -u KEAINIE_BASE_HEADLESS -u KEAINIE_BASE_STAGE "$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe")
  find "$temp" -name 'Drop-*' -print
done)
```
