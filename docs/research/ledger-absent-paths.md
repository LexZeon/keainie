# 注册表删值或删子键后，整段路径暂缺（B137⑤）

Server 2025 的 [regshare.c](../../tools/nt-answers/regshare.c) 在一个进程改注册表，另一个进程拿原句柄看结果。
[64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)各 48 行，cmp 相同。
hears_unvalue 答 1 2，gone_read 答 1018，rename_old 和 rename_new 分别答 2 和 0。删值、删键、改名都要让另一个进程看得到。
换运行时的默认注册表（种子）是底座自己的事，依据 [ADR 0262](../adr/0262-registry-seed-from-runtime-scripts.md) 和 [0318 第 4、5 条](../adr/0318-one-registry-as-a-ledger.md)。
拿最后一版种子逐笔读原账，和中间压短过再读比较。

## 为什么会多出空键，或读回删掉的项

[上次](ledger-unset-values.md)试了中间版本缺值、原键还在。这次让中间版本连上面的几层都没有。
在 8fdeda06d 加[实盘题](../../base/crates/host/src/hive/tests/absent_paths.rs)。第一版在 Vendor 下有 Settings，删掉里面的空名值、Choice 和 Leaf 子键。
第二版没有 Vendor，在旁边写长值，重开让账本压短。第三版恢复整段路径，未动过的 other 应读到新版数据 3，前面三项仍应查不到。

- 先换种子，逐笔回放找不到父键，略过删除。压短后只剩别处的改动，第三版读回了删掉的值。
- 先压短再换种子，树中仍有删除，但是接树时为了把删除放在原处，第二版居然能打开 Vendor。
- 两条路各试独占换文件和共享追加树，两架构修前各四败。共享用同进程两个独立打开的账本，核过树的位置。

修前实盘、[内存账](../../base/crates/nt/src/registry/ledger/tests/absent_paths.rs)的输出摘录如下。内存账唯一通过的是计时题。

~~~text
  left: Ok([3])
 right: Err(Status(3221225524))
  left: Ok(())
 right: Err(Status(3221225524))
test result: FAILED. 0 passed; 4 failed
test result: FAILED. 1 passed; 5 failed
~~~

## 普通键上的删除放在哪儿

1. [回放](../../base/crates/nt/src/registry/ledger.rs)走到第一个没有的名字时，把余下几段按大写名放进[父键](../../base/crates/nt/src/registry.rs)另记的表。删整把键就丢掉先前记在它下面的删除。缺席的名字不进子键表，打开、列举、最长名统计和监看都看不见，回放不改还在的父键的时间。
2. [压短](../../base/crates/nt/src/registry/tree.rs)从子键往上判定。普通种子键若只为删除而保留，就在节点标志中记 IF_PRESENT（0x40）。下面有一把必须建出来，沿途都要有。程序新建、改名带来的整棵子树照旧保留。新种子给了这把键就按名删，没给就留下这一段，未读过的可原样抄走。
3. 程序后来真的在这儿建键，记账成功后才接走删除记录。改名移入的是另一把，原处的删除不盖到移来的值上。易失键只临时占名，和这份删除分开存。共享树先读到易失键，后读到同名的删除分支。独占压短丢掉易失键后仍要留下删除。
4. 内存账逐项比值名、次序、类型、数据、类名和描述符，未比各版的绝对时间。另验空名值和带重音的大小写、逐层恢复又缺失、删完再写、改名、只在相邻分支写入、监看和同名易失键。首版把改名带来的未改子树也当成可以隐藏，aarch64 回归 129 过 4 败。改成区分种子、整把新增或替换、缺席分支。后补的易失键和未展开分支两题，x86_64 首跑 12 过 2 败。

旧程序看不懂标志新位，可能重建空键。既有树没有这位，按原样读，已省掉的删除无法还原。这里只核普通路径，途中变链接、真换运行时包、旧程序混用待验。

## 压短的代价

未优化的 NT 题让 256 把键各删一个值，第二版连公共父路径都没有。先压短一次，再量 15 批，每批 10 次，取每批单次均值的中位数。只计生成树，不含回放、落盘和程序启动。

| 架构 | 修前（纳秒） | 修后（纳秒） |
| --- | ---: | ---: |
| x86_64 | 16504 | 462854 |
| aarch64 | 10416 | 299587 |

树从 379 字节增到 14388 字节。修前跳过了全部 256 次删除。修后多了这些键名和删除记录，恢复种子时逐个查过 256 项。

定稿两架构各跑 NT 的 registry、seed、registrar、reboot，136 过。宿主 hive、runtime_registry、calls::keys、reboot 在 x86_64、aarch64 分别 280、277 过。
另给独立家各过一次 failed_drive_record_does_not_notify，key_views 各 1 过，key_watches 各 15 过。
按负载限制跳过 400 线程的 one_of_many_goes_on_with_what_was_left。review_seed_lookalikes、what_a_stopped_preparation_left_is_removed 会另起目录外的程序，未跑。其余手动计时和需另装运行时的题未全跑。

两架构单跑新题（含计时）各得到以下结果，功能题和上面有重合。下方脚本整段复跑退出码 0，这次压短各 474120、295079 纳秒。

~~~text
test result: ok. 4 passed; 0 failed; 0 ignored
test result: ok. 14 passed; 0 failed; 0 ignored
~~~

## 客体顺序重开

[小程序](../../base/tests/ledger-absent-paths.c)先初始化，再给种子加两级路径。核对初值后删掉两项值和子键。
第二版抽走两级路径，另写 65537 字节让尾账超过压短门槛。重开应该查不到父键，第三版也查不到原来删掉的三项。
每版用 cmp 核对种子没被换过，另检查独占树的位置、大小和长值的每个字节。

MinGW-w64 加 -Werror 编两种位数，各在一个新家顺序启动五次。两种位数输出相同。2 是找不到，other=3 表示未动过的值来自第三版。

~~~text
--write parent=2
--check parent=2
mine=65537
独占树 1 66498 66719
other=3 unnamed=2 choice=2 leaf=2
mine=65537
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没有试真父子跨进程共享。

## 复跑

在备有 rt、两套 MinGW-w64、timeout、Python 3 和离线 Rust 依赖的独立 Mac 树根跑。
沙盒外另跑[真父子共享和 regshare 两卷](ledger-shared-tree.md)，核对跨进程的基本行为。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/absent.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in x86_64 aarch64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt -p base-host --lib -- \
        absent_paths:: --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in x86_64 i686; do
    "$bits-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static base/tests/ledger-absent-paths.c -ladvapi32 -o "$work/$bits.exe"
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
def branch(name, values, kids):
    body = name_bytes(name) + struct.pack('<I', len(values))
    for item in values:
        body += name_bytes(item) + struct.pack('<II', 3, 5) + b'K066' + bytes([version])
    body += struct.pack('<I', len(kids)) + b''.join(kids)
    return struct.pack('<I', 4+len(body)) + body
pathlib.Path('../v2.seed').write_bytes(buf)
for version in [1, 3]:
    buf = bytearray(seed.read_bytes())
    leaf = branch('Leaf', [], [])
    options = branch('Options', ['other', '', 'Choice'], [leaf])
    entry = branch('KeainieAbsentTest', [], [options])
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
