# 注册表查键统计（B137⑤，2026-12-27）

据 [ADR 0200](../adr/0200-registry-listing.md) 和 [q_regenum.h](../../tools/nt-answers/q_regenum.h)，
`RegQueryInfoKeyW` 要的第 2 类和 `NtQueryKey` 第 4 类都报最长子键名的**字节数**。第 2 类还要最长子键类名。
例如真 Windows Server 2025 的 `NtQueryKey/full` 答 `subkeys=3 max_name=2 max_class=4`，子键 A、b、c 中只有 A 带类名 Kc。

[父键](../../base/crates/nt/src/registry.rs)为了按名字找孩子，已经存了一份换过大小写的名字。
[names::key](../../base/crates/nt/src/names.rs) 每个 UTF-16 单元只换成一个单元，换不了的保留。建键、从种子和改动树展开、改名都按这条规则写入。
所以持有父键锁时直接量这份名字就行。类名建好后不变，直接借用。第 2 类不用再临时收集一遍子键引用，也不用取本键名。
第 0、1 类仍从原名写答案，放开名字锁才锁键。按各类需要的大小预留输出空间。没有加缓存，依然要扫过所有子键和值。

## 单次查询耗时

[计时题](../../base/crates/nt/examples/key_info.rs)在同一台 Mac 上跑 x86_64 release。旧版是 7446d215 加计时题，新版只改查键。
用同一把空类名、无值的键，子键名各 38 个 ASCII 字符。每组先查 32 次，再测表中的次数，计入构造和释放答案。
每轮各起一个旧进程和新进程，奇数轮先旧，偶数轮先新。10 对全部跑完，失败 0/20。表里是每轮平均纳秒数的中位数。

| 子键数 | 每类每轮次数 | 第 2 类改前 | 改后 | 第 4 类改前 | 改后 |
|---:|---:|---:|---:|---:|---:|
| 0 | 100000 | 223.25 | 44.15 | 195.80 | 51.50 |
| 8 | 50000 | 583.70 | 49.00 | 513.10 | 49.60 |
| 256 | 4000 | 10895.95 | 181.15 | 10213.05 | 108.40 |
| 4096 | 256 | 174793.80 | 4262.55 | 160857.70 | 1025.30 |

4096 个子键时第 2 类新版各轮 4112.0～4412.4 纳秒，第 4 类 991.9～1167.3 纳秒。
这只量单线程直接查已展开的树，不含第一次展开、跨进程对账或 Windows 调用开销。没量真实程序启动时间和进程峰值。

## 答案核对

新增单元测试 `key_sizes_follow_renames_and_deletions`，让最长类名和最长键名分开，改短、改长、删除后查到空。
名字含 ß、中文和占两个单元的字符。按改动前后相同的长度规则核对，另比较列举和直接查的第 2 类整份答案。
另加 `key_sizes_include_seed_and_overlay`，从种子和改动树恢复后先查第 4 类、再查第 2 类。两个子键中，种子里的名字最长（8 字节），后来加的类名最长（6 字节）。

从 `probe.c` 临时取到 main 检查完入口为止，只调原来的 `q_registry()`。两种位数各自去掉回车，与
[64 位](../../tools/nt-answers/windows/windows-2025.tsv)和[32 位](../../tools/nt-answers/windows32/windows-2025.tsv)
从 NtOpenKey/missing 到 NtSetValueKey/deleted_key 逐行对比。64 位 67/67，32 位 66/67。
唯一差异是 ADR 0200 已记的 32 位第 7 类，真机 `bytes=000400009999`，底座 `bytes=000000009999`。
编 32 位时未调用的 q_vmx2.h 和 q_token2.h 有整数、指针宽度警告。两份日志都报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。未验跨进程。

## 复测

在有 rt 和 night-tools 的仓库根运行。下面多跑跨进程的 regshare.c，留到沙盒外，两份应各得 48。看完可清掉脚本打印的细账目录。
计时题输出四列，依次为子键数、查询类别、次数、纳秒。复测旧版时把同一份计时题放进 7446d215 的相同位置编译，保留两版程序再交替跑。

```sh
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/key-info.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo run --release -j 3 --target x86_64-apple-darwin -p base-nt --example key_info)
bash night-tools/small.sh regshare.c > "$work/scores" || { cat "$work/scores"; exit 1; }
cat "$work/scores"
awk '$1 == "regshare.c" { n++; if ($2 == 48 && $3 == 48) ok++ } END { exit !(n == 2 && ok == 2) }' "$work/scores"
root=$PWD
export KEAINIE_BASE_RT="$root/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
src="$root/tools/nt-answers"
awk '{print} /^    if \(missing\) return 2;$/ {print "    q_registry(); return 0; }"; exit}' "$src/probe.c" > "$TMPDIR/key.c"
grep -q 'q_registry(); return 0;' "$TMPDIR/key.c"
for arch in x86_64 i686; do
    dir=windows
    if [ "$arch" = i686 ]; then dir=windows32; fi
    export KEAINIE_HOME="$TMPDIR/home-$arch"
    mkdir "$KEAINIE_HOME"
    cd "$KEAINIE_HOME"
    "$arch-w64-mingw32-gcc" -O2 -I"$src" "$TMPDIR/key.c" -o key.exe
    "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$root/rt/lib/wine/x86_64-windows/ntdll.dll" "$PWD/key.exe" > raw 2> log
    tr -d '\r' < raw > got
    sed -n '/^NtOpenKey\/missing/,/^NtSetValueKey\/deleted_key/p' "$src/$dir/windows-2025.tsv" > want
    test "$(wc -l < want)" -eq 67
    if ! diff -u want got; then
        test "$arch" = i686
        sed '/^NtQueryKey\/class_7[[:space:]]/s/bytes=000400009999$/bytes=000000009999/' want | diff -u - got
    fi
    head -4 log
done
```
