# 旧程序新建又删掉的注册表键，新运行时才给了默认项（B137⑤）

[Server 2025 的 NtCreateKey](../../tools/nt-answers/windows/windows-2025.tsv) 在 new、existing 分别答 disposition=1、2。
[regshare.c](../../tools/nt-answers/regshare.c) 的 [64 位卷](../../tools/nt-answers/regshare/windows-2025.tsv)
和 [32 位卷](../../tools/nt-answers/small32/regshare.windows-2025.txt) 各 48 行，cmp 相同。部分答案如下。

~~~text
Reg/made        0 1
Reg/gone_read   1018
Reg/back        1 old=1018
Reg/back_new    2 0 5
Reg/rename      0 0 9
Reg/rename_old  2
Reg/rename_new  0
~~~

旧句柄在删除后失效，同名重建得到新键，改名保留原键的值。更换运行时的默认注册表是底座自己的事。
按 [ADR 0262](../adr/0262-registry-seed-from-runtime-scripts.md) 和 [0318 第 4 条](../adr/0318-one-registry-as-a-ledger.md)，拿升级前已经压短的结果作对照。

## 哪一把被删了

在 022100ffb 上先加[实盘题](../../base/crates/host/src/hive/tests/create_seed.rs)。旧程序新建 App，写 Choice=9，再删掉 App 或把它改成 Final。
新种子才有 APP、Choice=3 和子键 Default。旧版先压短，升级后能读到 3。直接拿新版开短账或等新版压短，原名下的 3 都找不到了。
[上一轮改名](ledger-rename-seed.md)处理的是新名字被占用，这次旧名字上的默认项在回放第一笔新建时就被当成程序的键。

[内存题](../../base/crates/nt/src/registry/ledger/tests/create_seed.rs)另比整支的名字、值、类型、顺序、类名和描述符。
两架构初测相同，实盘含一项手动计时。末行是 [64 位客体](../../base/tests/ledger-create-seed.c)的修前结果，退出码 5，脚本随即停止。
前两处错误 2 表示原名不存在，最后的 0 表示 Final 意外带来了新种子才给的 Extra。

~~~text
  left: Err(Status(3221225524))
 right: Ok([3])
test result: FAILED. 3 passed; 3 failed
test result: FAILED. 2 passed; 4 failed
removed=2/0 moved=2/0 final=0/9 extra=0
~~~

## 何时合并

- [逐笔回放](../../base/crates/nt/src/registry/ledger.rs)遇到普通键的新建，只有开账时才让它暂用[新种子还没改过的名字](../../base/crates/nt/src/registry.rs)。删除和改走都会归还名字，原来的默认项不随它走。程序运行中同名并发新建仍只有一方得到新键。
- [整段结束](../../base/crates/nt/src/registry/tree.rs)仍占名的，按新增分支接回同名种子键。旧账里真删过原默认键再建的，照旧保留替换。没改账目和改动树的格式。
- [独占开账](../../base/crates/host/src/hive.rs)时借过名字就先压短，防止升级后的删除也归还名字。换账草稿被截短或还在共享时，保留原账、停止接入。短账只涉及普通建键时，先在新种子逐段查原路径，不跟链接。没有重名就省下整本核对和额外回放，接入时仍检查回放结果。

## 实测和代价

两架构各有 8 项实盘（含计时）和 8 项内存题通过。实盘补了旧树后记账、改开机号重查、升级后主动删除、另一份开账追写、
换账草稿被截短和旧写者还在时的长短账。内存题含反复占名、两端都重名、只删子键、旧默认键真删再建、成对记下的描述符和运行中开已有键。

未优化的宿主测试在同一父键下新建 64 把键，都与种子不同名。独占重开 15 批，每批 5 次取平均，再取批间中位数。单位微秒。
首版每次都读原件并额外回放。定稿仍多一次短账预查，整本额外读盘留给可能重名、改名或本来就要压短的情况。没有量真实应用启动。

| 架构 | 修前 | 首版 | 定稿回归 | 复跑 |
| --- | ---: | ---: | ---: | ---: |
| x86_64 | 588 | 872 | 726 | 763 |
| aarch64 | 386 | 586 | 464 | 493 |

客体每种位数各开五次，初始化、写两把键、给两个原名补种子后开一次、压短再开两次。后面三次均读到原名下默认值 3，
Final 保留用户值 9，查 Extra 答 2。两种位数输出相同，种子文件前后 cmp 一致。摘录如下。

~~~text
压短前 0 1288
removed=0/3 moved=0/3 final=0/9 extra=2
升级后 1 1123
removed=0/3 moved=0/3 final=0/9 extra=2
removed=0/3 moved=0/3 final=0/9 extra=2
独占树 1 774 1216
reglink.c	46	46
reglink.c	46	46
~~~

根与底座格式、两架构全目标 Clippy 禁警告通过。底座按 registry、system_keys、seed、registrar、reboot 选 NT 测试，
按 hive、runtime_registry、calls::keys、reboot 选宿主测试，另跑接口、独立家和两项实库登记。新题除计时外已包含在回归数里。
略过起目录外程序的测试、400 线程题和其他手动计时。编译工具提示取不到 DARWIN_USER_TEMP_DIR。客体脚本的家已清。单测后清理 target-cx/home070 和 target-cx/tmp070 的组合命令被自动审批拒绝（approval request failed），未重试。

| 架构 | NT | 宿主 | key_views | key_watches | 独立家 | 实库登记 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| x86_64 | 186 | 301 | 1 | 15 | 1 | 2 |
| aarch64 | 186 | 298 | 1 | 15 | 1 | 2 |

## 范围和复跑

本题只认尾账里明记的新建普通键。已经压成整树之后才删掉的键，树里未必能区分程序新建和修改旧默认项。
旧版已把误删或误搬的结果写入树的，不能从现有记录复原。没有改链接键的新建、易失键到期或真实的运行中重名规则。

实盘共享用同进程独立打开，客体按次启动，替换的是临时家的种子。没在新旧运行时混用的真实环境里启动软件，没试真实断电、盘满。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。真父子和 regshare 两卷用[共享压短的脚本](ledger-shared-tree.md)另验。
以下在备有 rt、两套 MinGW-w64、timeout、Python 3 和离线依赖的独立 Apple 芯片 Mac 树根运行。只改本轮临时家的注册表，退出时清掉。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/created.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
export KEAINIE_BASE_NTDLL="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
for arch in x86_64 aarch64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
        a_replaced_dll_brings_its_new_classes the_runtime_registers_its_classes --ignored --test-threads=1 --nocapture)
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt -p base-host --lib -- \
        create_seed:: --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
for bits in x86_64 i686; do
    "$bits-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static base/tests/ledger-create-seed.c -ladvapi32 -o "$work/$bits.exe"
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
            timeout --foreground 45 "$work/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_NTDLL" "$drive/ledger.exe" "$1" </dev/null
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
add = branch('KEAINIEREMOVEDTEST') + branch('KEAINIESOURCETEST')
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
SMALL_JOBS=1 SMALL_COUNT=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$KEAINIE_BASE_RT" "$work/check" reglink.c | tee "$work/scores"
awk '$1=="reglink.c" && $2==46 && $3==46 {n++} END {exit n!=2}' "$work/scores"
)
~~~
