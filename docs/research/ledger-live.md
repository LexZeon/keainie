# 注册表用到一半，账本换了（B137⑤）

[ADR 0318 第 1、4 条](../adr/0318-one-registry-as-a-ledger.md)规定，记不下就答 STATUS_REGISTRY_IO_FAILED，不能让本地先改了。
Server 2025 的 [64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)答卷中，
child_writes 答 0 0 22，hears_same_value 答 0，hears_unvalue 答 1 2。改值要能从另一份打开读到，通知要跟着实际写入走。
换掉底座自己的账本是 Mac 上的故障，错误处理沿用[短写](ledger-short-write.md)的约定。

## 复现

[上轮](ledger-replace.md)核对了开账和独占压短。361b7c598 上已经接好账本的进程还会凭原句柄往后写。
比如 Mac 这边移走文件，把内容相同的另一份放在原名下。改值成功，实际写到移走的那份，重开原名读不到。
给原件添硬链接也能从另一个名字读到后写的内容。

2026-12-28，临时目录里先加[回归题](../../base/crates/host/src/hive/tests/live.rs)。aarch64 改前断言摘录如下。
x86_64 改前只跑了最初四题，同样都失败。

~~~text
replaced_while_open                left: Ok(())
added_alias_before_growth         left: (Ok(()), 147456)
                                 right: (Err(Status(3221225805)), 81920)
missing_name_or_symlink_to_original  left: Ok(())
flush_after_move                  assertion failed: !a.flush()
alias_before_shared_tree          assertion failed: log.shorten(&plain).is_err()
test result: FAILED. 0 passed; 5 failed; 1 ignored; 0 measured; 1133 filtered out; finished in 0.04s
~~~

## 修复和取舍

按 Apple rename(2)、link(2)、fstat(2)、lstat(2)，[宿主](../../base/crates/host/src/hive.rs)留着原句柄，开账时记下设备号、文件号和正式的绝对路径。
草稿用交接后的正式名字。写零扩容、追加一笔、共享压短接树前各查一次名字，不跟最后一段的符号链接，只认同一份且只有一个名字的普通文件。
已预留够的只查一次。读和写相同值的入口照旧。未变动文件格式、Windows 接口和默认 Wine。

- 两份独立打开。换上内容相同的新账，原句柄改值失败，事件没响，两份打开都读到 old，新旧文件逐字节没变。复原重试，事件响，另一份和关掉重开的都读到 new。
- 加硬链接再写 65537 字节，预留也没改动原账。去掉别名再写，重开逐字节核对。共享接树另测加链接后不动原账，复原后压短、重开。
- 原名消失、原名换成指回原件的符号链接，删值都失败。恢复原件再删，重开已没有这个值。
- 移走后内部 Registry::flush 答 false，复原后答 true。[续装](../../base/crates/host/src/reboot.rs)用这个结果决定能否收尾。
  [NtFlushKey](../../base/crates/host/src/calls/system.rs)原有的失败记录和返回值没改，有效键句柄仍答成功。

末次查名和写入之间仍有空当。不拦同一文件原地改写，不自动切到新账。已经映射的首页、读操作和开账本身失败后的处理沿用原实现。
同进程测换件，未模拟真实断电、盘满、跨进程抢写或安装器。

## 花了多少

两种架构均用 cargo test 的开发构建。旧版只添计时题，新版带复核。每轮各跑一次，交替谁在前，12 轮取中位。
每次新开临时账本，计时只含拿同一把键写 10000 个不同的四字节值，计时后重开核对末值。包括预留，没计进程启动、打开和最后落盘。
原始第一对和中位每次纳秒如下。多出的约 3 微秒是本机临时目录的代价，不能据此推算整包安装时间。

| 架构 | 首对改前 | 首对改后 | 中位改前 | 中位改后 |
|---|---:|---:|---:|---:|
| aarch64 | 6499 | 10058 | 6381 | 9467.5 |
| x86_64 | 8652 | 11813 | 8797 | 11818.5 |

## 回归和复跑

宿主合测 hive、calls::keys、runtime_registry、reboot。NT 合测 registry、system_keys、registrar、seed、names、reboot、security。
只在本卷和临时目录测，略过 400 线程、清除其他进程遗留文件的题及系统字体。单独测盘符记账失败不通知。新增五题再各跑五轮，共 50/50。

~~~text
aarch64 宿主  test result: ok. 133 passed; 0 failed; 6 ignored; 0 measured; 1000 filtered out; finished in 14.42s
x86_64  宿主  test result: ok. 136 passed; 0 failed; 8 ignored; 0 measured; 1106 filtered out; finished in 14.54s
aarch64 NT    test result: ok. 135 passed; 0 failed; 0 ignored; 0 measured; 1038 filtered out; finished in 1.75s
x86_64  NT    test result: ok. 135 passed; 0 failed; 0 ignored; 0 measured; 1038 filtered out; finished in 2.80s
~~~

两架构各另过键视图 1 项、键监看 13 项。下方脚本的 reglink 部分在沙盒内实跑，按原卷排序后逐字节比对。
系统不允许跨进程传递句柄。regshare 两种位数只编过，未运行。

~~~text
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
reglink x86_64 46 行相同
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
reglink i686 46 行相同
~~~

沙盒外在有 rt、两套 MinGW、timeout 的独立 Mac 验收副本根运行。先复跑换件五题和计时，再验
[reglink.c](../../tools/nt-answers/reglink.c) 各 46 行、[regshare.c](../../tools/nt-answers/regshare.c) 各 48 行。
后者核对真实父子进程间的读写、通知和退出，不制造抢写时换件。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/live.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
    cd base
    for arch in aarch64 x86_64; do
        cargo test --locked --offline -j 3 -p base-host --target "$arch-apple-darwin" --lib -- \
            hive::tests::live:: --include-ignored --nocapture --test-threads=1
    done
)
(cd base && cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host)
bin="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/"
probe() {
    local name=$1 bits=$2 expected
    shift 2
    expected="tools/nt-answers/$name/windows-2025.tsv"
    if [[ $bits = i686 ]]; then expected="tools/nt-answers/small32/$name.windows-2025.txt"; fi
    export KEAINIE_HOME="$work/$name-$bits"
    mkdir "$KEAINIE_HOME"
    "$bits-w64-mingw32-gcc" -O1 -static "tools/nt-answers/$name.c" -o "$KEAINIE_HOME/probe.exe" "$@" -ladvapi32
    (cd "$KEAINIE_HOME" && timeout --foreground 45 "$work/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$KEAINIE_HOME/probe.exe" </dev/null) >"$work/raw"
    tr -d '\r' <"$work/raw" | LC_ALL=C sort >"$work/got"
    LC_ALL=C sort "$expected" >"$work/want"
    diff -u "$work/want" "$work/got"
    echo "$name $bits $(awk 'END{print NR}' "$work/got") 行相同"
}
for bits in x86_64 i686; do probe reglink "$bits" -lntdll; done
for bits in x86_64 i686; do probe regshare "$bits" -municode; done
)
~~~
