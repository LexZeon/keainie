# 续装时原路径下换了整个目录（B137⑯）

[Server 2025 的 64 位](../../tools/nt-answers/reboot.windows-2025.txt)和 [32 位](../../tools/nt-answers/small32/reboot.windows-2025.txt)
答卷记录了删除留空、准覆盖加感叹号的登记形式。真机题只问到登记。底座接着做时认哪个目录，按 [ADR 0321 第 3、4 条](../adr/0321-restart-when-nothing-is-running.md)
和 Apple stat(2)、fstatat(2) 处理，盘根行见 [ADR 0370](../adr/0370-reboot-root.md)，版本和留底见 [ADR 0376](../adr/0376-reboot-root.md)。

## self-c-013 的两处丢稿

复查 self-d-079 的[盘根记录](reboot-drives.md)。当时已处理同一个盘符有两条不同路径。
这次在同一条路径上先后放两个目录，测试只用自己建的临时文件。

1. 先登记删 Y 盘的 doc、用 Y 盘的 src 换 C 盘的 app、用 C 盘的 temp 换 Y 盘的 app，最后删 C 盘的 last。
   在撤掉登记、尚未处理第一件时中断。挪走 Y 盘目录，在原处建同名目录，放三份别的稿子，重开账本接手。原来只核对路径，三份稿子一份都没留在原处。
2. 登记删 C 盘的 doc。写完第一条进度，原目录挪走，原处换一个目录和新稿。底座持有原目录的句柄，删除跟着走。查原路径发现还有文件，虽报失败，挪走的原稿已经删了。

2026-12-28，aarch64 改前摘录。第二题最初只测删除。

~~~text
test reboot::tests::same_root_path_after_interruption ... FAILED
test reboot::tests::same_root_path_after_note ... 底座：重启以后要换的文件没换成（C0000121）：删 \??\C:\doc
  left: {"app": "新版"}
 right: {"app": "原件", "doc": "新稿", "src": "别家的"}
  left: {}
 right: {"doc": "原稿"}
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 1057 filtered out; finished in 0.06s
~~~

## self-c-013 复测

[宿主](../../base/crates/host/src/reboot.rs)登记时把找到的盘根的设备号、目录号、建立时间与绝对路径写在同一行。接手时同盘每行都要相符。
照旧核对实际打开的源件和路径范围。写完进度、打开文件以后，删除前再查源目录，改名要等源文件落盘，再查两边盘根。复查不跟符号链接。

- 第一题还核对了搬走的原件、C 盘待装文件和后续删除。再在新目录登记一张，挪开、添文件、放回原处，仍能正常替换，进度和登记都清完。
- 第二题加测从搬走的 C 盘取件覆盖 Y 盘，核对新旧两份文稿和目标。两种操作都不能报动过文件。
- 第三题在换目录前后用同一登记者追加，再把第一行换成旧版只有路径的记录重测。冲突盘的两份文稿都留在原处，另一个盘的后续删除成功。

~~~text
test reboot::tests::same_root_path_after_interruption ... 底座：重启以后要换的文件没换成（C0000022）：删 \??\Y:\doc
底座：重启以后要换的文件没换成（C0000022）：\??\Y:\src 改成 \??\C:\app
底座：重启以后要换的文件没换成（C0000022）：\??\C:\temp 改成 \??\Y:\app
ok
test reboot::tests::same_root_path_after_note ... 底座：重启以后要换的文件没换成（C0000022）：删 \??\C:\doc
底座：重启以后要换的文件没换成（C0000022）：\??\C:\doc 改成 \??\Y:\app
ok
~~~

双架构各串行跑宿主和 NT，输出按 aarch64、x86_64 排。每组第三行是三题另跑五轮的末轮，合计 30/30。
宿主略过 400 线程题，忽略的是手工计时。注册表压短失败题在自建只读目录里预期报 `Permission denied (os error 13)`。
单测设 `KEAINIE_BASE_TEST_LOCAL_VOLUME=1`，只问手上的文件。只测本卷、同进程重开，停点返回 Interrupted。

~~~text
test result: ok. 130 passed; 0 failed; 2 ignored; 0 measured; 928 filtered out; finished in 14.15s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1048 filtered out; finished in 1.68s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 1057 filtered out; finished in 0.07s
test result: ok. 132 passed; 0 failed; 3 ignored; 0 measured; 1036 filtered out; finished in 14.94s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1048 filtered out; finished in 2.59s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 1168 filtered out; finished in 0.07s
~~~

两版混用会跳过只靠旧路径登记的盘。重挂后设备号改变也可能跳过。盘符表写失败、并发登记、最后一次核对到实际操作之间被换件仍待查。
没有模拟断电、真外接盘或真实安装包。

## self-d-083 的两次丢稿

从 [self-c-011 的续装留底](reboot-aside.md)往回查交接。之前验过[盘符改指](reboot-resume.md)和[登记时缺盘](reboot-drives.md)，
留在 `reboot.drives` 里的只有真实路径。把共享目录挪到旁边，再在原处建一个，路径还能对上。

- 登记用 C 盘 temp 覆盖 Y 盘 app、删 Y 盘 doc、删 C 盘 last。记完 temp 身份就中断，换掉 Y 盘目录，重新开账接手。原先新目录的 app 被覆盖，doc 消失。
- 登记删 Y 盘 doc。写完进度不退出，挪走目录，在新目录同名处给原件建一个硬链接。源件身份逐项一致，原先新目录的这个名字消失了。既要保住原件，也要保住另一个名字。

修前 aarch64，分别摘自两题。测试都在独立临时目录里，未碰实际环境。

~~~text
test reboot::tests::same_path_other_root_after_registration ... FAILED
  left: {"app": "新版"}
 right: {"app": "别的程序", "doc": "新稿"}
test reboot::tests::same_path_other_root_after_note ... 底座：重启以后要换的文件没换成（C0000121）：删 \??\Y:\doc
FAILED
  left: {}
 right: {"doc": "原件"}
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 1061 filtered out; finished in 0.05s
~~~

第一题还核对了 C 盘的 temp 留下、last 删掉，收完清单后在新目录重登，能把 doc 改为 saved。
第二题换入原件的硬链接后，原目录和新目录里的两个名字都在。把盘根挪回去，只有在原目录登记过的可以做。
初改只换盘符行，旧单没有留底，答 `3 passed; 1 failed`。改用版本行和独占改名后，四处中断都能找到留底。

### self-d-083 合并前复测

2026-12-28。先 aarch64，后 x86_64。各按宿主、NT 次序，宿主含续装、注册表账本和部分改名、硬链接复核，NT 含续装、文件、共享和注册表。
跳过一次起 400 个线程的题，忽略项为手动计时。五道新题另用双线程每架构复跑五轮，50/50 通过。

~~~text
test result: ok. 84 passed; 0 failed; 2 ignored; 0 measured; 980 filtered out; finished in 14.44s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1052 filtered out; finished in 1.67s
test result: ok. 86 passed; 0 failed; 3 ignored; 0 measured; 1088 filtered out; finished in 14.22s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1052 filtered out; finished in 2.62s
~~~

在同一进程独立开账，使用本卷真实文件，靠停点返回中断。未验跨进程、真断电、外接盘、不同卷的同号同创建时间目录或真实安装器。
换底座版本前有待办的可能要重跑安装器。未处理原目录不变而单独换文件、最后核对后才换目录、盘符记录写失败和并发改登记项。

## 两线合并复测

把 d 线五题放到已有 0370 的 822f31081 上，和 c 线三题一起跑。aarch64 合并前摘录如下。

~~~text
test reboot::tests::same_path_other_root_legacy_lists ... 底座：重启以后要换的文件没换成（C0000022）：删 \??\C:\doc
FAILED
test reboot::tests::same_path_other_root_mixed_versions ... FAILED
Error: Os { code: 2, kind: NotFound, message: "No such file or directory" }
assertion failed: !folder.resume(&drives, false)?
test result: FAILED. 6 passed; 2 failed; 0 ignored; 0 measured; 1063 filtered out; finished in 0.17s
~~~

- 第一题原来没留下旧单。现在登记后、抄完、撤登记、写完首笔四处分别接手。登记单留在 `reboot.old`，旧进度本逐字节核对，已有同名留底时保留在 `reboot.old.todo.2`。
- 第二题旧本没记 Y 盘，接手时误用了后来登记的目录。现在两版记号并存时，模拟子进程只收旧本，再次开门才留新单，两件都不执行。
- 旧记号 `+` 也用于 0370。补一题在撤登记后换回带完整身份行的旧表，接手还能删原件。原有的旧路径行与新登记同在一张单上时，仍跳过冲突盘，继续处理无关盘。
- [实现](../../base/crates/host/src/reboot.rs)沿用 0370 的设备号、目录号、建立时间和真实路径，取真实路径后立即复查。新版本行写 `+2`。重挂后设备号变化会跳过，可能需要重跑安装器。

2026-12-28，先 aarch64，后 x86_64。各列宿主、NT、盘根九题第五轮。两架构各重跑五轮，90/90。
沿用 c 线的本卷单测设置 `KEAINIE_BASE_TEST_LOCAL_VOLUME=1`，略过 400 线程题和手动计时。只验同进程重开。

~~~text
test result: ok. 136 passed; 0 failed; 2 ignored; 0 measured; 934 filtered out; finished in 14.72s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1052 filtered out; finished in 1.66s
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 1063 filtered out; finished in 0.19s
test result: ok. 138 passed; 0 failed; 3 ignored; 0 measured; 1042 filtered out; finished in 15.13s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1052 filtered out; finished in 2.71s
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 1174 filtered out; finished in 0.20s
~~~

## 沙盒外复测

在有配套 rt 和两套 MinGW 的 Mac 验收副本根目录执行。用正常卷探测跑单测，再用 [restart.c](../../tools/milestones/install/restart.c)
先后启动两个进程。第一回登记后更换 Q 盘目录，第二回启动时新旧两份 temp 都要在。重新登记后，只有新目录里的 temp 应改成 app。
两种位数分别用自己的临时家。这里只用 place 和 which，不要求系统重启。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/root013.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$work/bin"
(
cd base
for arch in aarch64 x86_64; do
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- --test-threads=1 reboot:: hive::tests:: files::moves:: rename_rechecks_ link_rechecks_ --skip one_of_many_goes_on_with_what_was_left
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
    q="$KEAINIE_HOME/共享 目录"
    old="$KEAINIE_HOME/原处"
    mkdir -p "$state/dosdevices" "$state/drive_c" "$q"
    exe=$state/drive_c/restart.exe
    "$bits-w64-mingw32-gcc" -O1 -static -municode "-DEDITION=\"$bits\"" tools/milestones/install/restart.c -o "$exe" -ladvapi32 -luser32
    ln -s "$q" "$state/dosdevices/q:"
    cd "$state/drive_c"
    probe() { "$work/bin/keainie-base" --ntdll-start "$ntdll" "$exe" "$@" </dev/null | tr -d '\r'; }
    printf '原稿' > "$q/temp"
    probe place 'Q:\temp' 'Q:\app' | grep -x 1
    grep -Fx '+2' "$state/reboot.drives"
    grep -E '^Q [0-9]+:[0-9]+:-?[0-9]+ /' "$state/reboot.drives"
    mv "$q" "$old"
    mkdir "$q"
    printf '新稿' > "$q/temp"
    probe which | grep -x "$bits"
    test ! -e "$state/reboot.drives"
    test "$(cat "$old/temp")" = 原稿
    test "$(cat "$q/temp")" = 新稿
    test ! -e "$old/app"
    test ! -e "$q/app"
    probe place 'Q:\temp' 'Q:\app' | grep -x 1
    probe which | grep -x "$bits"
    test ! -e "$q/temp"
    test "$(cat "$q/app")" = 新稿
    test "$(cat "$old/temp")" = 原稿
    test ! -e "$old/app"
    test ! -e "$state/reboot.todo"
    test ! -e "$state/reboot.drives"
    )
done
)
~~~
