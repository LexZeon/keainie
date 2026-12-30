# 列注册表子键名时不展开下一层（B203，2026-12-28）

据 [q_regenum.h](../../tools/nt-answers/q_regenum.h)、[ADR 0200](../adr/0200-registry-listing.md) 和 Server 2025 的
[64 位](../../tools/nt-answers/windows/windows-2025.tsv)、[32 位](../../tools/nt-answers/windows32/windows-2025.tsv) 答案，
`NtEnumerateKey/basic` 要最后写的时间和原名，`node` 再要类名。第 2 类 `full` 才要值和下层的统计。
例如 A 带类名 Kc，第 1 类答 `need=20 class_offset=1c class_len=4 name_len=2`，第 2 类答 `subkeys=1 max_name=8 max_class=0 values=1`。
Wine 的 RegEnumKeyExW 走第 1 类。上次按容量写名字，零容量时仍会把这把键的内容读出来留在树上。

## 什么时候展开

[ADR 0262](../adr/0262-registry-seed-from-runtime-scripts.md) 的种子记录运行时登记项。
展开父键后，每个子键已经有名字、类名和时间。[改动树](../../base/crates/nt/src/registry/tree.rs)接到种子时，
也把节点头的时间填进这把键。根没有父键，接树时另读一次头。下层没改过的键仍用种子原来的时间。
[查键和列子键](../../base/crates/nt/src/registry.rs)第 0、1 类只锁住状态，照旧检查删除标记、读时间、取名字锁。
读值、查统计、查链接和列下一层仍按需展开。没改种子、账本或改动树的格式。

## 单线程计时

基线 6b7c9809f 加同一份[计时题](../../base/crates/nt/examples/key_list.rs)。同一台 Mac，每架构两批各 10 对 release，
每对调换新旧先后。没同时跑别的编译、测试，没查系统负载。2048 个子键，各有一个 128 字节的值和一把 InprocServer32。
每轮重新接种子并打开父键，然后计三段，含摆答案和释放。每个类别预热一轮，取后 12 轮的平均。
表里是每批 10 次的中位数，单位微秒，每列旧 → 新。合计先逐轮相加再取中位数。

| 架构 | 批 | 类 | 首次列举 | 同类再列 | 再逐个查第 2 类 | 合计 |
|---|---:|---:|---:|---:|---:|---:|
| x86_64 | 1 | 0 | 1386.72 → 199.69 | 143.22 → 137.84 | 121.01 → 1304.50 | 1658.10 → 1641.06 |
| x86_64 | 2 | 0 | 1342.75 → 196.43 | 143.89 → 138.33 | 118.70 → 1241.73 | 1604.59 → 1575.38 |
| x86_64 | 1 | 1 | 1400.63 → 198.84 | 145.98 → 138.75 | 121.66 → 1277.22 | 1673.71 → 1608.26 |
| x86_64 | 2 | 1 | 1345.26 → 197.85 | 143.85 → 138.82 | 115.56 → 1241.84 | 1605.06 → 1578.43 |
| aarch64 | 1 | 0 | 720.49 → 145.31 | 94.72 → 84.10 | 84.40 → 650.63 | 900.44 → 880.34 |
| aarch64 | 2 | 0 | 694.47 → 135.73 | 88.34 → 82.94 | 78.19 → 627.92 | 863.21 → 846.90 |
| aarch64 | 1 | 1 | 662.00 → 144.43 | 93.58 → 90.37 | 72.71 → 586.99 | 832.51 → 825.72 |
| aarch64 | 2 | 1 | 642.92 → 136.60 | 87.83 → 84.27 | 67.25 → 564.13 | 797.97 → 785.72 |

首次第 0、1 类共 80 次对比全部更快，耗时少 78.18%～85.80%。若每一项都接着问统计，展开开销移到第三段，合计只少 0.82%～3.91%。
直接从第 2 类开始作对照，首次 x86_64 两批少 1.52%、0.33%，aarch64 多 1.67%、0.31%。没测实际软件启动或进程内存峰值。

## 留下多少内容

用临时测试在 aarch64 开发构建中从本目录 rt 的注册脚本建种子，没调用 DLL 自登记。
`Count { files: 409, scripts: 545, failed: 0, folders: [] }`，种子 2443244 字节。
同一父键依次列第 0、1、2 类。列完每类直接检查各子键当前内容，不触发展开。表里是列完第 0、1 类时的数，第 2 类后两版都回到旧值。

| 父键 | 子键 | 已展开的值 | 值数据字节 | 已建的下级键 |
|---|---:|---:|---:|---:|
| 计时题 | 2048 | 2048 → 0 | 262144 → 0 | 2048 → 0 |
| 64 位视图 CLSID | 731 | 1564 → 0 | 49880 → 0 | 1431 → 0 |
| 32 位视图 CLSID | 732 | 1565 → 0 | 49916 → 0 | 1432 → 0 |

只数值的数据，没加上名字、对象、数组容量和分配器开销。父键的子键表和原种子仍在。
对每项每类给 0、15、16、17、23、24、25、43、44、91、92、99、100、255、usize::MAX 共 15 种容量。
157995 次所需长度、状态和返回内容写成的两份文件各 6684048 字节，`cmp` 一致。另核对每类末项之后均为 NO_MORE_ENTRIES。

[单元测试](../../base/crates/nt/src/registry.rs)改前首题报 `left: (1, 1, false)`，只问长度也展开了一个值和一把下级键。
改后另核对种子已有、后来修改、新建带类名和根键各自的时间，短答每种容量、查统计、再存的字节和下层时间。

## 复测

在有 rt、两套 MinGW 和 timeout 的 Mac 验收副本根运行。计时题输出子键数、类别、三段微秒数。
复测旧版把同一份计时题放到 6b7c9809f 的相同位置，保留两版可执行文件交替跑。
沙盒内只编下面的 PE。整次启动涉及本目录外的字体，真实父子进程需沙盒外实跑。
从 probe.c 的 main 只保留入口检查，再调 q_registry。两种位数各核对列子键和查键 18 行。
另跑 [regshare.c](../../tools/nt-answers/regshare.c) 各 48 行，含改名后持原句柄读值、改名前后按名打开和另一个进程写入的时间。
这份题没量改名和列举恰好并发时的先后。

~~~bash
(
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/key-list.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
    cd base
    for arch in x86_64 aarch64; do
        cargo test --locked --offline -j 3 -p base-nt --target "$arch-apple-darwin" --lib -- listing_names listing_answers_like_windows --test-threads=1
        cargo run --locked --offline -j 3 --release -p base-nt --target "$arch-apple-darwin" --example key_list
    done
    cargo build --locked --offline -j 3 -p base-host --target x86_64-apple-darwin
)
bin="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/"
src=tools/nt-answers
sed -n '1,/^    if (missing) return 2;$/p' "$src/probe.c" >"$work/list.c"
echo '    q_registry(); return 0; }' >>"$work/list.c"
keep='^NtEnumerateKey/|^NtQueryKey/(basic|node|full)[[:space:]]'
for bits in x86_64 i686; do
    "$bits-w64-mingw32-gcc" -O2 -static -I"$src" "$work/list.c" -o "$work/list-$bits.exe" -ladvapi32
    "$bits-w64-mingw32-gcc" -O1 -static -municode "$src/regshare.c" -o "$work/share-$bits.exe" -ladvapi32
    ref="$src/windows/windows-2025.tsv"
    share="$src/regshare/windows-2025.tsv"
    if [[ $bits == i686 ]]; then
        ref="$src/windows32/windows-2025.tsv"
        share="$src/small32/regshare.windows-2025.txt"
    fi
    for task in list share; do
        export KEAINIE_HOME="$work/$task-$bits"
        mkdir "$KEAINIE_HOME"
        (cd "$KEAINIE_HOME" && timeout --foreground 45 "$work/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$task-$bits.exe" </dev/null) >"$work/raw"
        tr -d '\r' <"$work/raw" >"$work/lines"
        if [[ $task == list ]]; then
            grep -E "$keep" "$ref" >"$work/want"
            grep -E "$keep" "$work/lines" >"$work/got"
            rows=18
        else
            LC_ALL=C sort "$share" >"$work/want"
            LC_ALL=C sort "$work/lines" >"$work/got"
            rows=48
        fi
        test "$(awk 'END {print NR}' "$work/want")" -eq "$rows"
        diff -u "$work/want" "$work/got"
        echo "$task $bits $rows 行相同"
        rm -rf "${KEAINIE_HOME:?}"
    done
done
)
~~~
