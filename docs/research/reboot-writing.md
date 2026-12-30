# 续装写进度时原地改稿（B137⑯）

[Server 2025 答卷](../../tools/nt-answers/reboot.windows-2025.txt)的「删」把目标留空，「改名，准盖掉」在目标名前写感叹号。
[MoveFileExW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw)规定按登记次序执行。真机题只问了登记。
底座在下一次开环境时照单办事，按 [ADR 0321 第 3 条](../adr/0321-restart-when-nothing-is-running.md)，抄好单才能撤登记，每件记好进度才能动文件。

## 原来会丢什么

[换件检查](reboot-records.md)认打开的文件号，后来的[五处停点](../../base/crates/host/src/reboot/tests/recovery.rs)还核对了文件状态改变时间。
但自己写入也会改变时间。原来在草稿改名之后、进度刚写完时，直接认下当时的新时间，实际文件可能已和内存里要写的单子不同。

在 15d582e51 上只加[停点和测试](../../base/crates/host/src/reboot/tests/writing.rs)，先登记删 old，再拿 temp 盖 doc。
写好草稿还没改名时，原地改掉最后一个字节，保持长度并还原修改时间。两种架构都继续删了 old，用新版覆盖了 doc，连改过的记录也清掉了。
下列三项依次是有无报错、改稿还在不在、登记还在不在，最后是临时 C 盘。

~~~text
assertion `left == right` failed: Draft Last
  left: (false, false, false, {"doc": "新版"})
 right: (true, true, true, {"doc": "原稿", "old": "待删", "temp": "新版"})
~~~

改名前后、第一条末字节、写第二条时改开头、短一字节、目标已有文件时清草稿，修前两边各六项失败。长度题修前只跑到第一个失败处。

## 写完认哪一份

- 据 Apple pread(2)、fstat(2)、lstat(2)，[记录](../../base/crates/host/src/reboot/record.rs)从原句柄按 16 KiB 一块比全文，检查长度、读前读后的状态改变时间、路径、设备号、文件号和链接数。读不全或不相符就报错。原先核对名字和时间的停点仍在。
- [抄单](../../base/crates/host/src/reboot.rs)在草稿改名前和改名后各核一次。照 Apple write(2)、lseek(2)，写到一半出错时，从写句柄的当前位置取已写长度，只收回全文等于这段前缀的草稿。核对不了的留在原处，下一次另选空名。
- 逐件写入时，从最后一条完整记录的末尾接上，覆盖上次没写完的零头。每次等写入落盘，连单子和以前各条一起比，全部对上才接受新时间。没有改盘上格式和登记格式。
- 另测改动前一笔、接长或截短、跨块改一字节、半份草稿。恢复原文再接手，已删过的 old 下放同名新稿，重开不重删。另一次保留坏记录直接重开，逐字节核对 reboot.broken，后面的覆盖跳过，安装可能需要重跑。

## 离线复测

宿主合测 `reboot:: hive::tests:: calls::keys::tests::`，跳过会开 400 条线程的 `one_of_many_goes_on_with_what_was_left`。登记失败不通知另开空家单跑。
NT 合测 `reboot:: file::tests:: share:: registry::`。均指定单测试线程、临时家、无头、单显示器，单元测试用 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 只查手里的卷。
下表给出日志摘录。新题不含计时又各跑三轮，三轮相同。合测已含新题，不能再相加。

~~~text
aarch64 宿主  test result: ok. 158 passed; 0 failed; 7 ignored; 0 measured; 1210 filtered out; finished in 16.17s
x86_64  宿主  test result: ok. 161 passed; 0 failed; 8 ignored; 0 measured; 1324 filtered out; finished in 16.43s
aarch64 通知  test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1374 filtered out; finished in 0.00s
x86_64  通知  test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1492 filtered out; finished in 0.00s
aarch64 NT    test result: ok. 106 passed; 0 failed; 0 ignored; 0 measured; 1143 filtered out; finished in 1.61s
x86_64  NT    test result: ok. 106 passed; 0 failed; 0 ignored; 0 measured; 1143 filtered out; finished in 2.54s
aarch64 复跑  test result: ok. 9 passed; 0 failed; 1 ignored; 0 measured; 1365 filtered out; finished in 0.25s
x86_64  复跑  test result: ok. 9 passed; 0 failed; 1 ignored; 0 measured; 1483 filtered out; finished in 0.26s
~~~

### 写进度的代价

`cost_of_progress` 用未优化的测试构建，每张单子连续登记删除同一不存在的文件，仍逐件找名字、写进度、同步。
每次新建临时 C 盘和内存注册表。只计抄单、执行、收尾，七次中位，单位微秒。两批各自顺序跑，未消除系统负载差异。

| 架构 | 8 件改前 → 改后 | 128 件改前 → 改后 | 512 件改前 → 改后 |
|---|---:|---:|---:|
| aarch64 | 7014 → 6591 | 33782 → 35069 | 114654 → 109545 |
| x86_64 | 7903 → 7336 | 31871 → 32605 | 104340 → 118321 |

512 件 x86_64 中位多 13.4%，aarch64 反向浮动。每次接写都读全本，等长路径下总回读字节随件数平方增长。未测超长单和实际安装耗时。
这里用同一进程在写入期间改稿，未模拟真盘满、断电、并行写入或卷重挂。最后核对到操作之间仍有空当。重开时只能按已有记录和校验判断，不能识别换入的另一份格式正确、校验也对的进度本。

## 沙盒外复跑

在带 rt、timeout 和两套 MinGW-w64 的独立 Mac 验收树根，使用空的 target-cx。下段先跑故障题，再跑 [restart.c](../../tools/milestones/install/restart.c) 的 list 和 check。
每种位数分别登记 48 组共 336 件，再开两次核对交换、覆盖、删除和不应动的邻件。只重开临时环境，不请求系统重启。
本轮只双编了 C 题并检查脚本语法，未运行客体。普通构建会查系统卷，单测用的限卷开关在普通构建里无效。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/reboot050.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir -p "$TMPDIR" "$KEAINIE_HOME" "$work/bin"
(
cd base
for arch in aarch64 x86_64; do
    KEAINIE_BASE_TEST_LOCAL_VOLUME=1 cargo test -j 3 --offline --locked -p base-host --target "$arch-apple-darwin" --lib -- reboot::tests::writing:: --test-threads=1 --include-ignored --nocapture
done
cargo build -j 3 --offline --locked --target x86_64-apple-darwin -p base-host --lib --bin keainie-base
)
bin=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in i686 x86_64; do
    (
    export KEAINIE_HOME="$work/$bits"
    state=$KEAINIE_HOME/base
    mkdir -p "$state/dosdevices" "$state/drive_c"
    exe=$state/drive_c/restart.exe
    "$bits-w64-mingw32-gcc" -O1 -static -municode tools/milestones/install/restart.c -o "$exe" -ladvapi32 -luser32
    cd "$state/drive_c"
    probe() { timeout 45 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$exe" "$@" </dev/null | tr -d '\r'; }
    probe list 48 | grep -x 0
    test -s "$state/reboot.drives"
    probe check 48 | grep -x '不对的 0 个，单子空了'
    test ! -e "$state/reboot.todo"
    test ! -e "$state/reboot.drives"
    probe check 48 | grep -x '不对的 0 个，单子空了'
    )
    rm -rf "${work:?}/$bits"
done
)
~~~
