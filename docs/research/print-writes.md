# 打印到已有文件时，别的程序还在写旧稿（B174）

据微软 DOC_INFO_1 的 pOutputFile、EndDocPrinter 和 [ADR 0334](../adr/0334-base-print.md)，程序指定输出文件和结束作业是两步。
交付失败，不能把作业改投实体队列。Apple openat(2)、renameatx_np(2)、pwrite(2) 允许在改名后通过原描述符继续写旧文件。
[Server 2025 的 SV/writing_7_MoveFileEx 和 writing_7_posix](../../tools/nt-answers/two-files/save.windows-2025.txt) 也把名字和原写句柄分开查。
这里沿用[普通覆盖](cover-writes.md)的 Mac 端保稿办法。真机题问的是改名，没规定打印遇到外部写入要留几份或怎样编号。

## 问题和改动

从 d1f3377c5 起。[原来的交付](print-folder.md)已能识别整层目录换位、目标换件和不共享删除。
但打开旧稿写入的 Mac 程序不在共享表里。底座查完共享，复查文件夹和临时稿，再改名。就在这几步里，
旧稿即使一直是同一份，刚写入的内容也会随着最后一个名字消失。拖出虚拟文件只用空名，没走覆盖这一步。

- [输出文件](../../base/crates/host/src/files/output.rs)仍只在最初选中的目录里操作。打印已有文件时先试读写，权限不够仍试只写，没改原件权限。直接用这一个描述符，从查共享前开始听。作业写稿的回调早已结束。
- [登记和复核](../../base/crates/host/src/files/moves/writes.rs)沿用 Apple kqueue(2) 的 NOTE_WRITE、NOTE_EXTEND。核对原描述符和目录项的设备号、文件号、状态变动时间及只读位。临交付前再看原稿和原名。听到写入、长度或写入时间变了、名字换件，就拒绝这次交付，清理自己的临时稿。文件号不固定的盘只做身份和属性复核。
- 最后一查后到改名刚结束仍可写。依 Apple fstat(2)、clonefile(2)，若原稿已经没有名字且检测到改写，从手里的描述符克隆到原目录。二号已存在就试三号。另有硬链接能读回内容，不多留。正名已经交付成功就不再移动它，留副本失败也不重交。

## 分步复现

[宿主题](../../base/crates/host/src/files/moves/aside_writes/print.rs)用虚拟设备选址、开始、写七字节 RAW、结束和关句柄。
在同一线程安排另一个文件描述符只读、等长改写、改写后恢复写入时间、追加或截短。每种试只有正名、经另名动手后保留另名、经另名动手后删另名。
后两个时点另试父目录换位。检查作业返回值、正名内容和文件号、原有二号、三号副本、硬链接、邻居和目录项数。

| 插入时点 | 组数 | aarch64 修前错 | aarch64 修后错 | x86_64 修后错 |
| --- | ---: | ---: | ---: | ---: |
| 查完共享，尚能拒绝 | 15 | 13 | 0 | 0 |
| 末次核对后，改名前 | 30 | 16 | 0 | 0 |
| 改名刚返回 | 30 | 16 | 0 | 0 |

第一行含只读后移除另名，状态变动也要重新选址。后两行各有四种写法、两种未留另名的情况、两种目录位置。以上是固定时序，不能推算日常丢稿率。

~~~text
覆盖后 RestoreTime 另名=None 换目录=false 结束=Some(1) 正名=private 副本=None
打印覆盖后 共 30 组，错 16 组
打印查完共享 共 15 组，错 13 组
打印覆盖前 共 30 组，错 16 组
~~~

首版只解决了第一行。用本机临时文件分别打开、写 old、删掉名字，再用同一个描述符调用 fclonefileat，实测如下。

~~~text
O_WRONLY fclonefileat=-1 errno=9
O_RDWR fclonefileat=0 errno=0
~~~

据此调整打开方式。另测 0200、0400、0600 三种权限，检查别名权限和内容。连续三次写旧稿恢复时间，拒绝后重新选址均成功。

## 复测与耗时

根和底座格式、底座双架构全目标 Clippy 禁警告通过。宿主测试包含虚拟打印、拖出、改名、名字表、查占用和凭据替换。
两种架构各跑五轮新题，含下面汇总中的一轮。三项忽略的手动测试另外各过一次，含 512 页和 2048 方图的内存测试。
以下摘自 x86_64，末行是 NT 文件和共享。

~~~text
打印覆盖后 共 30 组，错 0 组
打印查完共享 共 15 组，错 0 组
打印覆盖前 共 30 组，错 0 组
test result: ok. 161 passed; 0 failed; 3 ignored; 0 measured; 1395 filtered out; finished in 3.34s
pages=1 pdf=12590707 peak=97030144
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 1556 filtered out; finished in 3.21s
test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 1235 filtered out; finished in 0.00s
~~~

aarch64 调试版每批 60 份虚拟作业，每次取七批的中位，六对轮换先后，单位为每份纳秒。含选址、写稿、同步和改名，没制造冲突。

~~~text
修前 2782581 4077672 4311402 4359891 4243379 4379928
修后 2785715 4292396 3978368 4568503 4254888 4377378
~~~

六个中位数再取中位，4.277 → 4.274 毫秒。批间波动大，不能据此说变快。没量软件里渲染和打印整份文档的时间。

## 局限和外验

- 末次查名后还有换件的空当。改名后只取一次事件，之后写入、尚未刷出的映射写仍可能丢。后来[登记监听失败](cover-watch.md)时拒绝交付，保留目标。
- 文件只能写不能读、盘满、不支持克隆或文件号不固定时，不能保证有副本。已有另名时不留，之后另名又被删也无法补救。只改属性或链接数可能使交付前的复核拒绝本次作业。
- 仅验同进程的多个描述符。未验真实跨进程、外盘、应用和断电。客体会查树外字体，另有一个旧题会起系统进程，均留在沙盒外跑。没用真实打印机或打印队列。
- 在有配套 rt、两套 MinGW-w64 和 timeout 的独立 APFS 验收树根运行。下段复跑宿主题，再跑两种位数的 print.c。组合脚本仅查语法和 ShellCheck。实际软件并发保存仍需另验。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/print-writes.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash" KEAINIE_BASE_RT="$PWD/rt"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/trash"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--locked -j 3 --target "$arch-apple-darwin")
        cargo clippy "${args[@]}" --all-targets -- -D warnings
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --nocapture --include-ignored \
            files::moves:: files::tests::cover_check:: files::nolinks:: files::names:: print::tests:: \
            print::device::tests:: files::remains::tests::review_replaced_ticket
        cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 file::tests:: share::tests::
    done
    cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$PWD/rt" "$work/small" print.c
~~~
