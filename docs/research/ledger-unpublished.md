# 独占重开注册表后，下次开机又删掉了设置（B137⑤）

[Server 2025 的 regshare 答卷](../../tools/nt-answers/regshare/windows-2025.tsv)用 child_reads、child_writes、gone、rename 和 died
核对一个程序写过的键值、删除和改名在另一个程序里是什么样。[ADR 0318 第 1、6 条](../adr/0318-one-registry-as-a-ledger.md)
和 [ADR 0393](../adr/0393-ledger-append.md)规定底座怎么把这些改动记到文件里。下面的开机号、共享首页和恢复顺序都是底座自己的做法。

## 两次重开之间一笔也不写

[核对树位置](ledger-published-end.md)时已发现，写方补完一笔的长度、还没公布账尾就退出，其他程序同次开机只看到原值。
如果接下来写了新值，新记录会盖过这笔。若只查设置就关掉，文件里还有一笔完整的删除。
等到开机号变化，恢复程序从头检查并接上能连起来的记录，先前舍弃的删除就生效了。

[宿主题](../../base/crates/host/src/hive/tests/unpublished.rs)建键，写入 keep，记下账尾，再做最后一次改动。
关掉写者，只把测试文件的账尾拨回去。同次开机独占打开并查值，关完再改测试文件的开机号，重开。全程不重启机器。
在 d93bef688 上只加最初五题和计时，两个架构的五题都在第二次重开时失败。改值题读到了 lost，删键、删值和改名题找不到原值，带描述符建键题多了一个子键。

~~~text
  left: Err(Status(3221225524))
 right: Ok([107, 101, 101, 112])
  left: Ok([108, 111, 115, 116])
 right: Ok([107, 101, 101, 112])
test result: FAILED. 1 passed; 5 failed; 0 ignored
~~~

## 怎样隔开

[独占核账](../../base/crates/host/src/hive.rs)在同次开机采用首页的账尾时，核对到该处或更早停下，先按 Apple pread(2) 读下一条的四字节长度。
长度为零、连长度都不够或文件放不下整条时，这条接不上。若长度能放下，按断账的办法把原件完整抄到旁边的 .broken 文件，连首页和预留区都保留。
按长度判断不要求内容能过校验，旧预留区的非零数据也可能需要留底。

核过副本、原件、文件名和链接数，再核对树位置、账尾、开机号、文件长度和刚读的四字节。
用 Apple pwrite(2) 把这四字节清零，按 sync_data 同步后读回，再核首页。下一次恢复在这里停，下一次正常追加仍从这里开始。
如果本来就要从半笔往回退，只留一份。留不下副本就停止打开。已有的[树中树题](../../base/crates/host/src/hive/tests/boundary.rs)
和错位题也改成逐字节核对副本。共享打开不动这四个字节，写方可能还在改本地的键。第一次重开已换过开机号的，仍收下能核过的整笔。

## 验过的范围

- 五种改动各测普通流水账、已有树两种起点，核对隔次开机、续写、再次换开机号和副本。带描述符建键的第一条跨过 64 KiB。
- 对照直接模拟断电、共用读者开着时再公布、账尾落在删除的第一字节后、七种预留区、目录只读、留底时改原件、改副本或换掉副本。共享用同一进程的两次独立打开。
- 根和底座格式、底座两架构全目标 Clippy 禁警告通过。宿主查 hive、calls::keys 和 reboot，略过 400 线程题，独立家通知和手动计时另跑。NT 查 registry 和 reboot。按 aarch64、x86_64 列，新增题也在合测中，不累加。

~~~text
新增含计时各 test result: ok. 12 passed; 0 failed; 0 ignored
宿主         test result: ok. 226 passed; 0 failed; 13 ignored
宿主         test result: ok. 227 passed; 0 failed; 14 ignored
独立家各     test result: ok. 1 passed; 0 failed; 0 ignored
手动计时     10 + 2、11 + 2 项全过
NT 各        test result: ok. 87 passed; 0 failed; 0 ignored
~~~

测试配置关增量和调试信息。每次还原同一份 81920 字节的文件，计时只含独占打开到接好注册表，查值和清理在计时外。
每组 15 次取中位，单位纳秒。改前用最初六题那轮，改后按双架构合测前单跑新增题、外验脚本中的单跑、手动计时三轮分别列。

| 架构 | 未公布的删除 | 改前 | 改后第一轮 | 第二轮 | 第三轮 |
|---|---|---:|---:|---:|---:|
| aarch64 | 无 | 93375 | 89834 | 95542 | 93792 |
| x86_64 | 无 | 115625 | 113917 | 405208 | 115166 |
| aarch64 | 有 | 93959 | 8725084 | 7771541 | 7777750 |
| x86_64 | 有 | 121542 | 5716083 | 8652750 | 7901667 |

异常时多一次整本留底和同步，三轮中位落在 5.72～8.73 毫秒，账本越大，复制和核对的代价可能越高。正常重开至多多读四字节，x86_64 第二轮明显较慢。
没有量真实安装器或应用启动。复核后被改、同步期间断电、首页映射被截短、共享期间直接换次开机和新旧写者混用仍有风险。没有模拟真实盘满。

## 重新合入独占修账（re-self-d-133）

据 [ADR 0391](../adr/0391-ledger-start.md) 和[原件补齐实验](ledger-repair.md)，清零也要先记原件再找断处。
同次开机正常重开只多探四字节。发现可能有下一笔，就从整本复核开始，重新读首页、认树和核对尾账。
清零和修首页共用这次复核和同一份副本。清零先同步并读回，再按修账顺序同步首页。
[补回账尾的测试](../../base/crates/host/src/hive/tests/repair.rs)在树位置正常和错位时都试过。核账后再公布整笔时，两次都停止修账，重开能读到新值。

在 dc779af03 只加 unpublished 这 12 题，两架构各 `4 passed; 8 failed`。合后连同 repair、recovery、boundary 和计时各 `39 passed; 0 failed`。
沿用上面 81920 字节的题，15 次中位纳秒。正常重开 aarch64 87750 → 100083，x86_64 108833 → 123500。
有未公布删除时 aarch64 87792 → 12525917，x86_64 121458 → 12531791。修账比上一轮多了首页同步，未分开量每一步。
预留 32 MiB 零再换开机号，两架构接入前尾账容量仍为 65536 字节。其他回归见重新合入的夜报。

## 沙盒外复验

在有 rt、timeout、Python 3 和空 target-cx 的独立 Mac 验收树根跑。脚本用两种位数的 reg.exe 逐次运行，
确认末条是删值才回拨账尾，核对原件副本、同次和换次开机的读值、再写。两种位数各应读到 kept、kept、retry。
沙盒内脚本的两架构宿主题各过 12 项，64 位第一次写值后出现以下输出，按规矩停下。后续客体步骤和 32 位未验。

~~~text
reg: The operation completed successfully
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
~~~

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
export KEAINIE_BASE_LANG=en-US KEAINIE_LANGUAGE=en
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_LOCALES
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/unpublished.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for cpu in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$cpu-apple-darwin" -p base-host --lib -- \
        hive::tests::unpublished:: --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
key='HKCU\Software\LedgerUnpublished'
reg() {
    local rc=0
    timeout --foreground 40 "$work/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" \
        "$KEAINIE_BASE_RT/lib/wine/$arch-windows/reg.exe" "$@" </dev/null 2>err || rc=$?
    cat err >&2
    if grep -q 'Operation not permitted' err; then return 1; fi
    return "$rc"
}
read_back() {
    reg query "$key" /v KeepValue | tr -d '\r' | grep -E "REG_SZ +$1$"
}
for arch in x86_64 i386; do
    (
        mkdir "$work/$arch"
        cd "$work/$arch"
        export KEAINIE_HOME="$PWD" HOME="$PWD"
        reg add "$key" /v KeepValue /d kept /f
        reg delete "$key" /v KeepValue /f
        # ADR 0318、registry/ledger.rs 的 Unset。只在本题文件确认末笔删值后退回 END。
        python3 - <<'PY'
import struct
with open("base/registry.ledger", "r+b") as f:
    raw = f.read()
    end, = struct.unpack_from("<Q", raw, 8)
    at = 0
    while at < end:
        start = at
        size, = struct.unpack_from("<I", raw, 16384 + start)
        assert size > 8 and at + size <= end
        at += size
    name = "KeepValue".encode("utf-16le")
    entry = raw[16384 + start:16384 + end]
    assert entry.endswith(bytes([5]) + struct.pack("<I", len(name)) + name)
    f.seek(8)
    f.write(struct.pack("<Q", start))
    print("删值前后", start, end)
PY
        cp base/registry.ledger before
        read_back kept
        cmp before base/registry.*.broken
        python3 - <<'PY'
with open("base/registry.ledger", "r+b") as f:
    f.seek(32)
    boot = f.read(1)
    f.seek(32)
    f.write(bytes([boot[0] ^ 1]))
PY
        read_back kept
        reg add "$key" /v KeepValue /d retry /f
        read_back retry
        cmp before base/registry.*.broken
    )
done
)
~~~
