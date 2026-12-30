# 共用注册表压短时原地换值（B137⑤，2026-12-29）

Server 2025 [64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)
的 regshare 原卷各 48 行，cmp 相同。child_writes 答 0 0 22，died 答 3 0 66，race 有 1200 个值、20 把子键。
另一份打开要看得见写好的内容。以下改的是底座在 Mac 上保存这些内容的方法，故障处理依据
[ADR 0318 第 1、4、6 条](../adr/0318-one-registry-as-a-ledger.md)和 [0391](../adr/0391-ledger-start.md)。

## 复现

[独占压短](ledger-rewrite.md)会把草稿换成正本。还有程序开着时不能换文件，[宿主](../../base/crates/host/src/hive.rs)
改为接一棵新树在后面，后来打开的程序从新树读起。在 302028e11 上，这条路核过回放、账尾和名字，没查算树期间前账有没有变。

先加[故障题](../../base/crates/host/src/hive/tests/shared_tree.rs)。用两次写值取得两笔长度相同、各自校验正确的记录。
在新树算好后、写出后分别按 Apple pwrite(2) 用另一把句柄把最后的 old 原地换成 new。再把当时的文件留样，改掉开机号，按恢复路径重开。
两种架构改前都答下面的结果。三项依次是压短有没有报错、有没有公布新树、重开读到什么。

~~~text
before_adding_tree / after_adding_tree
  left: (false, true, Ok([111, 108, 100]))
 right: (true, false, Ok([110, 101, 119]))
alias_before_publication
  left: (false, 131686)
 right: (true, 65697)
test result: FAILED. 2 passed; 5 failed; 0 ignored
~~~

另三处失败是写到一半添了硬链接仍公布、待接树末字节被改仍公布、第二次压短时首页的旧树位置消失仍公布。过的是新监听者加入和手动计时。

## 定稿

按 [ADR 0392](../adr/0392-ledger-shared-tree.md)，共享压短用私有副本回放旧树，留住读过的尾账。写前和补长度前各用 Apple pread(2)
逐字节核对这两段，复用 64 KiB 缓冲。新树先按长度零写，读回对上才补长度。换次开机扫描到零长度也会停下。
只在拿写锁之前取两份种子，故障点用线程自己的枚举和文件操作，没加回调。

- 两个停点都拒绝公布，模拟换次开机后读到 new。写前换值核对整份文件，写出后换值核对首页和全部已公布字节。另验同次开机重试，后来者写 next，原来那份读到 next。
- 把前一棵树等长换成含 new 的有效树，后一段大值不动。拒绝公布后，另开一份把两者都读出来。旧树位置消失或添硬链接时也停下，复原后重试成功。
- 待接树末字节被改、末尾少一个字节，两路都能接着写，重试能接树。截短题走正常开门入口，故意得到「底座：注册表的账本压不短：failed to fill whole buffer」，仍从原账读到 old。监听数变化不拦正常压短。

## 实测

test 配置，关增量编译和调试信息，单线程。先给原值接一棵树，再连续 15 次改另一个值并共享压短，每次只计 shorten，取中位微秒。
每次查新树位置，最后重开逐字节查另一个值。先跑改前再跑定稿，机器负载会变，小值波动不能说明提速。

| 原值 | 另一个值 | aarch64 改前 → 定稿 | x86_64 改前 → 定稿 |
|---|---|---:|---:|
| 64 KiB | 96 KiB | 1359 → 1082 | 1404 → 1453 |
| 1 MiB | 576 KiB | 4501 → 5114 | 6597 → 7008 |

两种架构新题含计时各 `9 passed; 0 failed`。不跑计时又各三轮，每轮 `8 passed; 0 failed; 1 ignored`。
宿主选 hive、calls::keys 和 reboot 的 tests，跳过 400 线程题。盘符写失败通知另给独立家。NT 选 registry::。新题已含在宿主内，手动计时另跑。

~~~text
aarch64 宿主 test result: ok. 149 passed; 0 failed; 6 ignored; 0 measured; 1209 filtered out; finished in 15.77s
x86_64  宿主 test result: ok. 150 passed; 0 failed; 7 ignored; 0 measured; 1325 filtered out; finished in 15.30s
独立家两边各 test result: ok. 1 passed; 0 failed; 0 ignored
NT 两边各    test result: ok. 80 passed; 0 failed; 0 ignored
~~~

旧树副本和尾账增加内存占用。以前已读过等长旧值的程序要等后续写或重开才更新。初次读取前、逐块复查后到补长度之间以及补好后仍能改写。
未处理普通追加时的原地改写、外部截短正在用的映射。未验真实断电、盘满和跨进程。

## 沙盒外复验

在有 rt、timeout、两套 MinGW-w64 的独立 Mac 验收树根跑，使用空的 target-cx。
[大值题](../../base/tests/ledger-shared-tree.c)已用 -Werror 双编，未运行。每个位数用一个新家，父进程开着键写 262147 字节，
子进程读完回写，父进程用原句柄核对。父进程退出后先核第 4 个字指向追加在前账之后的大树，再重开逐字节读回。
最后另用 regshare 对普通父子读写、通知和并发。组合命令未整段执行。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/shared-tree.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
        hive::tests::shared_tree:: --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
base=$work/bin/keainie-base
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in x86_64 i686; do
    drive=$work/$bits/base/drive_c
    mkdir -p "$drive" "$work/$bits/base/dosdevices"
    "$bits-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -municode -static base/tests/ledger-shared-tree.c -ladvapi32 -o "$drive/ledger.exe"
    (
        cd "$drive"
        export KEAINIE_HOME="$work/$bits"
        timeout --foreground 45 "$base" --ntdll-start "$ntdll" "$drive/ledger.exe" --parent </dev/null
        python3 - ../registry.ledger <<'PY'
import struct, sys
with open(sys.argv[1], 'rb') as f:
    _, end, _, marker = struct.unpack('<4Q', f.read(32))
    assert 1 < marker <= end
    f.seek(16384 + marker - 1)
    size, = struct.unpack('<I', f.read(4))
    assert size > 262147 and marker - 1 + size < end
    print('共享树', marker - 1, size, end)
PY
        timeout --foreground 45 "$base" --ntdll-start "$ntdll" "$drive/ledger.exe" --check </dev/null
    )
done
SMALL_JOBS=1 SMALL_COUNT=1 bash tools/nt-answers/small.sh "$base" "$KEAINIE_BASE_RT" "$work/check" regshare.c | tee "$work/scores"
awk '$1=="regshare.c" && $2==48 && $3==48 {n++} END {exit n!=2}' "$work/scores"
)
~~~
