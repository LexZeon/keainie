# 注册表恢复读到哪里停（B137⑤）

Server 2025 的 [64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和[32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)
regshare 答卷中，child_reads 是 11，child_writes 是 0 0 22，died 是 3 0 66。程序重新打开后要看见写成的值。
Mac 上哪些字节算写成了，按底座自己的 [ADR 0318 第 1、4～6 条](../adr/0318-one-registry-as-a-ledger.md)。
这次没有改 Windows 接口、账本格式或首页共享办法。

## 多读了多少

底座写值前先用零占好盘上的地方。程序在填完零后退出，或者写大值失败又重写了一个小值，已公布的账尾后面可以有很长一段零。
同次开机通常只核对到公布的账尾。换次开机，账尾和正文落盘次序不定，核对上限是文件末尾。
33bf5a531 的恢复代码先把这个范围读进一个数组，再从头查到第一处断账。数组截短后，容量一直留到接入。

在[临时账本题](../../base/crates/host/src/hive/tests/recovery.rs)中，建键、写入 one，按 Apple ftruncate(2) 留出 8 MiB 的零，
把账本里的开机号置零，重新打开。接入后改成 two，关掉再开核对。修前两架构的值都对，容量断言都未过。

~~~text
尾账 156 字节，保留 8388764 字节
test result: FAILED. 1 passed; 1 failed; 0 ignored
~~~

## 读到断处

[宿主](../../base/crates/host/src/hive.rs)按 Apple pread(2) 每次最多读 64 KiB。用 [ADR 0394](../adr/0394-ledger-follow.md)
已有的补读长度判断半笔。长度还没读齐就等下一块。长度为零、超出本次上限或校验不合的记录，到它之前为止。
[建键附带的描述符](../adr/0369-registry-create-security.md)要两条一起验完。读文件或申请空间出错就返回错误，不能拿前半段修账。

- 只有独占恢复可以收下连续的整笔。树位置不对且已公布的账尾落在半笔中，照旧从这笔开头补查。遇到整树，留下刚验过的原字节，丢掉它以前的账，重新统计树后的易失键。
- 同次开机的常规核对、共享打开和初验后接入前新追加的账，都要读满规定范围。[ADR 0391](../adr/0391-ledger-start.md) 的接入前逐块复核仍在。
- 12 个切分位置各试原件、改坏末字节、少一字节。36 组都和整段拆账相同，后两种看不到单独的建键。另试两棵树丢位置、零后接一笔完整删值、接入前换树内字节、跨块短读和补齐重试。
- 另给一块长的文件指定两块的核对范围。首块里留零、错校验或越界长度，恢复都停在前一笔，共享打开和接入都拒绝。若继续读第二块会得 UnexpectedEof。把首块换成横跨两块的真记录时确实得到了 UnexpectedEof。

## 实测

test 配置，关增量和调试信息，独占打开同一份临时账本 11 次，表中时间是 open 的中位纳秒。改开机号和接入后核值在计时外。
容量取接入前 checked_tail 的 Vec 容量，单位字节。它只反映这一份尾账，不含树、注册表本身和系统缓存。

| 架构 | 换开机号 | 预留 | 修前纳秒 | 修后纳秒 | 容量变化 |
|---|---|---:|---:|---:|---:|
| aarch64 | 否 | 64 KiB | 76542 | 42000 | 156 → 156 |
| aarch64 | 是 | 64 KiB | 4226334 | 2542375 | 65692 → 65536 |
| aarch64 | 是 | 32 MiB | 12168292 | 2768917 | 33554588 → 65536 |
| x86_64 | 否 | 64 KiB | 29167 | 33333 | 156 → 156 |
| x86_64 | 是 | 64 KiB | 2769750 | 3842542 | 65692 → 65536 |
| x86_64 | 是 | 32 MiB | 7787416 | 3824542 | 33554588 → 65536 |

修前只加最初两题，修后取各架构第一次整批手动计时。分开构建，换开机号的路径还包括同步落盘，负载会影响结果。
另把六道新题单独串行再跑一遍，按表中顺序，aarch64 为 28917、3889000、3858959 纳秒，x86_64 为 37167、3777667、3776750 纳秒。
x86_64 的两组小文件两次都比修前慢。不能由大预留这组推出日常启动都会加快。两次各组容量相同。

双架构都跑了宿主 hive::tests::、calls::keys::tests::、reboot::tests:: 和 NT 的 registry::、reboot::。
手动计时和独立家通知分开跑。400 线程的 one_of_many_goes_on_with_what_was_left 没跑。
没有启动客体或做真跨进程试验。ledger-shared-tree.c 用两套 MinGW-w64 编过，下面的脚本过 bash -n 和 ShellCheck。

~~~text
test hive::tests::recovery::last_tree_and_gap ... ok
test hive::tests::recovery::short_read_after_full_block ... ok
test hive::tests::recovery::split_creation ... ok
test hive::tests::recovery::stop_before_unreadable_block ... ok
test hive::tests::recovery::zeros_after_last_entry ... ok
新题含计时各 test result: ok. 6 passed; 0 failed; 0 ignored
NT 各        test result: ok. 87 passed; 0 failed; 0 ignored
~~~

64 KiB 是每次补读的上限。有效尾账、整树和长度仍在文件范围内的半笔仍可能很大。留损坏副本和独占压短还要核对整个原件。
没有处理其他进程截短已映射的首页、复核后再改原件、真实断电和盘满。

## 沙盒外复验

在有 rt、两套 MinGW-w64、timeout 和空 target-cx 的独立 Mac 验收树根运行。在每个一次性家里写入 262147 字节，关掉再读再改。
最后一次重开前只改该家账本的开机号、在末尾加零。另用[共用大值的脚本](ledger-shared-tree.md)验真父子和两种位数的 regshare，各 48 行。
改开机号只能重走恢复路径，不能模拟断电时落盘的次序。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/blocks131.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib hive::tests::recovery:: -- --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in x86_64 i686; do
    drive=$work/$bits/base/drive_c
    mkdir -p "$drive" "$work/$bits/base/dosdevices"
    "$bits-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -municode -static base/tests/ledger-shared-tree.c -ladvapi32 -o "$drive/ledger.exe"
    (
        cd "$drive"
        export KEAINIE_HOME="$work/$bits"
        for op in --write --reply --check; do
            if test "$op" = --check; then
                python3 - ../registry.ledger <<'PY'
import os, sys
with open(sys.argv[1], "r+b") as f:
    f.seek(32)
    boot = f.read(1)
    f.seek(32)
    f.write(bytes([boot[0] ^ 1]))
    f.truncate(f.seek(0, os.SEEK_END) + 8 * 1024 * 1024)
PY
            fi
            timeout --foreground 45 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/ledger.exe" "$op" </dev/null
        done
    )
    rm -rf "${work:?}/$bits"
done
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/ledger-shared-tree.md | sed '1d;$d' | bash
)
~~~
