# 易失键和新运行时的默认键同名（B137⑤）

[Server 2025 的 64 位答卷](../../tools/nt-answers/regshare/windows-2025.tsv)和[32 位答卷](../../tools/nt-answers/small32/regshare.windows-2025.txt)里，
[regshare.c](../../tools/nt-answers/regshare.c) 的 passing 答 1 0 2，子进程新建，另一个进程打开已有键。passing_stay 答 1021，passing_pass 答 0 1，下面只能新建易失键。
rename_old、rename_new 分别答 2、0。[NtCreateKey 的 new、existing](../../tools/nt-answers/windows/windows-2025.tsv)也分开答 1、2。
这些题只管 Windows 的建键、改名和共享。换运行时后怎么用新种子、何时丢掉易失键，依[ADR 0262](../adr/0262-registry-seed-from-runtime-scripts.md)和[0318 第 4、5 条](../adr/0318-one-registry-as-a-ledger.md)。

## 一次临时写入留到了下次开机

上轮[缺席路径](ledger-absent-paths.md)测过临时键占了留有删除记录的空名。这次开门时，同名的常驻键已经在新种子里。
在 f3bfd0ce9 加[实盘测试](../../base/crates/host/src/hive/tests/volatile_seed.rs)，旧版在 Session 写临时 choice=9、空名值和子键。
第二版给 SESSION 一个默认值 3 和子键 Default。另有 64 KiB 常驻数据作对照。两种架构上，逐笔回放、共享压短后再写一笔、改名移入三组都读到 9。
这是独占压短、重新接树后的读数，临时写入已经进了常驻设置。修前实盘和[内存账](../../base/crates/nt/src/registry/ledger/tests/volatile_seed.rs)输出摘录如下。

~~~text
  left: Ok([9])
 right: Ok([3])
test result: FAILED. 0 passed; 3 failed
test result: FAILED. 2 passed; 5 failed
~~~

- [逐笔回放](../../base/crates/nt/src/registry/ledger.rs)原来重新问一次建键。同名就拿到常驻键，改名遇到同名则失败，后续按新名写入也会落到常驻键上。[接改动树](../../base/crates/nt/src/registry/tree.rs)时原来直接把值写到同名键上。两条路都会失去易失属性。
- [父键](../../base/crates/nt/src/registry.rs)现在把让出名字的种子键另存，按折叠名查，列举、统计长度和打开只见易失键。易失键改走或删除，原键回到原位。只改大小写时不让出名字。只有回放成功的新建和改名才这样做，程序照常调用时打开已有键仍取原键。
- 共享压短保留临时键。全部退出再开时不写临时键，也不把常驻键记为删除。以前明确删过整把再建的仍认 FRESH。若以前只删过里面的值或子键，常驻键上的删除照留。
- 第一次 aarch64 回归 123 过 1 败。secured_creation_is_one_change 的记录建了无目标的易失链接，过去却打开了普通种子键。依据 NtOpenKeyEx/link_without_target、link_itself_with_attribute，现同时查普通打开答 C0000034、打开链接本身能取回原描述符、退出后默认项没变。旧式分写和成组写都验。
- 补测早先有删除、临时占名后再删时，125 过 1 败。旧树可能先给临时键，后给缺席分支的删除。现在新版种子给了常驻键时，直接把这份删除交给它，恢复原名时不再读到旧值。

## 实测

两架构修后实盘各 3 过，内存账含两道补题和计时各 9 过。计时题未优化，先建好种子，128 把临时键各有两个值，逐笔回放并独占压短 15 次取中位数，不含建种子或落盘。
树从 12368 缩到 428 字节，差额包括不该留下的值。耗时在两架构上变化方向不同，不据此判断提速。

| 架构 | 修前（微秒） | 修后（微秒） |
| --- | ---: | ---: |
| x86_64 | 3314 | 3261 |
| aarch64 | 2037 | 2059 |

[客体程序](../../base/tests/ledger-volatile-seed.c)用独立的家初始化，直接建一把临时键，再建一把改名。全部退出后按 seed.rs 的布局给当前用户加两个默认键，连续打开两次，核对种子原件、账本树位置和内容。x86_64 和 i686 各启动四次，以下是各自相同的输出，2 表示找不到。

~~~text
temporary rename=0 choice=9
temporary rename=1 choice=9
default rename=0 choice=3 unnamed=2 child=2
default rename=1 choice=3 unnamed=2 child=2
default rename=0 choice=3 unnamed=2 child=2
default rename=1 choice=3 unnamed=2 child=2
独占树 1 677 1119
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。共享只验同进程独立开账。
未验真实运行时升级、混用旧写者和父路径改为链接。旧版已经当常驻数据保存的临时值没有标记，不能自动找回覆盖前的内容。

## 复跑

在有 rt、离线 Rust 依赖、两套 MinGW-w64、timeout 和 Python 3 的独立 Mac 树根运行。沙盒外另跑[真父子共享和 regshare 两卷](ledger-shared-tree.md)。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/volatile.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in x86_64 aarch64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt -p base-host --lib -- \
        volatile_seed:: --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in x86_64 i686; do
    "$bits-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static base/tests/ledger-volatile-seed.c -ladvapi32 -o "$work/$bits.exe"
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
    body = name_bytes(name) + struct.pack('<I', 1) + name_bytes('Choice')
    body += struct.pack('<IIII', 4, 4, 3, 0)
    return struct.pack('<I', 4+len(body)) + body
add = branch('KEAINIEVOLATILETEST') + branch('KEAINIEMOVEDTEST')
p = children(nodes[-1])
struct.pack_into('<I', buf, p, u32(p)+2)
for node in nodes:
    struct.pack_into('<I', buf, node, u32(node)+len(add))
buf[p+4:p+4] = add
seed.write_bytes(buf)
pathlib.Path('../expected.seed').write_bytes(buf)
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
