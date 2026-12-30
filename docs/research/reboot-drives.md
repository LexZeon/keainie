# 续装登记时有一次没认出盘根（B137⑯）

[Server 2025 的 64 位](../../tools/nt-answers/reboot.windows-2025.txt)和 [32 位](../../tools/nt-answers/small32/reboot.windows-2025.txt)答卷中，「没有的」也能登记。
删除的目标为空，准盖掉的目标以 `!` 开头。「接着登记四回」每次只去掉整张清单末尾的一个空字符，前面的请求原样保留。
[ADR 0321 第 4 条](../adr/0321-restart-when-nothing-is-running.md)规定，底座续装时只动登记时的目录，做不成一笔就继续下一笔。真机题只测到登记。

## 复查

[上轮](reboot-resume.md)测了登记成功、接手时改指别处。这次复查 dd2552ab1 的开账测试，往前追到[宿主的登记处](../../base/crates/host/src/reboot.rs)。
`reboot.drives` 按盘符记目录，一盘有两个不同的目录就不做。这张表只有盘符，没有每一笔的序号。
盘根不存在，或者文件夹名带换行写不进一行，原来就略过。只要另一次认出了同一盘符，前后两次请求都会落到唯一记下的目录。

- 先登记删除 y 盘的 doc，当时没有这个盘。再给 Y 盘一个有同名新稿的目录，追加删除 other 和 C 盘的 last。取走清单后中断，重开账本接手。
- 先在甲登记删除 doc。再把 Y 盘改指名字带换行的乙，追加用 C 盘的 temp 覆盖 y 盘的 app，最后删 C 盘的 last。接手时盘符又指向甲。
- 同一登记者清空登记值，把 Y 盘从甲改到乙，重新登记相同的删除，再把 Y 盘指回甲。进程里记着上回的清单，误以为没有新名字，不查乙。

aarch64 修前摘录。前两题分别丢了新稿、盖错了原件。第三题原先查是否动过文件，终版逐个核对目录和正文，另测重写时清单更长但开头相同。

~~~text
test reboot::tests::identical_list_on_another_drive_root ... FAILED
test reboot::tests::unknown_drive_after_a_known_one ... FAILED
test reboot::tests::unknown_drive_before_a_known_one ... FAILED
  left: {"app": "新版"}
 right: {"app": "原件", "doc": "留着"}
  left: {}
 right: {"doc": "新稿", "other": "邻件"}
test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 1042 filtered out; finished in 0.06s
~~~

## 哪些该做

认不出时也写一行，只写大写盘符和换行。原有的读法要求这个盘的每一行都和现在的位置一样，短行一定不合，旧读法也能拒绝。
这张清单里涉及该盘的删除、改名和覆盖全跳过，包含本来可以做的那一笔。其他盘照常处理。清单做完收走盘符记录，下一张能重新登记。

第一版补了短行，又要求登记值和进程里记着的清单一致才认追加。反过来测，先登记 Y 盘 temp 改为 app，换一位看不到 Y 盘的登记者，只加一笔删除 C 盘 last。
它把已有的 Y 盘也记成了不明，原本该做的改名被拦下。

~~~text
test reboot::tests::appending_on_c_does_not_register_y_again ... 底座：重启以后要换的文件没换成（C0000022）：\??\Y:\temp 改成 \??\Y:\app
FAILED
  left: {"temp": "新版"}
 right: {"app": "新版"}
~~~

终版去掉进程里留的清单副本，和登记项现值比。旧值按双字节对齐、末尾有两个空字符，新值更长且完整保留前面的内容，才只看追加段。整张重写或登记项已清空就重新查。
四题还核对了 C 盘的后续删除、被拒绝的待装文件、下一张清单能正常删，以及重开后进度本和盘符表已清。

## 验收

2026-12-28。每个架构按宿主、NT 的顺序。先 aarch64，后 x86_64。四项新增测试另外各跑五轮，40/40 通过。
宿主含续装、登记账本和改名、硬链接的目标复核，NT 含续装、文件、共享和注册表。跳过 400 线程题，忽略项是手工计时。

~~~text
test result: ok. 75 passed; 0 failed; 2 ignored; 0 measured; 969 filtered out; finished in 15.27s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1033 filtered out; finished in 1.69s
test result: ok. 77 passed; 0 failed; 3 ignored; 0 measured; 1077 filtered out; finished in 15.15s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1033 filtered out; finished in 2.64s
~~~

只测本工作目录所在卷。用同一进程先后开账模拟交接，停点返回 Interrupted。未做真断电、外接卷、真实安装包和并发登记。
旧版已经漏记的盘符无法补认。盘符表落盘失败、盘根在同一路径换成另一个目录、读登记值到写回之间另有人改值，这次都没解决。

## 沙盒外复测

在备有 rt 和两套 MinGW 的 Mac 工作树根跑。先以正常卷探测复跑单测，再用 [restart.c](../../tools/milestones/install/restart.c) 两种位数各登记一次缺盘改名。
另一次启动前给 Q 盘放入同名新稿，应不动它。接着在盘根明确时重新登记，下一次应改名。最后另验正常的跨进程 RunOnce。脚本只用临时环境。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/drives079.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$work/bin"
(
cd base
for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- --test-threads=1 reboot:: hive::tests:: rename_rechecks_ link_rechecks_ --skip one_of_many_goes_on_with_what_was_left
    cargo test --offline --locked -j 3 --target "$target" -p base-nt --lib -- --test-threads=1 reboot:: file::tests:: share:: registry::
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
    mkdir -p "$state/dosdevices" "$state/drive_c" "$KEAINIE_HOME/后来"
    exe=$state/drive_c/restart.exe
    "$bits-w64-mingw32-gcc" -O1 -static -municode "-DEDITION=\"$bits\"" tools/milestones/install/restart.c -o "$exe" -ladvapi32 -luser32
    cd "$state/drive_c"
    probe() { "$work/bin/keainie-base" --ntdll-start "$ntdll" "$exe" "$@" </dev/null | tr -d '\r'; }
    probe place 'Q:\temp' 'Q:\app' | grep -x 1
    grep -x Q "$state/reboot.drives"
    cd "$KEAINIE_HOME/后来"
    printf '新稿' > temp
    ln -s "$PWD" "$state/dosdevices/q:"
    cd "$state/drive_c"
    probe which | grep -x "$bits"
    test "$(cat "$KEAINIE_HOME/后来/temp")" = 新稿 && test ! -e "$KEAINIE_HOME/后来/app" || exit 1
    test ! -e "$state/reboot.drives"
    probe place 'Q:\temp' 'Q:\app' | grep -x 1
    probe which | grep -x "$bits"
    test ! -e "$KEAINIE_HOME/后来/temp"
    test "$(cat "$KEAINIE_HOME/后来/app")" = 新稿
    )
done
bash base/tests/installs.sh --process
)
~~~
