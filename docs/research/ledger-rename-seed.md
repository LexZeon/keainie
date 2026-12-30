# 常驻键改名后，新运行时占用了同名键（B137⑤）

[regshare.c](../../tools/nt-answers/regshare.c) 先写 kept=9，另一个进程把 old 改成 new。
Server 2025 的 [64 位卷](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位卷](../../tools/nt-answers/small32/regshare.windows-2025.txt)各 48 行，cmp 相同。
rename 答 0 0 9，旧句柄读到原值。rename_old 答 2，rename_new 答 0。程序发起改名时的重名检查不变。
换运行时是底座自己的事，按 [ADR 0262](../adr/0262-registry-seed-from-runtime-scripts.md) 和 [0318 第 4 条](../adr/0318-one-registry-as-a-ledger.md)，
用旧种子先压短、再把改动树接到新种子上作对照。这次查常驻键，[易失键](ledger-volatile-seed.md)另有到期规则。

## 一把键的两次写入分到了两处

在 3746b1c1d 上先加题。程序在 Tmp 写 Choice=9 和子键，改名为 New，拿原句柄再写 Late=4。
第二版种子才有 NEW、Choice=3 和别的默认项。回放旧账时重新按名字查重，改名遇到已占的名字失败。
这笔账被跳过，改名前写的东西留在 Tmp，改名后写的 Late 却到了新版的 NEW。先压短再升级能读到 9，逐笔读和升级时再压短都只能读到 3。

两架构各有以下[实盘](../../base/crates/host/src/hive/tests/rename_seed.rs)和[内存账](../../base/crates/nt/src/registry/ledger/tests/rename_seed.rs)结果，内存账含一路计时。末两行为修前 x86_64 客体输出，退出码 6，未接着跑 i686。

~~~text
  left: Ok([3])
 right: Ok([9])
test result: FAILED. 1 passed; 2 failed
test result: FAILED. 2 passed; 4 failed
压短前 0 1316
old=0 choice=3 late=4 extra=7
~~~

## 何时合并

1. [改名](../../base/crates/nt/src/registry.rs)时只让开账的普通键暂占尚未改过的普通种子键。父键留着原件。只改大小写继续占名，改走或删除时恢复原件。只给这段[开账回放](../../base/crates/nt/src/registry/ledger.rs)留弱引用。运行中按块追账的旧句柄仍跟着原键。
2. [整段读完](../../base/crates/nt/src/registry/tree.rs)才合并。仍占这个名字的，把这一支按新增键写成改动树，接在原件上。保留默认值的拼法和次序，程序的值优先，没改过的默认项跟种子走。首版立即合并，连续改名会带走中间名上的默认项，删除和复用也不对。aarch64 加题后为 7 过 3 败。
3. [独占开门](../../base/crates/host/src/hive.rs)时，短尾账中有改名就检查是否占过新种子的名字。占过先压短，确保下次能分清升级前后的操作。第二版把升级后的删除和再改名当成上轮操作，实盘 3 过 2 败。普通改名未重名不提前压短。共享旧账或换账失败时，不能接着写入混在一起的两轮操作，保留原件，等能独占再试。

## 实测和代价

两种架构各有 8 项实盘、10 项内存账（含计时）通过。实盘含同进程独立开账、两种压短次序、改走后再用旧名、升级后再删或改走、换账草稿被截短、短账和长账遇到旧写者。未重名的短账仍不换文件。
内存账另比较子树、未展开的子键、空名值、值的种类和次序、描述符、易失子键、只改大小写和重复占名。没有比较两版的绝对时间。

未优化，先建 128 把键，各写一个值、改一次名。每次先接种子，单独量回放和压短，15 次取中位数。下表列首轮回归，单位微秒。
全重名时旧版跳过改名，新版要合并 128 支。树从 10960 变为 9680 字节。没有重名时都是 10960 字节。

| 架构 | 无重名，修前 → 修后 | 全重名，修前 → 修后 | 全重名，随客体题复跑 |
| --- | ---: | ---: | ---: |
| x86_64 | 2772 → 2842 | 3124 → 4907 | 4821 |
| aarch64 | 1728 → 1708 | 1938 → 3069 | 3061 |

不含落盘和实际软件启动。独占开门时，短尾账有改名也会多读一遍原件、回放查重，重名还要写树。大账的额外启动代价未量。
[客体题](../../base/tests/ledger-rename-seed.c)每种位数各用一个新家，初始化、写入、换种子后查一次，再独占压短并查两次。x86_64 和 i686 的输出相同，下面每组读数只列第一次。2 表示找不到旧名，7 是新版多给的默认值。两次重开后种子原件 cmp 一致。

~~~text
rename=0
压短前 0 1316
old=2 choice=9 late=4 extra=7
child=6
升级后 1 1228
独占树 1 861 1303
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验同进程的多份打开和客体顺序启动。
没有真换包、混用新旧二进制、真实断电或盘满。源键在新版已不存在且旧账没有建键或写入记录时，无法还原原来的内容。新旧路径变链接、目标已被其他写入改过和旧版已把两处混合的结果压成树，仍未解决。

## 复跑

在备有 rt、离线 Rust 依赖、两套 MinGW-w64、timeout 和 Python 3 的独立 Mac 树根执行。下段在沙盒中整段跑过，退出码 0。沙盒外另跑[父子共享和 regshare 两卷](ledger-shared-tree.md)。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/rename.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in x86_64 aarch64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt -p base-host --lib -- \
        rename_seed:: --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in x86_64 i686; do
    "$bits-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static base/tests/ledger-rename-seed.c -ladvapi32 -o "$work/$bits.exe"
done
for bits in x86_64 i686; do
    echo "$bits"
    drive=$work/$bits/base/drive_c
    mkdir -p "$drive" "$work/$bits/base/dosdevices"
    mv "$work/$bits.exe" "$drive/ledger.exe"
    (
        cd "$drive"
        export KEAINIE_HOME="$work/$bits"
        run_ledger() {
            timeout --foreground 45 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/ledger.exe" "$1" </dev/null
        }
        run_ledger --init
        run_ledger --write
        python3 - <<'PY'
import struct, pathlib
seed = pathlib.Path('../runtime-registry.seed')
buf = bytearray(seed.read_bytes())
assert buf[:8] == b'KNSEED07'
def u32(at):
    return struct.unpack_from('<I', buf, at)[0]
def text(at):
    size = 2 * struct.unpack_from('<H', buf, at)[0]
    return buf[at+2:at+2+size].decode('utf-16le'), at+2+size
def children(node):
    _, p = text(node+4)
    count, p = u32(p), p+4
    for _ in range(count):
        _, p = text(p)
        p += 8 + u32(p+4)
    return p
def child(node, key):
    p = children(node)
    i = p+4
    found = []
    for _ in range(u32(p)):
        if text(i+4)[0].upper() == key:
            found.append(i)
        i += u32(i)
    only, = found
    return only
p = 16 + u32(12)
nodes = [p+4+u32(p)]
user = buf[16:p].decode().rsplit('\n', 2)[1].split()[0]
for name in ['USER', user, 'SOFTWARE']:
    nodes.append(child(nodes[-1], name))
def name_bytes(s):
    return struct.pack('<H', len(s)) + s.encode('utf-16le')
def branch(name):
    body = name_bytes(name) + struct.pack('<I', 2) + name_bytes('Choice')
    body += struct.pack('<III', 4, 4, 3) + name_bytes('Extra') + struct.pack('<IIII', 4, 4, 7, 0)
    return struct.pack('<I', 4+len(body)) + body
add = branch('KEAINIEMOVEDTEST')
p = children(nodes[-1])
struct.pack_into('<I', buf, p, u32(p)+1)
for node in nodes:
    struct.pack_into('<I', buf, node, u32(node)+len(add))
buf[p+4:p+4] = add
seed.write_bytes(buf)
pathlib.Path('../expected.seed').write_bytes(buf)
PY
        python3 - <<'PY'
import struct
with open('../registry.ledger', 'rb') as f:
    _, end, _, marker = struct.unpack('<4Q', f.read(32))
    print('压短前', marker, end)
    assert marker == 0 and 0 < end < 65536
PY
        run_ledger --compact
        python3 - <<'PY'
import struct
with open('../registry.ledger', 'rb') as f:
    _, end, _, marker = struct.unpack('<4Q', f.read(32))
    print('升级后', marker, end)
    assert marker == 1
PY
        run_ledger --check
        run_ledger --check
        cmp ../expected.seed ../runtime-registry.seed
        python3 - <<'PY'
import struct
with open('../registry.ledger', 'rb') as f:
    _, end, _, marker = struct.unpack('<4Q', f.read(32))
    f.seek(16384)
    size, = struct.unpack('<I', f.read(4))
    print('独占树', marker, size, end)
    assert marker == 1 and 0 < size <= end
PY
    )
done
)
~~~
