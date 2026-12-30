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

这个取舍可能让安装没做完。比如删了旧版，下一条写足长度却校验失败，新版会留在临时名。若写完并动手后文件又被截短，当时和最后一次写入中断分不出来（后来补上，见下一节）。没模拟存储设备丢掉已经落盘的写入，也没做真断电。

## 少了整条也认得出（2026-12-30）

上面的本子一条接一条往后写，正好少了末尾一条或几条，读出来就是「还没做到那里」。
[截短题](../../base/crates/host/src/reboot/tests/shortened.rs)换完一件或两件，用户在同一个名字上存了新稿，再把进度本截到每一种长度接手。修前两题都在头一个停点就红了，各有 40 种长度把新稿删了，或拿去盖了别的。

第二版的本子（记号末位 2）开头就照单子的件数留好格子，第几件写在第几格，每格 64 字节、从 64 的倍数起。本子该多长算得出来，短了、长了、当中空一格、写错格子、坏一个字节都当坏账，挪到 `reboot.broken`，剩下的不做。
单条进度的写法没变。第一版写到一半的照旧接着往后写。旧程序碰到第二版当坏账留底，不会照错的做。写进度不再把文件写长。

修后四个停点共 1280 种长度，一种也没有动过用户后来的稿。NT 那边逐字节截短、逐字节坏也都不认。写进度的耗时（未优化的测试构建，微秒，各三轮每轮七次取中位）机器忙、前后有交叠：
8 件 12985、6619、7008 变 17584、5557、7707；128 件 119193、32038、37670 变 61285、44522、47189；512 件 249852、152041、164890 变 137495、187700、214759。

## 盘写满了（2026-12-30）

APFS 写满以后连改名都答没有地方。以前当成「这一件做不成」放过去，单子收走，安装包说好重启再换的新版再也换不上，临时文件留在那里。
现在停在这一件，进度本留着，腾出地方以后再开程序时接着做。[盘满题](../../base/crates/host/src/reboot/tests/full.rs)在 24 MB 的映像上从登记完到收尾十二处各写满一回，满着连开两回再腾空，
都和没满过的结果一样，中间新版和原稿一直至少有一份在。修前停在 `Taken` 就红了：腾空以后 app 还是旧版。
没有拔过电；掉电那一半仍只靠先后次序。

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
