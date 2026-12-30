# 注册表压短和恢复时换了文件（B137⑤）

[ADR 0318 第 4～6 条](../adr/0318-one-registry-as-a-ledger.md)规定压短失败可以接着用旧账，坏账先留副本再修。
Server 2025 的 [64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)答卷各 48 行，逐字节相同。
child_reads 答 11，child_writes 答 0 0 22，died 答 3 0 66。这几题核对别的进程读到的值。这里换的是底座自己的文件，Windows 接口和盘上格式都没改。

## 出错的时机

0df0c88b4 的[开账入口](../../base/crates/host/src/hive.rs)等到文件锁后会核对文件号。独占时，接下来可能要把许多笔改动压成一棵树，或丢掉上次留下的易失键。
在旁边写好草稿再改名，两个名字可能都变了。坏账留底时也有同样的问题。以前只测过草稿名事先被占和等锁时换账。

2026-12-28 在 aarch64 上先加五题。只在本题的线程里，写好草稿或副本后用 Apple rename(2)、link(2) 换件。断言左边摘录按测试名顺序如下。

~~~text
publication_keeps_new_ledger       left: Ok([111, 108, 100])
publication_keeps_swapped_draft    left: None
publication_refuses_linked_draft   left: (false, 16384)
publication_refuses_linked_ledger  left: (false, 16384)
publication_requires_broken_copy   left: (false, 16384)
test result: FAILED. 0 passed; 5 failed; 0 ignored; 0 measured; 1119 filtered out; finished in 0.07s
~~~

- 压短时把原件移走，同名放另一份有效账本。下次打开本该读到 new，读到的却是 old。
- 移走草稿，原位放写着 other 的文件。收尾时原位空了，那个文件被当成账本搬走。
- 后三项依次给草稿加硬链接、用硬链接把空文件当成账本、把坏账副本换掉。括号里是开账是否失败和账本名字下的字节数。期待分别是 (true, 5)、(true, 0)、(true, 5)。

## 这次的改动

按 Apple open(2)、fstat(2)、lstat(2)，O_NOFOLLOW 管不到硬链接。把开账时按句柄和名字核对设备号、文件号的检查用于草稿和副本。
只认没有别名的普通文件。等锁时旧文件已被正常换下、链接数降到零，先比文件号，照旧重开新账。

- 草稿落盘后核对草稿和原件。从头记之前再看一遍坏账副本。按 Apple unlink(2)，清除失败的草稿或副本前也核对，手里的句柄一直留到收尾。
- 压短失败，先确认原件还在才能接着记。换走草稿时，本轮仍能往原账写 kept。下次重开丢掉易失键，读回 kept，原位的 other 仍在。
- 原账换件时停止本次接入，新旧两本分开重开分别读到 new、old。开账时有硬链接也拒接，去掉别名可以再开。[启动入口](../../base/crates/host/src/run.rs)沿用原来的失败处理，程序仍可运行，但该次注册表改动别的进程看不到，退出就丢了。
- 短首页分别在副本落盘后、草稿落盘后换掉副本。另测[等长坏尾](ledger-tail.md)原地修复，留底失败时连首页也不变，重试后副本和原件逐字节相同。共享打开另测已有人用时给原账加硬链接，去掉后再开，两边能看到同一次写入。

复核与改名或删除之间仍有空当。同一文件原地改内容、开账成功后再加硬链接或换件都不在这次检查范围内。
只在同一进程用临时目录和独立打开的句柄复测。没验真实断电、盘满、跨进程或真实安装包。

## 回归和复跑

宿主合测 hive、calls::keys、runtime_registry 和 reboot，NT 合测 registry、system_keys、registrar、seed、names、reboot 和 security。
只查测试所在卷，跳过 400 线程、另起进程的残留清理、系统字体和手动计时。

~~~text
aarch64 宿主  test result: ok. 128 passed; 0 failed; 5 ignored; 0 measured; 992 filtered out; finished in 15.39s
x86_64  宿主  test result: ok. 131 passed; 0 failed; 7 ignored; 0 measured; 1098 filtered out; finished in 15.45s
aarch64 NT    test result: ok. 135 passed; 0 failed; 0 ignored; 0 measured; 1034 filtered out; finished in 1.78s
x86_64  NT    test result: ok. 135 passed; 0 failed; 0 ignored; 0 measured; 1034 filtered out; finished in 2.79s
~~~

每种架构另过视图 1 项、监看 13 项和运行时登记 2 项。六道新题和原有等锁换账题每种架构单跑五轮，共 70/70。
沙盒外在备有 rt、night-tools、两套 MinGW 和 timeout 的 Mac 验收副本根目录运行。前段复验换件，末段的 [regshare.c](../../tools/nt-answers/regshare.c)
查真实父子进程的登记、通知和退出，预期两种位数各 48/48。它不在父子间制造换件。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/ledger-replace.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
cd base
for arch in aarch64 x86_64; do
  cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
    hive::tests::publication_ a_ledger_replaced_while_waiting_is_opened_again --test-threads=1
done
)
bash night-tools/small.sh regshare.c | tee "$work/scores"
awk '$1=="regshare.c" && $2==48 && $3==48 {n++} END {exit n!=2}' "$work/scores"
)
~~~
