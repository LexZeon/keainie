# 注册表压短后，同名重建的键又读到旧默认项（B137⑤）

Server 2025 的 [regshare.c](../../tools/nt-answers/regshare.c) 拿着旧句柄，另一进程删除后又同名建键。
[64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)各 48 行，cmp 相同。
gone_read 答 1018，back 答 1 old=1018，back_new 答 2 0 5。新旧两把键各有自己的值。
换运行时和压短是底座自己的事，依 [ADR 0262](../adr/0262-registry-seed-from-runtime-scripts.md) 和 [0318 第 4 条](../adr/0318-one-registry-as-a-ledger.md)，以同一份新种子上从头逐笔回放为对照。

## 哪一步混在了一起

在 63e38059f 上先加测试。第一份种子有 App 键和值 old。删掉 App，照原名和空类名重建，写 mine。
第二份种子在 App 下还给了 extra 和一个新子键。逐笔读时先删整把键再建，只有 mine。
压短时只比名字、类名、链接、易失和是否改过名，误把重建当成删掉 old、加上 mine。再开便多了 extra 和子键。
中间换过一份连 App 都没有的种子，再展开、压短，连 old 也会回来。

[宿主实盘](../../base/crates/host/src/hive/tests/replaced_keys.rs)分别走独占换文件和共享追加树，每种又在删、建之间试一次先压短。
两架构改前各四败，下面摘自 x86_64。另用 [NT 内存账](../../base/crates/nt/src/registry/ledger/tests/replaced_keys.rs) 比逐笔读和压短再读。

~~~text
  left: Ok([2])
 right: Err(Status(3221225524))
test result: FAILED. 0 passed; 4 failed
test result: FAILED. 2 passed; 4 failed
~~~

## 记住哪把键已移走

- [键](../../base/crates/nt/src/registry.rs)展开时记是否来自种子。成功删掉、改名移走时，父键留下按原规则换成大写的名字。写失败不留。临时新建又删的名字不进集合，128 次后压出的树一样长。
- [逐笔回放](../../base/crates/nt/src/registry/ledger.rs)遇到删除，若此次种子缺最后一段，普通父键还在，就只记这次删除。没有造出可见键，也不会触发通知。
- [改动树](../../base/crates/nt/src/registry/tree.rs)仍用原有的 GONE 和 FRESH。重建写 FRESH，整把替换。没重建或易失键已到期，写 GONE。接树时记住两种标记，下一轮展开再压也不会丢。旁边未动过的键照常接收新默认项。
- 移走的名字和首次填值前需要保留的值名放在同一个按需分配的结构里。普通键不用为这两份集合留整块地方。原有登记字体、改名、随机改树、短写和通知测试一并回归。

补测时还找到一条路径。旧账在删除前先改过值，第二份种子又暂缺这把键。改值时会补出旧路径，随后的删除误以为删的是临时键。
aarch64 补题初跑 `0 passed; 1 failed`，旧值、新默认值和子键都出现了。现在回放借旧路径时也记来处，程序明确建键的末段仍单独处理。

## 实测范围

未优化的 NT 计时题在同一父键下放 512 把带值的种子键，每隔一把删除后同名重建，共 256 把。预热后每批压短 10 次，取 15 批的单次均值中位数。
键状态只算 Rust 结构本身。另有少数父键按需分配集合，树的长度不含包住它的账目。没有量整机内存和应用启动。

| 架构 | 键状态（字节） | 树（字节） | 修前（纳秒） | 逐个查删除表（纳秒） | 定稿按序比（纳秒） |
| --- | ---: | ---: | ---: | ---: | ---: |
| x86_64 | 184 → 176 | 15422 → 12862 | 1298054 | 1572845 | 1317562 |
| aarch64 | 184 → 176 | 15422 → 12862 | 835504 | 1034429 | 850562 |

原来要为每把重建的键另存去掉 old。现在写 FRESH 后不用再存这一项，所以这批树短了 2560 字节。每个名字都查删除表的第一版变慢，定稿利用两边都是按大写名字排的，按序比较。只量这一批，不能推断普通安装速度。

两架构各跑 NT 的 registry、seed、registrar、reboot，共 114 过。宿主 hive、runtime_registry、calls::keys、reboot 在 x86_64、aarch64 分别 274、271 过。
另给独立家各过一次 failed_drive_record_does_not_notify。接口题 key_views 各 1 过，key_watches 各 15 过，3 项手动计时略过。上面包括新题的功能部分，单跑 replaced_keys 含计时各得以下输出。
按负载要求跳过 400 线程题。另有手动计时、需另装运行时等 ignored 题没有全跑。

~~~text
test result: ok. 5 passed; 0 failed; 0 ignored
test result: ok. 9 passed; 0 failed; 0 ignored
~~~

## 顺序重开

[小程序](../../base/tests/ledger-replaced-keys.c)用 MinGW-w64 编 64 位和 32 位，指定 -Werror。每种各在一个临时家顺序启动四次。
先让底座准备种子，再给它一把只有 old 的键，核对夹具后删掉重建，写 65537 字节使尾账越过压短门槛。重开并检查树的位置、长度，换一份多了 extra 的种子再开。
两次都逐字节读回 mine，old 和 extra 都答 2。每轮用 cmp 确认底座仍在用放进去的种子。两种位数输出相同。

~~~text
made=1 old=1018
mine=65537 old=2 extra=2
独占树 1 66315 66536
mine=65537 old=2 extra=2
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未在沙盒内做真父子。共享压短只验同进程独立打开。
旧树已把重建压成零散值的，无法据此还原重建。逐笔回放时普通父键也缺了或变成链接、单独删默认值后该值在中间种子消失，均未解决。未换真实运行时包。

### 复跑

独立 Mac 验收树要有 rt、两套 MinGW-w64、timeout、Python 3 和离线 Rust 依赖。下面的新题与顺序重开在沙盒内分段跑过。沙盒外另跑[真父子共享和 regshare 两卷](ledger-shared-tree.md)。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/replaced.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in x86_64 aarch64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt -p base-host --lib -- \
        replaced_keys:: --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in x86_64 i686; do
    "$bits-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static base/tests/ledger-replaced-keys.c -ladvapi32 -o "$work/$bits.exe"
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
        # ADR 0262，按 seed.rs 的格式分别造换运行时前后的两份种子。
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
for version in [1, 2]:
    buf = bytearray(seed.read_bytes())
    body = name_bytes('KeainieReplacedKeyTest') + struct.pack('<I', version)
    for item in ['old', 'extra'][:version]:
        body += name_bytes(item) + struct.pack('<II', 3, 4) + b'K064'
    body += struct.pack('<I', 0)
    entry = struct.pack('<I', 4+len(body)) + body
    p = children(nodes[-1])
    struct.pack_into('<I', buf, p, u32(p)+1)
    for node in nodes:
        struct.pack_into('<I', buf, node, u32(node)+len(entry))
    buf[p+4:p+4] = entry
    pathlib.Path(f'../v{version}.seed').write_bytes(buf)
PY
        cp ../v1.seed ../runtime-registry.seed
        run_ledger --replace
        run_ledger --check
        cmp ../v1.seed ../runtime-registry.seed
        python3 - <<'PY'
import struct
with open('../registry.ledger', 'rb') as f:
    _, end, _, marker = struct.unpack('<4Q', f.read(32))
    f.seek(16384)
    size, = struct.unpack('<I', f.read(4))
    print('独占树', marker, size, end)
    assert marker == 1 and 65537 < size <= end
PY
        cp ../v2.seed ../runtime-registry.seed
        run_ledger --check
        cmp ../v2.seed ../runtime-registry.seed
    )
    du -sm "$CARGO_TARGET_DIR"
done
)
~~~
