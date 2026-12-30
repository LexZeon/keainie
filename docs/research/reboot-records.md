# 续装登记和接手时，盘符表或进度本换了文件（B137⑯）

[Server 2025 的 64 位](../../tools/nt-answers/reboot.windows-2025.txt)和 [32 位](../../tools/nt-answers/small32/reboot.windows-2025.txt)答卷中，「改名，准盖掉」在目标前写感叹号，「接着登记四回」把新请求接在原清单后。
真机只答到登记。按 [ADR 0321 第 3、4 条](../adr/0321-restart-when-nothing-is-running.md)，底座另记盘符表和进度本，在环境重开时按顺序换文件。两份记录都是 Mac 端的文件。

## 修前

复查 re-self-c-015。追加盘符时已用 Apple open(2) 的 O_NOFOLLOW，能挡住末段符号链接。硬链接也指向普通文件，写入会改到另一头。
另一个问题是接手时读完关掉进度本，随后重新按名打开写进度，最后按名删掉两份记录。这几次打开可能已经各指一份。

2026-12-28，bd06fd569 加四题，aarch64 单线程。用自己的临时 C 盘，登记拿 temp 盖 doc。修前断言摘录按下面的次序。

- 让盘符表和一行正文共用一个文件。打印登记结果、行数、是否含有本机目录名 drive_c。
- 撤掉登记后中断，给进度本另加硬链接留底。打印是否报错、留底长度和 C 盘。74 字节的留底多了一条 40 字节的进度。
- 撤登记后把进度本另存，原处放新稿。最后一题在收尾前换掉盘符表。两次都读不到新稿。

~~~text
  left: (Ok(()), 3, true)
  left: (false, 114, {"doc": "新版"})
  left: (false, None, {"doc": "新版"})
  left: (false, None, {"doc": "新版"})
test result: FAILED. 0 passed; 4 failed; 0 ignored; 0 measured; 1103 filtered out; finished in 0.08s
~~~

## 怎么认文件

- 照 Apple open(2)、lstat(2)、fstat(2) 和[留底时的检查](reboot-aside.md)，[两种记录](../../base/crates/host/src/reboot/record.rs)只认单个名字的普通文件。打开前先看类型，打开时不跟链接、不等管道，留住读过的句柄。另开写端时比较两端的设备号和文件号。
- [登记](../../base/crates/host/src/reboot.rs)时进程只记盘符表的设备号和文件号。即使上次见过同一盘，也重新读表。追加仍用一次 write(2)，从头读回整行才算成功。表失踪、被换、另有硬链接时沿用[写失败处理](reboot-drive-write.md)，不改登记值。放开进程锁后才报错或写值。
- 接手先按 Apple renameatx_np(2) 用[已有的独占改名](unheld-move.md)放好新进度本。撤登记、写进度、照单动文件和收尾前，核对记录名仍指向打开的文件。旧进度本也一样。重开后已没有上次的句柄，非空表首行连版本或混写记号都没有的，不追加也不清掉。[没有待办时的清理](../../base/crates/host/src/reboot/restart.rs)也用这个判断。
- [七项测试](../../base/crates/host/src/reboot/tests/records.rs)里，两份记录各在抄好单、撤登记、写进度、文件已换和收尾五处换件。逐次看登记值、两稿和换进来的正文。复原记录再开账，没做的做完，做过的不重做。另测同一进程第二回登记前表消失、同文换表、原表刚多了硬链接，读后写前换表和抄单时目标重名。

## 复测范围

同一进程反复开账，用 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 只查工作目录所在卷。回归覆盖宿主续装、注册表账本与通知、改名和 NT 文件、登记逻辑。略过 400 线程、另起进程和手动计时题，登记通知另建空家单跑。

两种架构各把七题另跑五轮。以下分别是宿主、单跑的登记通知、NT 和重复测试最后一轮的输出。

~~~text
aarch64
test result: ok. 154 passed; 0 failed; 3 ignored; 0 measured; 953 filtered out; finished in 15.44s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1109 filtered out; finished in 0.00s
test result: ok. 99 passed; 0 failed; 0 ignored; 0 measured; 1061 filtered out; finished in 1.58s
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 1103 filtered out; finished in 0.21s
x86_64
test result: ok. 157 passed; 0 failed; 4 ignored; 0 measured; 1060 filtered out; finished in 15.72s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1220 filtered out; finished in 0.00s
test result: ok. 99 passed; 0 failed; 0 ignored; 0 measured; 1061 filtered out; finished in 2.46s
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 1214 filtered out; finished in 0.21s
~~~

停点只模拟换件，未测两个安装进程同时写、真断电、外接卷、实际安装器或原地改写。末次检查与写、改名、删名之间仍有空当。
关掉句柄以后，设备号和文件号都复用、或重开时换入同样格式的文件，仍可能认错。盘符表和注册表仍分开写，前几行写成后另一行失败，原单有冲突的盘仍可能被跳过。

## 沙盒外复测

在有配套 rt 和两套 MinGW 的独立 Mac 验收副本根目录执行。用正常卷探测重跑单测，再用两种位数的 [restart.c](../../tools/milestones/install/restart.c) 分次启动。
让文稿和盘符表共用一个文件，登记应答 0，正文逐字节不变。去掉临时硬链接，登记应答 1，再开后原稿换名，正文仍不变。无需重启 Mac。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/record087.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$work/bin"
(
cd base
for arch in aarch64 x86_64; do
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- --test-threads=1 reboot:: hive::tests:: calls::keys::tests:: files::moves:: rename_rechecks_ link_rechecks_ --skip one_of_many_goes_on_with_what_was_left --skip what_a_dead_process_left_aside_goes_back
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
    printf '原稿' > source087.dat
    printf '正文\n' > "$work/expected"
    cp "$work/expected" reply087.txt
    ln reply087.txt "$state/reboot.drives"
    probe place 'C:\source087.dat' 'C:\moved087.dat' | grep -x 0
    cmp "$work/expected" reply087.txt
    [[ reply087.txt -ef "$state/reboot.drives" ]]
    unlink "$state/reboot.drives"
    probe which | grep -x "$bits"
    test ! -e "$state/reboot.old"
    test ! -e moved087.dat
    test "$(cat source087.dat)" = 原稿
    probe place 'C:\source087.dat' 'C:\moved087.dat' | grep -x 1
    grep -E '^C [0-9]+:[0-9]+:-?[0-9]+ /' "$state/reboot.drives"
    probe which | grep -x "$bits"
    test ! -e "$state/reboot.drives"
    test ! -e source087.dat
    test "$(cat moved087.dat)" = 原稿
    cmp "$work/expected" reply087.txt
    )
    rm -rf "${work:?}/$bits"
done
)
~~~
