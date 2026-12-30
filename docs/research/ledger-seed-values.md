# 注册表压短时，程序写的值正好和新种子相同（B137⑤）

Server 2025 的 [64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)
regshare 答卷各 48 行，逐字节相同。child_writes 答 0 0 22，hears_same_value 答 0，spell_other 仍列 Model。
程序写入的值要能从另一份打开读到，重复写入同值不通知，覆盖时保留原名。
换运行时是底座自己的行为，依 [ADR 0262](../adr/0262-registry-seed-from-runtime-scripts.md) 和 [0318 第 4 条](../adr/0318-one-registry-as-a-ledger.md)，
种子提供默认值，压短前后应保留同一份程序改动。

## 复现

在 dc779af03 上只加测试。三份种子把同一项的默认值依次设成 1、2、3。程序只在第一份上把它改成 2。
第二份压短，第三份重开。只要压短时读过这把键，程序改过的和没改过的就一起变成了 3。没有展开、直接照抄原树的分支却能保住 2。

- [实盘](../../base/crates/host/src/hive/tests/seed_values.rs)从普通账、已有树起各试独占换文件和共享接树。另写同键的大值让它展开并达到压短门槛。核对新树位置、未改的同级值和大值。
- [NT](../../base/crates/nt/src/registry/ledger/tests/seed_values.rs)把第三份种子上逐笔回放的结果和接压短的树对照。小表、带索引的表、空值名、同值不写、未展开照抄分开试。另加两题查回放不响、改过又写回原值，均在重开读值处失败。

两架构修前相同，下面摘自 x86_64。NT 第一批含手动计时，第二批只跑后加两题。

~~~text
  left: Ok([3])
 right: Ok([2])
test result: FAILED. 0 passed; 4 failed
  left: [3, 3, 3, 3]
 right: [2, 3, 2, 3]
test result: FAILED. 3 passed; 3 failed
test result: FAILED. 0 passed; 2 failed
~~~

## 哪些值要存

[内存中的值](../../base/crates/nt/src/registry.rs)记一位 recorded。[程序实际改值和照账做](../../base/crates/nt/src/registry/ledger.rs)、
[展开改动树](../../base/crates/nt/src/registry/tree.rs)时标上。种子、本进程填的值都不标。
[按名覆盖](../../base/crates/nt/src/registry/values.rs)仍等记账成功才更新。照做一笔已记的改值时，如果种类和字节都相同，
只补标记，不动时间、拼法和通知。新请求写入同值仍不记账。删值时标记随值走。

压短时，即使名字、次序、类型和字节都对得上种子，也留下账里写过的值。其余仍取种子的默认值。
盘上的两种格式都没变。只要旧树里还有值，就按写过处理，包括旧版为保留枚举次序而连带重写的值，未来可能继续沿用旧数据。
旧版已省掉的值无法从这棵树找回。没有改变删值记录的保留规则，尚未核对跨多版种子先去掉、又添回已删默认项的情况。

两架构定稿新题各得 `4 passed; 0 failed`、`8 passed; 0 failed`。同值回放后再改，监看仍响。删值、删键再开都未带回旧值。

## 代价

未优化，关闭调试信息和增量。512 项中每隔一项写 16 字节，共写 256 项。在同一对已经展开的树上量 Registry::tree，
每组连压 10 次取平均，15 组取中位，单位纳秒。不含开账、读盘和写盘。两架构 Value 都是 56 字节，修前后相同。

| 种子和这 256 项 | 改动树字节 | x86_64 | aarch64 |
| --- | ---: | ---: | ---: |
| 不同 | 11148 → 11148 | 502237 → 495204 | 318337 → 375291 |
| 相同 | 516 → 11148 | 398854 → 494408 | 254112 → 297850 |

相同时多写 10632 字节。不同的一组时间有波动，没量整套软件的启动。

## 客体顺序重开

用[原有大值题](../../base/tests/ledger-shared-tree.c)。头两次启动写两版。临时种子按
[缓存头](../../base/crates/host/src/runtime_registry.rs)和[键布局](../../base/crates/nt/src/seed.rs)添入第二版，第三次启动让底座压短。
撤去这个默认值，第四次启动再逐字节查。第一次做夹具按前缀查出了多个子键，改用本题种子里的完整 SID。没有改 rt 或用户环境。
两种位数均得下列输出。每次启动也报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未跑父子题。

~~~text
--write 262147 1
--reply 262147 1
--check 262147 1
--check 262147 1
独占树 1 262923 263365
~~~

## 复验

在有 rt、timeout、两套 MinGW-w64 和空 target-cx 的独立 Mac 验收树根。先复跑新题和两种位数的顺序重开。
沙盒外另跑[共享压短的父子题和 regshare 双卷](ledger-shared-tree.md#沙盒外复验)。真实换运行时还要在一次性环境里核对。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/values.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in x86_64 aarch64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt -p base-host --lib -- \
        seed_values:: --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in x86_64 i686; do
    "$bits-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -municode -static base/tests/ledger-shared-tree.c -ladvapi32 -o "$work/$bits.exe"
done
for bits in x86_64 i686; do
    drive=$work/$bits/base/drive_c
    mkdir -p "$drive" "$work/$bits/base/dosdevices"
    mv "$work/$bits.exe" "$drive/ledger.exe"
    (
        cd "$drive"
        export KEAINIE_HOME="$work/$bits"
        run_ledger() {
            timeout --foreground 45 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/ledger.exe" "$1" </dev/null
        }
        run_ledger --write
        run_ledger --reply
        # 按 seed.rs 的格式，给一次性种子加上和第二次写入相同的默认值。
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
data = bytes(((i*31) ^ (i>>9) ^ 2) & 255 for i in range(262147))
body = name_bytes('KeainieSharedTreeTest') + struct.pack('<I', 1) + name_bytes('data')
body += struct.pack('<II', 3, len(data)) + data + struct.pack('<I', 0)
entry = struct.pack('<I', 4+len(body)) + body
p = children(nodes[-1])
struct.pack_into('<I', buf, p, u32(p)+1)
for node in nodes:
    struct.pack_into('<I', buf, node, u32(node)+len(entry))
buf[p+4:p+4] = entry
seed.rename('../original.seed')
seed.write_bytes(buf)
PY
        cp ../runtime-registry.seed ../second.seed
        run_ledger --check
        cmp ../second.seed ../runtime-registry.seed
        mv ../original.seed ../runtime-registry.seed
        run_ledger --check
        python3 - <<'PY'
import struct
with open('../registry.ledger', 'rb') as f:
    _, end, _, marker = struct.unpack('<4Q', f.read(32))
    f.seek(16384)
    size, = struct.unpack('<I', f.read(4))
    print('独占树', marker, size, end)
    assert marker == 1 and 262147 < size <= end
PY
    )
    du -sm "$CARGO_TARGET_DIR"
done
)
~~~
