# 变成链接的旧注册表路径（B137⑤）

Server 2025 [reglink 的 64 位卷](../../tools/nt-answers/reglink/windows-2025.tsv)和 [32 位卷](../../tools/nt-answers/small32/reglink.windows-2025.txt)
各 46 行，cmp 相同。[regshare](../../tools/nt-answers/regshare/windows-2025.tsv) 两种位数各 48 行也相同。摘录如下。

~~~text
Link/through       00000000 \real\in
Link/make_through  00000000 1 \real\new
Link/other_value   c0000022
Link/on_plain_open 00000000 \plain
Link/unset_open    c0000034 -
Link/unset_itself  00000000 \link
Reg/hears_unvalue  1 2
Reg/rename         0 0 9
~~~

[reglink.c](../../tools/nt-answers/reglink.c) 穿过链接建子键，查到的是目标下的全名。链接本身不能写普通值。
清空目标后仍能打开链接本身。普通键即使写了同名 REG_LINK 也还是普通键。
换运行时属于底座自己的事。按 [ADR 0262](../adr/0262-registry-seed-from-runtime-scripts.md) 和
[0318 第 4 条](../adr/0318-one-registry-as-a-ledger.md)，对照先压短再换种子、直接拿新种子读账和升级时压短三条路。

## 哪一份设置变了

在 f175ca355 上加[实盘题](../../base/crates/host/src/hive/tests/link_seed.rs)。旧版 App 是普通键，写 choice=9，删 Deep 下的 keep。
新版种子把 App 指向 Dest，那里已有 choice=3 和 Deep 下的 keep=5。直接回放时先查 App，写值时又跟到 Dest，
结果原来的 3 被改成 9。只写子键也会走到目标下面。先压短则按改动树放回旧值，能保住目标。

[内存题](../../base/crates/nt/src/registry/ledger/tests/link_seed.rs) 另查删除，目标上的值从有变成找不到。两种架构修前均如下。
第一版实盘夹具没有留住监看句柄，关闭时通知完成，三题全败。下列实盘数字已让句柄活到通知核对结束。
[客体题](../../base/tests/ledger-link-seed.c) 在临时家启动两次，给登记种子加一对键，启动第三次同时查原路径和目标。
修前 x86_64 最后一行如下，退出 6，脚本未继续跑 i686。

~~~text
内存    left: Err(Status(3221225524))
       right: Ok((1, [1, 2, 3]))
test result: FAILED. 2 passed; 5 failed
实盘    left: Ok([9])
       right: Ok([3])
test result: FAILED. 1 passed; 2 failed
choice=9 child=6 target=9 target_child=0
~~~

## 如何保留两边

- [回放](../../base/crates/nt/src/registry/ledger.rs)沿着已经解析过的名字走。有子键、明确建了普通键、写入或删除普通值，
  都能说明这一层当时是普通键。先去掉[种子带来的链接](../../base/crates/nt/src/registry.rs)，保留程序自己的值。
  原来真的穿过链接写的那笔，已经记在目标路径下。改指和清除链接目标仍操作链接本身。
- [改动树](../../base/crates/nt/src/registry/tree.rs) 有链接位，直接按位还原。先去种子目标，再放回值，避免空键仍指向别处或删掉程序同名的普通值。
  有明确删除再建才据此判定替换。只因中间一版变链接，压短时不把目标名算成删过的值。第三版恢复普通键，新默认项仍能合进来。
- 普通键改到新版种子中的链接名，沿用[暂借名字](ledger-rename-seed.md)的规则。改走时链接仍在，留在该处时按普通键还原。
  运行时改名的查重、正常查键时解析链接、账本格式均未改。

## 定稿实测

两架构各过内存 10 题（含计时）、实盘 3 题。另查目标不存在、链接自指、先建子键、同名二进制值、空键、真实链接改指和去目标、
改到链接名又改走、第三版恢复普通键。实盘在同进程内独立开两份。写原路径后，另一份能读到新值，目标的监看不响。
再直接写目标，监看响。留下一把易失键，再开两次确认压短和重读都保留两处设置。

未优化构建，先在旧键下建 128 把子键，各写一个值。新建注册表并接种子后，单独计完整回放和压短，15 次取中位微秒。
先测旧版，再测修改版。变链接时旧版改的是目标，工作内容有差别，不能据此推断实际应用启动速度。

| 架构 | 种子不变，改前 → 改后 | 变链接，改前 → 改后 | 变链接时树字节，改前 → 改后 |
| --- | ---: | ---: | ---: |
| x86_64 | 2086 → 1979 | 3362 → 1996 | 9630 → 9467 |
| aarch64 | 1287 → 1274 | 2083 → 1277 | 9630 → 9467 |

客体 x86_64、i686 各五次顺序启动，各自比较种子原件未变。每种位数的三次查询均为下表中的同一行，target_child=2 表示目标下面找不到这个子键。
两份 reglink 也逐行计分，未调底。

~~~text
压短前 0 1000
choice=9 child=6 target=3 target_child=2
升级后 0 1363
独占树 1 845 1287
reglink.c  46  46
reglink.c  46  46
~~~

## 边界和复跑

旧账单写 SymbolicLinkValue 且类型就是 REG_LINK，或者只删了这个名字，没有建键等其他记录，无法知道原来的键种类。
仅改名源键、改时间或改描述符也未必能认出。此时仍依已有键种类处理。已被旧版压到目标上的值无法分辨来路。
这次用本地构造的种子，没换真实运行时包、没混用旧版进程。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
真父子和 regshare 两卷留给[共享压短的外验](ledger-shared-tree.md)。本题在有 rt、两套 MinGW-w64、timeout、Python 3 和离线依赖的独立 Mac 树根复跑。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/linkseed.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in x86_64 aarch64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt -p base-host --lib -- \
        link_seed:: --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in x86_64 i686; do
    "$bits-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static base/tests/ledger-link-seed.c -ladvapi32 -o "$work/$bits.exe"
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
def branch(name, key, kind, data):
    body = name_bytes(name) + struct.pack('<I', 1) + name_bytes(key)
    body += struct.pack('<II', kind, len(data)) + data + struct.pack('<I', 0)
    return struct.pack('<I', 4+len(body)) + body
target = (r'\REGISTRY\USER' + chr(92) + user + r'\Software\KeainieLinkDest').encode('utf-16le')
add = branch('KeainieLinkDest', 'choice', 4, struct.pack('<I', 3))
add += branch('KeainieOldPath', 'SymbolicLinkValue', 6, target)
p = children(nodes[-1])
struct.pack_into('<I', buf, p, u32(p)+2)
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
    assert end > 0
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
SMALL_COUNT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$KEAINIE_BASE_RT" "$work/small" reglink.c
)
~~~
