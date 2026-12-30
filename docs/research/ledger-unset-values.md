# 注册表压短时保留程序删掉的默认值名（B137⑤）

Server 2025 的 [regshare.c](../../tools/nt-answers/regshare.c) 在另一进程删值后问原来的句柄。
[64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)各 48 行，cmp 相同。
hears_unvalue 答 1 2，通知响一次，查询答找不到。order_again、spell_again 表明删后再写的值排在最后，名字用新拼法。
底座如何跨版本保存设置依 [ADR 0262](../adr/0262-registry-seed-from-runtime-scripts.md) 和 [0318 第 4、7 条](../adr/0318-one-registry-as-a-ledger.md)，用最终版本的种子逐笔回放作对照。

## 为什么值会回来

从 89dde74c8 起先加[实盘题](../../base/crates/host/src/hive/tests/unset_values.rs)。第一版有空名值和 Choice，程序删掉两者。
第二版碰巧没有这两项，另写一个长值让账本压短。第三版又给了这两项。原来回放遇到缺值就略过，展开旧树也只从现有值里移除。
再压短时比较程序看到的值和第二版的种子，两边都没有，删除就消失了。第三版又读到了已删的值。

独占换文件、共享追加树各从逐笔记录和已有树出发。两架构修前各四败。另有 [NT 对照题](../../base/crates/nt/src/registry/ledger/tests/unset_values.rs)，
比较值名、次序、类型、数据。中间版本重新压短后，删了又写的 Écho 还会沿用第三版的 ÉCHO，排到了新默认项 extra 前面。
大键中有一条原有值和 512 条测试值，删去隔项的 256 条后应剩 257 条。修前摘录如下。

~~~text
  left: Ok([3])
 right: Err(Status(3221225524))
test result: FAILED. 0 passed; 4 failed
  left: 513
 right: 257
test result: FAILED. 2 passed; 6 failed
~~~

## 记下什么

- [键](../../base/crates/nt/src/registry.rs)在记账成功后按原有规则把值名折成大写，放入按需分配的集合。空名也能记。同名反复增删只占一项。删不到或写账失败不加。程序新建的键没有种子默认值，128 个临时名字逐个写入又删除后，树没有变长。
- [回放](../../base/crates/nt/src/registry/ledger.rs)遇到本次种子没有的值，在原键上留下删除记录。只记改动，不发通知、不改时间。随后真正删除现有值，监看照常响。
- [改动树](../../base/crates/nt/src/registry/tree.rs)沿用原来的「去掉几个值」和「写几个值」。展开时收下已有的删除名，压短时先排除这些名字，再依次比对两边。能沿用种子位置的，按原规则只写有改动的值。其余按写入次序追加，删了重写的即使位置碰巧没变也这样处理。
- 迟填的字体键也用这份集合。首次填入后仍保留已经接手的名字，免得再压短就丢掉。用内存夹具连续填入、压短、重开三次，没有读写 Mac 字体设置。

## 范围

只对照普通键还在的情况。逐笔回放时整条路径也缺失、普通键变成链接，仍要分开核对。旧树早已省掉的删除无法恢复。
种子键上先写再删，单看旧账分不清是改过旧默认值还是用了临时名。按逐笔回放保留删除，所以在这种键上用过许多不同的临时名，树会变大。

## 压短的代价

NT 未优化构建，上面的大键在中间版本只有 257 个值，程序删过的 256 个值全部缺席。先压短一次，再量 15 批，每批 10 次，取每次均值的中位数。只量生成改动树，不含回放、写盘和启动。

| 架构 | 修前（纳秒） | 首版（纳秒） | 按序比较（纳秒） |
| --- | ---: | ---: | ---: |
| x86_64 | 16895 | 485787 | 341533 |
| aarch64 | 10979 | 313300 | 217287 |

树从 379 字节增到 3478 字节。修前跳过了整把键，漏了所有删除。首版逐个查删除名单和当前值表，定稿保留删除名单，按序比较两个值表。没有量真实应用启动速度。

两架构 NT 的 registry、seed、registrar、reboot 各 123 过。宿主 hive、runtime_registry、calls::keys、reboot 在 x86_64 和 aarch64 分别过 276 和 273 项。
两架构各另过一次独立家的 failed_drive_record_does_not_notify。key_views 各 1 过，key_watches 各 15 过。
跳过 400 线程的 one_of_many_goes_on_with_what_was_left 和会起目录外程序的 review_seed_lookalikes、what_a_stopped_preparation_left_is_removed。未全跑其余手动计时和另装运行时的题。
单跑 unset_values 含计时，实盘和 NT 在两架构各得以下输出。功能题和前面有重合，首版通过后加了新键临时值和迟填两题。

~~~text
test result: ok. 4 passed; 0 failed; 0 ignored
test result: ok. 10 passed; 0 failed; 0 ignored
~~~

## 客体顺序重开

[小程序](../../base/tests/ledger-unset-values.c)用 MinGW-w64 加 -Werror 编了 64 和 32 位，各在一个新家顺序开五次。
首次初始化后按底座的种子格式加入一把测试键。第一版核过夹具再删两个值，第二版没有它们，另写 65537 字节使尾账越过压短门槛。
重开后检查独占树的位置和长度，再给第三版种子。每版用 cmp 检查底座用的种子没换，两次检查 mine 都逐字节相同。
other 是旁边未动的值的数据，跟着种子从 2 变到 3。unnamed、choice 是查询错误码，2 表示找不到。两种位数输出相同。

~~~text
--write other=2 unnamed=2 choice=2
--check other=2 unnamed=2 choice=2
mine=65537
独占树 1 66333 66554
--last other=3 unnamed=2 choice=2
mine=65537
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。共享只验同进程独立打开，未换真实运行时包。
沙盒外另跑[真父子共享和 regshare 两卷](ledger-shared-tree.md)。后者核对基本删值、通知和次序，不能替代三份种子重开。

## 复跑

在有 rt、两套 MinGW-w64、timeout、Python 3、离线 Rust 依赖的独立 Mac 树根跑。下面的新题与客体顺序重开在沙盒中分段跑过。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/unset.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in x86_64 aarch64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt -p base-host --lib -- \
        unset_values:: --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in x86_64 i686; do
    "$bits-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static base/tests/ledger-unset-values.c -ladvapi32 -o "$work/$bits.exe"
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
        # ADR 0262，按 seed.rs 的格式分别造换运行时前后的三份种子。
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
for version in [1, 2, 3]:
    buf = bytearray(seed.read_bytes())
    items = ['other'] if version == 2 else ['other', '', 'Choice']
    body = name_bytes('KeainieUnsetValueTest') + struct.pack('<I', len(items))
    for item in items:
        body += name_bytes(item) + struct.pack('<II', 3, 5) + b'K065' + bytes([version])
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
        run_ledger --delete
        cmp ../v1.seed ../runtime-registry.seed
        cp ../v2.seed ../runtime-registry.seed
        run_ledger --write
        run_ledger --check
        cmp ../v2.seed ../runtime-registry.seed
        python3 - <<'PY'
import struct
with open('../registry.ledger', 'rb') as f:
    _, end, _, marker = struct.unpack('<4Q', f.read(32))
    f.seek(16384)
    size, = struct.unpack('<I', f.read(4))
    print('独占树', marker, size, end)
    assert marker == 1 and 65537 < size <= end
PY
        cp ../v3.seed ../runtime-registry.seed
        run_ledger --last
        cmp ../v3.seed ../runtime-registry.seed
    )
    du -sm "$CARGO_TARGET_DIR"
done
)
~~~
