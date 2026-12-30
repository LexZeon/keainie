# 拖入后立即保存的稿子，2026-12-28，B162

> 这里记录的是原分支的实测。本次合入和复测见第 1 批夜报。

无窗口复现了两种丢稿。窗口第一次拿到文件表就保存，随后接收或拒收，底座都会删掉新稿。纯图片的预定名字被先占时，写图失败也会把先到的文件删掉。改后这三题都过。真实桌面还没验。

## 收件窗口什么时候能改文件

微软 [IDropTarget::DragEnter](https://learn.microsoft.com/windows/win32/api/oleidl/nf-oleidl-idroptarget-dragenter) 给窗口一个数据对象。
[DROPFILES](https://learn.microsoft.com/windows/win32/api/shlobj_core/ns-shlobj_core-dropfiles) 里有文件路径。
Apple NSFilePromiseReceiver 在松手后把文件写进指定目录，逐件回报地址。底座收齐才把文件表给窗口。文件已在 C 盘，不用等新盘符。
[ADR 0327](../adr/0327-file-drop.md)、[ADR 0353](../adr/0353-first-hour.md) 和 [0372](../adr/0372-first-hour-four.md) 给出了回调顺序、原稿识别和按名复查的依据。

复查 5f013922 和 b25b9cb6 所在的工作树。上次解决的是登记以后等长改写又还原时间。这次查的是登记以前。

- [投递](../../base/crates/host/src/calls/file_drop.rs)以前等到 DragOver 答应接收才遍历临时夹。窗口若在 DragEnter 就改写或另存，遍历时会把新稿也登记成原件。拒收、超时或目标改变时，没走到登记就会按私有目录整个收走。
- [收件](../../base/crates/host/src/cocoa/incoming.rs)现在先让[临时夹](../../base/crates/host/src/calls/file_drop/content.rs)按回报清单逐件核对，再把它交给窗口线程。普通文件拖入和 WM_DROPFILES 的投递规则不变。单件预览按 Apple open(2)、fstat(2) 核对打开的文件，拒绝路径中的链接，读前读后核对原稿，最多读原长且不超过 128 MiB。
- 纯图悬停时就有预定名字。按 open(2) 独占创建，失败只收空目录。写出以后从原句柄取记录。两条路都在登记前再核对目录和文件，正常退出和[强退凭据](../../base/crates/host/src/files/remains.rs)用同一份记录。原分支在收件中断、尚未交出名字时仍整夹清理。合入 [c 线的逐件登记](drop-receipt.md)后，中断也只收登记过且未变的原稿，最后只删空目录。

## 无窗口复现

工作树 HEAD 为 5c064e6c，带之前各轮改动。Darwin 27.2.0 arm64，rustc 1.100.1。一次一道构建，测试单线程，未测整机负载。判据在改动前写进测试。

三件承诺文件，已有盘符。取得文件表后、提交前改写第一件，给第二件同名换稿，第三件不动。另存一份，目录里还有一个清单外的文件。分别走提交和放弃。释放后按改写、换稿、另存、清单外、未动的顺序读回，前四件要求字节相同，最后一件要消失。改前两次都是

```text
  left: [None, None, None, None, None]
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 774 filtered out; finished in 0.02s
```

把写图步骤单独提出，再让同名文件先占。改前的实际值和期望值如下。

```text
  left: None
 right: Some([109, 105, 110, 101])
```

另验预览前换文件、交付后换目录、还原时间、清理凭据、无改动释放和链接。下面的测试模拟回调时的读写，未启动 Windows 程序。原有手动计时题 first_hour_drop_cost 默认忽略。

```sh
(set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
h=$(mktemp -d "$CARGO_TARGET_DIR/early.XXXXXX")
trap 'rm -rf "${h:?}"' EXIT
unset KEAINIE_BASE_HOME
export KEAINIE_HOME="$h" TMPDIR="$h" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
cd base
for a in aarch64 x86_64; do
    cargo test --offline -j 3 --target "$a-apple-darwin" -p base-host --lib -- file_drop:: files::remains:: --test-threads=1
    cargo test --offline -j 3 --target "$a-apple-darwin" -p base-nt --lib -- clipboard:: --test-threads=1
done)
```

改后最后一遍输出如下。

```text
aarch64 base-host test result: ok. 24 passed; 0 failed; 1 ignored; 0 measured; 753 filtered out; finished in 0.20s
aarch64 base-nt test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 999 filtered out; finished in 0.02s
x86_64 base-host test result: ok. 24 passed; 0 failed; 1 ignored; 0 measured; 859 filtered out; finished in 0.14s
x86_64 base-nt test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 999 filtered out; finished in 0.08s
```

## 沙盒外由人在测试桌面复测

下面会开窗口。仓库根要有配套的 rt/。专用的 [macfeel.c](../../base/tests/macfeel.c) 加 EARLY_SAVE 编译才在 DragEnter 用 CREATE_NEW 写四字节标记，只写 C 盘临时夹下 Drop- 加 32 位十六进制数的收件目录。原版和加开关的两种位数均已编过，未运行。

每个窗口各拖两次非私密样本，要用能给出文件承诺的来源。第一次等终端打出 `Enter refuse=0 written=4` 和 Drop。按 R，再拖一次，等 `Enter refuse=1 written=4`，这次不应有 Drop。关窗后查两份标记。没看到 Enter 就没考到，普通文件和单纯像素不能代替。测试结束清掉本次临时家。

```bash
(set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1
n="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
test -f "$n"
mkdir -p "$CARGO_TARGET_DIR"
h=$(mktemp -d "$CARGO_TARGET_DIR/drag.XXXXXX")
trap 'rm -rf "${h:?}"' EXIT
export TMPDIR="$h" KEAINIE_HOME="$h" KEAINIE_BASE_PASTEBOARD="drag-${h##*/}"
(cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host)
for a in x86_64 i686; do
    export KEAINIE_BASE_HOME="$h/$a"
    c="$KEAINIE_BASE_HOME/drive_c"
    mkdir -p "$c" "$KEAINIE_BASE_HOME/dosdevices"
    "$a-w64-mingw32-gcc" -DEARLY_SAVE -O1 -Wall -Werror -static base/tests/macfeel.c -o "$c/probe.exe" -lole32 -lshell32 -luuid -lgdi32 -ladvapi32
    env -u KEAINIE_BASE_HEADLESS -u KEAINIE_BASE_STAGE "$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base" --ntdll-start "$n" "$c/probe.exe"
    for answer in accept refuse; do
        marker=$(find "$c/Users/Keainie/AppData/Local/Temp" -type f -name "early-$answer.txt")
        printf save | cmp - "$marker"
        echo "$a $answer OK"
    done
done)
```

仍有边界。按文件号和时间认稿，时间粒度不足时可能分不出等长改写。最后一次查名和删除之间仍可能换文件。正常退出保下的文件留在环境临时夹，要长期保留仍应另存。未验强退重启、跨进程并发改名和真实 AppKit 交付。
