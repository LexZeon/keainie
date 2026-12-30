# 续装时遇到开着的目标或改指的盘符（B137⑯）

真 Windows Server 2025 的 [64 位](../../tools/nt-answers/reboot.windows-2025.txt)和 [32 位](../../tools/nt-answers/small32/reboot.windows-2025.txt)答卷里，允许覆盖的目标前有 `!`，删除的目标留空。
普通改名时目标已经打开，即使共享读写删，[64 位](../../tools/nt-answers/rename/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/rename.windows-2025.txt)的 `Rename/open_1` 都答 `c0000022`，原名和内容都保留。
真机卷分别问了登记和改名。续装中断后如何接手，按底座的 [ADR 0321 第 3、4 条](../adr/0321-restart-when-nothing-is-running.md)验。

## 两次停下再接手

[前次五个停点](reboot-ledger.md)核对单次替换，[源件测试](reboot-source.md)核对打开前换稿。
两组测试各有一套开账、登记、中断、收尾的写法。这次在[宿主单测](../../base/crates/host/src/reboot.rs)里合用 Folder 的一套。
每次从空的 Session Manager 键接上磁盘账本，登记后落盘，中断时查「没有待办」的记号已失效。指定停点以外的 I/O 错误不算中断。
最后重开，查登记值、reboot.todo 和 reboot.drives 都没了，全新开门也没有再动文件。只改测试。

- `resuming_past_an_open_target_keeps_both_files` 在记下 temp 后停。以共享读写删打开 app，接手做普通覆盖，记下下一件再停。
  按目录核对三份文件，再从打开的句柄读回「原件」。关掉句柄后接手只删 last。重新登记同一笔覆盖，这回只剩 app，内容是「新版」。
- `resuming_with_a_remapped_drive_skips_both_ends` 让 Y 盘先指向甲。记下 C 盘的 temp 后停，改指乙，再做覆盖 Y 盘的 app 和删除 doc。
  记下第三件时再停，甲、乙和 C 盘应逐件不变。改回甲后只删 C 盘的 mid 和甲的 last。乙的同名文件全留，甲的 app、doc 和 C 盘的 temp 也都留。

两题都在下一件已记下时才解除限制。如果失败后还没写下一条就中断，按第 3 条，源件仍是那一份时会重试。本轮不保证这种情况下也跳过。

## 故意改错

aarch64 改前 `reboot::` 20 项全过。先用旧的测试写法加两题，连同原有接手删除题共三题通过。
再在独立副本把普通覆盖换成 POSIX 覆盖，并让接手时按当前的 C、Y 盘重算登记位置。只跑这三题，两个新断言都报错。

~~~text
test reboot::tests::resuming_past_an_open_target_keeps_both_files ... FAILED
  left: {"app": "新版", "last": "后续"}
 right: {"app": "原件", "last": "后续", "temp": "新版"}
test reboot::tests::resuming_with_a_remapped_drive_skips_both_ends ... FAILED
  left: {"app": "新版", "last": "留着"}
 right: {"app": "邻件", "doc": "新稿", "last": "留着"}
test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 1020 filtered out; finished in 0.09s
~~~

## 本轮核对

两道新题在每个架构各复跑五轮，20/20 通过。每轮都有三条预期的拒绝记录。宿主跑了 reboot、hive 和改名、硬链接的目标重查，NT 跑了 reboot、file 的单测、share 和 registry。以下摘自两架构输出，先 aarch64，后 x86_64。

~~~text
底座：重启以后要换的文件没换成（C0000022）：\??\C:\temp 改成 \??\C:\app
底座：重启以后要换的文件没换成（C0000022）：\??\C:\temp 改成 \??\Y:\app
底座：重启以后要换的文件没换成（C0000022）：删 \??\Y:\doc
test result: ok. 71 passed; 0 failed; 2 ignored; 0 measured; 950 filtered out; finished in 13.51s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1028 filtered out; finished in 1.75s
test result: ok. 73 passed; 0 failed; 3 ignored; 0 measured; 1058 filtered out; finished in 13.84s
test result: ok. 97 passed; 0 failed; 0 ignored; 0 measured; 1028 filtered out; finished in 2.70s
~~~

只查临时目录所在卷，跳过 400 线程题和默认忽略的手工计时。原账本压缩题会把自己的临时目录设成只读，报 `Permission denied (os error 13)` 后核对旧账仍能写。
新题同进程顺序重开，以返回 Interrupted 模拟停点。未验强退、真断电、外接卷、并发改指、其他进程实际占用或真实安装包。

## 沙盒外复测

在有 rt 和两种 MinGW 的 Mac 工作树根执行。先用正常卷探测重跑同一批单测。再用 [M10 自制程序](../../tools/milestones/install/restart.c)验证两种位数的顺序接手和 RunOnce，续装、首开、再开各一次，都应读到 new。后一段不制造中断或其他进程占用。

~~~bash
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/continue.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME"
(
cd base
for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- --test-threads=1 reboot:: hive::tests:: rename_rechecks_ link_rechecks_ --skip one_of_many_goes_on_with_what_was_left
    cargo test --offline --locked -j 3 --target "$target" -p base-nt --lib -- --test-threads=1 reboot:: file::tests:: share:: registry::
done
cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host
)
bash base/tests/installs.sh --process
)
~~~
