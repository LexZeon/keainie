# 续装登记时盘符表写不下（B137⑯）

[Server 2025 的 64 位](../../tools/nt-answers/reboot.windows-2025.txt)和 [32 位](../../tools/nt-answers/small32/reboot.windows-2025.txt)答卷里，「接着登记四回」把新的删除和改名接在原清单后面。
按 [ADR 0321 第 4、8 条](../adr/0321-restart-when-nothing-is-running.md)和 [0370](../adr/0370-reboot-root.md)，重开时要认得登记时的目录。盘符是底座自己另记的。
记不下沿用[登记账本写失败](../adr/0318-one-registry-as-a-ledger.md)的 STATUS_REGISTRY_IO_FAILED。真机题没测这个内部故障。

## 同一盘符指过两个目录

先让 Y 盘指着甲，登记删 last。把 Y 盘改指乙，追加删 doc，或者拿 temp 盖 doc。程序退出后盘符又指回甲。
[系统调用](../../base/crates/host/src/calls.rs)原来先记目录，再写清单。前一步失败只打日志，后一步仍然成功。
原有单测把记盘和写值拆开，记不下就停在断言，走不到写值。

先把两步照原顺序搬到同一个入口，保留出错后继续写值的行为。aarch64 两题各重开账本，第一题把盘符表设成只读，第二题在表尾放另一次登记没写完的 C。
第二题的 Y 行接在 C 后面，整行以 CY 开头。接手找 Y 时两题都只找到甲，误删或覆盖甲的原稿。修前摘录如下。

~~~text
底座：重启以后要换的文件，记不下在哪个盘上（Permission denied (os error 13)），到时候换不了
assertion `left == right` failed: Ok(())
  left: {"temp": "邻件"}
 right: {"doc": "原稿", "temp": "邻件"}
assertion `left == right` failed: Ok(())
  left: {"doc": "邻件"}
 right: {"doc": "原稿", "temp": "邻件"}
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 1071 filtered out; finished in 0.06s
~~~

## 现在怎么记

- [登记入口](../../base/crates/host/src/reboot.rs)和测试共用记盘、写值的顺序。找不到管理目录、盘符表读写失败都不写登记值。报错、写值和发通知前已放开盘符记录的锁。
- 需要追加时先看上一行是否写完。照 Apple write(2) 的 O_APPEND 语义，一行只写一次，短写就停。另一个进程也可能刚写了半行，追加后重新按行查到才记进本进程。
- 合回时按 [ADR 0376](../adr/0376-reboot-root.md) 保留新表的 `+2`。旧单还在、各盘已有记录且没有进度本时，沿用旧表的 `+`。需要标明混有旧单时，先确认问号单独成行再写新版记号。
- 认不出盘根仍按[缺盘时的规则](reboot-drives.md)记一行盘符。能写下这行就可以登记，接手时跳过该盘。表和注册表没有换格式。

## 回归

删除和覆盖各测只读、残行两种情况。核对盘符表和原清单的每个字节，重开后只删甲的 last，甲乙各自的 doc 和 temp 都保留。
另测读后写前插入半行，逐个试盘符、问号和加号。再让目录占着盘符表的名字，连试两次，移开后同一登记者能重试，接手后确实换好。
[调用入口题](../../base/crates/host/src/calls/keys.rs)另起进程单跑，先等改值，登记失败时读不到值、事件不响，恢复后重试才响，核对第 7 类和原文。

2026-12-28，设 KEAINIE_BASE_TEST_LOCAL_VOLUME=1，只测本工作目录所在卷。以下是原补丁的宿主、单跑的调用入口、NT 结果，合回后复测另列。略过 400 线程和手工计时。
入口题初跑的断言都过，收尾报 DirectoryNotEmpty，事件在临时家里建了共享表。改成先独占建家，最后一起清掉，再测通过。四道续装题各架构再跑五轮，共 40/40。

~~~text
aarch64
test result: ok. 139 passed; 0 failed; 3 ignored; 0 measured; 934 filtered out; finished in 15.81s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1075 filtered out; finished in 0.01s
test result: ok. 99 passed; 0 failed; 0 ignored; 0 measured; 1052 filtered out; finished in 1.64s
x86_64
test result: ok. 142 passed; 0 failed; 4 ignored; 0 measured; 1041 filtered out; finished in 15.85s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1186 filtered out; finished in 0.01s
test result: ok. 99 passed; 0 failed; 0 ignored; 0 measured; 1052 filtered out; finished in 2.48s
~~~

同一进程反复开账，写入中断用预置残行模拟。没有制造真实盘满、断电或两个进程同时写。没有给盘符表和注册表加共同事务。
同一笔多盘登记中，前几行写好后出错，已经写的行会留下。接手可能因此跳过原单中有冲突的盘，需重新登记。
表尾留着半行时，需要加新行的登记还会失败，直到收走旧表。外部替换整个表、丢失已写的整行和最后核对后换件仍有风险。

## 沙盒外复测

在有配套 rt 和两套 MinGW 的独立 Mac 验收副本根目录跑。先用正常卷探测复跑单测，再用两种位数的 [restart.c](../../tools/milestones/install/restart.c) 分次启动。
让目录占着盘符表的名字，第一次 place 应答 0。移开后重开，不能出现旧单或文件改名。再次登记应答 1，再开才换名。脚本只用临时家，不要求 Mac 重启。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/record015.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$work/bin"
(
cd base
for arch in aarch64 x86_64; do
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- --test-threads=1 reboot:: hive::tests:: calls::keys::tests:: files::moves:: rename_rechecks_ link_rechecks_ --skip one_of_many_goes_on_with_what_was_left
    KEAINIE_BASE_HOME="$KEAINIE_HOME/notify-$arch" cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- --ignored --test-threads=1 failed_drive_record_does_not_notify
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- --test-threads=1 reboot:: file::tests:: share:: registry::
done
cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host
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
    "$bits-w64-mingw32-gcc" -O1 -static -municode "-DEDITION=\"$bits\"" tools/milestones/install/restart.c -o "$exe" -ladvapi32 -luser32
    cd "$state/drive_c"
    probe() { "$work/bin/keainie-base" --ntdll-start "$ntdll" "$exe" "$@" </dev/null | tr -d '\r'; }
    probe which | grep -x "$bits"
    printf '原稿' > source015.dat
    mkdir "$state/reboot.drives"
    probe place 'C:\source015.dat' 'C:\moved015.dat' | grep -x 0
    rmdir "$state/reboot.drives"
    probe which | grep -x "$bits"
    test ! -e "$state/reboot.old"
    test ! -e moved015.dat
    test "$(cat source015.dat)" = 原稿
    probe place 'C:\source015.dat' 'C:\moved015.dat' | grep -x 1
    grep -E '^C [0-9]+:[0-9]+:-?[0-9]+ /' "$state/reboot.drives"
    probe which | grep -x "$bits"
    test ! -e "$state/reboot.drives"
    test ! -e source015.dat
    test "$(cat moved015.dat)" = 原稿
    )
    rm -rf "${work:?}/$bits"
done
)
~~~
