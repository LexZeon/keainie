# 拖入的文件在 DragEnter 里就改了（B162）

> 以下是 70fc2c63 的原测记录。合入现树后的结果见第一批复测。

2026-12-28，复查 `5f013922` 的强退清理和 `b25b9cb6` 的拖入检查。[ADR 0353](../adr/0353-first-hour.md) 说改过的稿子要留。这里查从哪一步开始算改过。

## 依据和复现

微软 [IDropTarget::DragEnter](https://learn.microsoft.com/windows/win32/api/oleidl/nf-oleidl-idroptarget-dragenter) 给目标数据对象。
[dragreal.c](../../tools/nt-answers/dragreal.c) 在 Enter 里就问 CF_HDROP，取文件数。[真 Windows 答卷](../../tools/nt-answers/dragreal/windows-2025.tsv) 摘行如下。

~~~text
Enter ole keys=1 pt=120,130 effect=7->1 files=2
Drop ole keys=0 pt=120,130 effect=7->1 files=2
Enter refuse keys=1 pt=392,130 effect=7->0 files=2
~~~

Apple [NSFilePromiseReceiver](https://developer.apple.com/documentation/appkit/nsfilepromisereceiver) 在文件写好后交回路径。
Mac 上松手时，底座先记住窗口，等收到承诺的文件再向它发起 OLE 拖放。此时临时文件已经在 C 盘，程序在 Enter 就能按名字打开。
[原来的核对](daily.md#第三遍第一次用的头一小时)能防登记以后等长改写再恢复时间。这里有两条更早的路。

| 登记前已在 Enter 里改写第一件并另存一件 | 旧的收尾 | 现在 |
|---|---|---|
| 继续接收 | 到 Drop 前才列整个目录，把改写和另存一起当原稿，退出时删掉 | 放开最后一份引用才清理，只删没动的第二件 |
| 拒收、没进 Drop | 以为目录没人见过，递归删掉 | 同样按交出前的记录逐件核对 |

[回放](../../base/crates/host/src/calls/file_drop/content.rs)用临时 C 盘，按上述顺序建文件表、写两份、选是否提交盘符、放开目录。
改前按原流程接收时调用 hand_over，拒收时不调。下列三项依次是改写后的字节、另存的字节和第二件是否还在。aarch64 改前两题都答了同一行。

~~~text
  left: (None, None, false)
 right: (Some([101, 100, 105, 116, 101, 100]), Some([110, 101, 119]), false)
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 768 filtered out; finished in 0.01s
~~~

## 改动和边界

[收文件的线程](../../base/crates/host/src/cocoa/incoming.rs)把已核过的名字交给 with_received。它在第一次回调前取一次文件状态，和[强退凭据](../../base/crates/host/src/files/remains.rs)一起记。
[交付](../../base/crates/host/src/calls/file_drop.rs)只复核路径，接收时留住目录。纯图片悬停时只有预告名，等松手写完并关闭 Image.png 才登记。
原来就在盘上的文件照旧交路径，不参与这项清理。清单以外的文件和链接会留下，即使它们由来源程序临时生成。

[SetFileTime 和 stat(2) 的限制](../adr/0353-first-hour.md)仍在。时间精度不够，或刚核对完就又写入、换名，仍可能认错。改过的稿子留在环境的 Temp 里，长期保存还要另选位置。
接齐以前失败、尚未向程序交出路径时仍按原规则回收整个新目录。没测真正的进程强退和同时换名。

## 实测

底座工作区离线，关闭增量和两种调试信息，编译 -j 3，测试单线程。两架构 build、全目标 Clippy 禁警告和格式通过。
宿主取 calls 和 cocoa 的 file_drop、P3 和 TIFF、first_hour_collect_keeps_edits 和 review_replaced_ticket，nt 取 clipboard。宿主默认忽略的 first_hour_drop_cost 又各单跑一遍。
以下摘自 x86_64 和 aarch64 各自的输出。两边三条新题都过，核过 `edited`、`new`、未改件，以及同名换入和不在清单里的文件。

~~~text
test calls::file_drop::content::tests::promise_enter_accept ... ok
test calls::file_drop::content::tests::promise_enter_refuse ... ok
test calls::file_drop::content::tests::promise_keeps_unlisted_and_replaced_files ... ok
test result: ok. 23 passed; 0 failed; 1 ignored; 0 measured; 870 filtered out; finished in 0.20s
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 1006 filtered out; finished in 0.03s
test result: ok. 23 passed; 0 failed; 1 ignored; 0 measured; 747 filtered out; finished in 0.14s
test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 1006 filtered out; finished in 0.02s
~~~

[普通拖放台子](../../tools/nt-answers/drop-stage.py)两种位数都答 `drop-stage OK 0069`。已有的 Y 盘在 Enter 能读，新加的 X 盘在 Drop 才能读。摘录如下。

~~~text
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
enter 333 165 keys=1 effect=7->1 files=2 [Y:\一 1.txt] open=1 [X:\third.txt] open=0
drop 333 165 keys=0 effect=1->1 files=2 [Y:\一 1.txt] open=1 [X:\third.txt] open=1
drop-stage OK 0069
~~~

## 沙盒外复测

在有配套 rt、MinGW 和 Python 3 的 Mac 仓库根运行。先跑承诺文件和凭据的定点测试，再跑 64、32 位普通文件，查两次 OK 及跨进程句柄提示是否消失。
台子只传现成路径。真实 AppKit 交付另在测试桌面按[原手测](drop.md#沙盒外手测)用两种位数的收件窗口和非私密样本核对。要选松手才生成文件的来源，确认给的是 C 盘 Temp 下 Drop- 开头的目录。另验接收和拒收时在 Enter 里提前改写、另存的两份仍在，未改件在正常退出或拒收后消失。原手测探针只读文件，提前保存要用能这样写的收件程序。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/drop-enter.XXXXXX")
trap 'rm -rf -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
export KEAINIE_BASE_HOME="$KEAINIE_HOME/base"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/trash"
(cd base && cargo test --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib -- promise_ first_hour_collect_keeps_edits --test-threads=1 &&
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
