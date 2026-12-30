# 换文件时进度坏了，不能重删（B137⑫，2026-12-28）

> 以下是 70fc2c63 的原测记录。合入现树后的结果见第一批复测。

按 [ADR 0321 第三条](../adr/0321-restart-when-nothing-is-running.md)，动手前把序号、文件号和建立时间写进 `reboot.todo`，写好才动。接手的人必须知道上次要动的是哪个文件。登记的名字和先后次序仍照微软 MoveFileExW 和 [真 Windows 题](../../tools/nt-answers/reboot.c)。进度文件是底座自己的。

## 两个会丢文件的例子

在临时 C 盘登记，停在 [宿主](../../base/crates/host/src/reboot.rs) 的 `At::Moved`，重新建盘符表接手。旧代码遇到坏记录就用它前面那条，第一条坏了就从头再来。

- 先删 app，把 temp 挪到 app，留一件删 later 没做。换好以后把第一条进度的第一个字节翻一位。重开时又删 app，temp 已经没了，接下来还删了 later。
- 只登记删 doc，做完还没收起进度文件时又存了一份 doc。把最后一个字节翻一位，让只接上次工作的子进程接手，同名新文件也没了。

aarch64 改前两条断言的输出节选如下。这里只改自建测试文件，没量实际损坏概率。

~~~text
test reboot::tests::a_damaged_last_note_does_not_delete_a_new_file ... FAILED
  left: {}
 right: {"doc": "后来存的"}
test reboot::tests::a_damaged_progress_note_does_not_delete_the_replacement ... FAILED
  left: {}
 right: {"app": "新版", "later": "留着"}
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 763 filtered out; finished in 0.06s
~~~

## 接手时的分界

[读进度](../../base/crates/nt/src/reboot.rs)时，一条够 40 字节却校验不对，或序号重复、倒退，就把整本交给原来的坏账处理。宿主只拆一遍，坏的原样留在 `reboot.broken`。登记项里另有新单的照旧办理。没有改盘上格式。
末尾不足 40 字节仍按没写完处理。测试逐条试过所有截断位置；另把整本的每个字节单独翻一位，都应拒绝。宿主另验少一个字节，接手后又在动手前停下，补写的整本与原件逐字节相同，再开只删下一件。

这个取舍可能让安装没做完。比如删了旧版，下一条写足长度却校验失败，新版会留在临时名。若写完并动手后文件又被截短，和最后一次写入中断分不出来。没模拟存储设备丢掉已经落盘的写入，也没做真断电。

## 本轮核对

底座格式、两架构构建和全目标 Clippy 禁警告通过。两架构都测了 `reboot::`，x86_64 还包含重启入口两题和 `hive::tests::a_new_entry_invalidates_an_empty_day`。以下先列宿主，再列 base-nt。

~~~text
x86_64
test result: ok. 17 passed; 0 failed; 0 ignored; 0 measured; 870 filtered out; finished in 2.37s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 1023 filtered out; finished in 0.00s
aarch64
test result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 752 filtered out; finished in 2.26s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 1023 filtered out; finished in 0.01s
~~~

下面的命令只实跑了 `single`。32 位登记，64 位第一次开门，32 位再开，各读一遍。三次启动都报了同一句跨进程限制，同时接手没跑。

~~~text
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
0
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
不对的 0 个，单子空了
不对的 0 个，单子空了
~~~

## 配套运行时复测

在有 MinGW 和配套 rt 的 Mac 仓库根运行。用 [M10 原题](../../tools/milestones/install/restart.c) 登记 20 组，每组七件。换名、覆盖、先删后换和单独删除都要对，单子要空。默认用两种位数一起抢着接手，逐个等退出并查输出。只查顺序启动可用 `bash -s -- single`，这两种运行都只验正常单子。坏账、部分写入由前面的 Rust 测试定点复现。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/reboot-progress.XXXXXX")
trap 'rm -rf -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME" "$work/bin"
(cd base && cargo build --offline --locked -j 3 -p base-host --target x86_64-apple-darwin)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O1 -static -municode -o "$work/$arch.exe" tools/milestones/install/restart.c -ladvapi32 -luser32
done
cd "$work"
start_case() {
    "$work/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$1.exe" "$2" 20 </dev/null
}
start_case i686 list
if [ "${1:-}" = single ]; then
    start_case x86_64 check > out64
    start_case i686 check > out32
else
    start_case x86_64 check > out64 & first=$!
    start_case i686 check > out32 & second=$!
    failed=0
    wait "$first" || failed=1
    wait "$second" || failed=1
    test "$failed" = 0
fi
for answer in out64 out32; do
    tr -d '\r' < "$answer"
    test "$(tr -d '\r' < "$answer")" = '不对的 0 个，单子空了'
done
~~~
