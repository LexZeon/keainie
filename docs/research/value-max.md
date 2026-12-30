# 查注册表键里最长的值名和数据（B137⑤，2026-12-28）

[ADR 0200](../adr/0200-registry-listing.md) 和 [q_regenum.h](../../tools/nt-answers/q_regenum.h) 记录了三种查询。
Server 2022、2025 的 [64 位](../../tools/nt-answers/windows/windows-2025.tsv)和 [32 位](../../tools/nt-answers/windows32/windows-2025.tsv)这三行一致。
`NtQueryKey/full` 和 `cached` 都答 `values=3 max_value_name=6 max_data=4`，
`NtEnumerateKey/full` 答 `values=1 max_value_name=2 max_data=4`。值名按 UTF-16 字节数算，最长的两项可来自不同的值。

[上次查键](key-info.md)省掉了逐个复制子键名的开销。[按名找值](many-values.md)有了索引，
但查键第 2、4 类仍各扫两遍值表，先找最长名字，再找最长数据。程序打开登记项后用 RegQueryInfoKeyW 取大小时会走第 2 类。

## 何时重新计算长度

[值表](../../base/crates/nt/src/registry/values.rs)一次量两项。小表当场量，大表第一次问过后在原索引里留两个数。
加值时取较大者，同名写入照 regshare.c 的 spell_other 留下原名。缩短原先最长的数据或删值后，下次问再量。
即使另有一样长的也重算。换整表、撤索引时旧统计跟着丢掉。32 项建索引、少于 16 项撤掉的门槛没变。
[查询和列举](../../base/crates/nt/src/registry.rs)仍在同一把键锁下取数。写账失败时还没动统计。种子、账本和改动树的格式不变。

## 单线程实测

基线 61d91ee02 加同一份[计时题](../../base/crates/nt/examples/many_values.rs)。两架构各编两份 release，
每对换一次先后，各 12 对，共 48 次运行，失败 0 次。每轮总耗时除以次数，再取 12 轮中位数。下表为旧 → 新，单位纳秒。
只量内存里已打开、没有子键的键，含准备和释放答案。每轮重新填表，查全包含首次统计，第 4 类接着查。
等长改查每次把第一项换成另一个 4 字节值，再查第 2 类。变长改查在 8 和 4 字节间轮换，每两次重算一次。

| 架构 | 值数 | 每项循环次数 | 第 2 类 | 第 4 类 | 等长改查 | 变长改查 |
|---|---:|---:|---:|---:|---:|---:|
| x86_64 | 1 | 100000 | 48.92 → 47.62 | 52.73 → 52.79 | 297.23 → 300.58 | 292.91 → 295.69 |
| x86_64 | 16 | 62500 | 61.75 → 53.73 | 62.11 → 59.02 | 305.60 → 305.60 | 307.95 → 300.24 |
| x86_64 | 64 | 15625 | 90.70 → 48.11 | 81.43 → 52.28 | 334.34 → 302.14 | 335.15 → 316.75 |
| x86_64 | 512 | 1953 | 367.77 → 51.75 | 287.71 → 54.75 | 616.70 → 303.00 | 615.65 → 477.38 |
| x86_64 | 4096 | 1024 | 4358.01 → 55.62 | 4352.86 → 58.50 | 4660.95 → 305.69 | 4661.31 → 1818.60 |
| aarch64 | 1 | 100000 | 24.49 → 24.76 | 26.65 → 27.18 | 180.19 → 180.63 | 176.00 → 175.42 |
| aarch64 | 16 | 62500 | 32.11 → 30.76 | 34.63 → 32.89 | 184.81 → 183.83 | 183.97 → 182.64 |
| aarch64 | 64 | 15625 | 54.92 → 23.02 | 57.98 → 25.09 | 208.05 → 177.99 | 207.89 → 191.73 |
| aarch64 | 512 | 1953 | 301.98 → 26.10 | 311.13 → 28.08 | 460.24 → 180.02 | 462.78 → 295.02 |
| aarch64 | 4096 | 1024 | 4272.59 → 31.15 | 4204.44 → 30.90 | 4365.81 → 180.67 | 4376.99 → 1291.93 |

512 项时两架构第 2 类耗时各少 85.93%、91.36%。从 64 项起，表中四种查法每档 12 对都是新版快。
只有 1 项时，x86_64 变长改查多 2.78 纳秒。填整表也有代价。512 项每轮填 8 次，x86_64 每次 81.08 → 81.61 微秒，
aarch64 每次 55.62 → 57.35 微秒（慢 3.11%，12 对有 11 对慢）。同档按名轮查 150.22 → 148.50、98.78 → 99.27 纳秒。
两版 Key 均为 360 字节。512 项原索引 8264 字节，加统计后 8288 字节，按结构体和数组容量算，未计分配器。
没有量多线程争锁、真实软件的查询频率、启动耗时或内存峰值。

## 回归

- NT 层先在旧版跑过 4 项。核对空值名、补充平面字符、并列最长、扩表、撤索引、重新填值、替换字体记录和种子叠加改动树。
- [宿主入口](../../base/crates/host/tests/key_watches.rs)用另一个句柄添改删。先给 43 字节查第 2 类，应报需要 44 且不动缓冲，再查第 4 类、从父键列举并核对尾部。
- [短写题](../../base/crates/host/src/hive.rs)让两份登记表先查同一个 32 项的键。模拟只写半笔，原答案不动。重试改、添、删后，另一份追账，最长数据分别为 6、5、1 字节。两份在同一进程内。

64 位 Windows 程序用空白测试家跑了下方的 C 题。输出三列是值数、最长值名的字符数和最长数据的字节数，退出码 0。

```text
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
512 4 3
513 6 37
513 6 3
512 4 3
```

停在跨进程句柄这一步。32 位只编过。自动审批拒绝清本轮测试家和临时目录，详见夜报。

## 沙盒外复测

在有 rt、night-tools、两套 MinGW 和 timeout 的新验收副本根目录运行，含本机字体、两种位数的入口和跨进程 regshare。
两种位数上面的四行应相同，regshare 各 48。看完再清小题脚本打印的细账目录。
单独复测计时用下方的 cargo run 那一行，保存两版可执行文件交替跑。输出依次是值数、操作、次数和每次纳秒数。

~~~bash
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/value-max.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(
cd base
for arch in x86_64 aarch64; do
  cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- --test-threads=1 value_sizes_follow_edits many_values_ listing_answers_like_windows
  cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- retry_after_short_write --test-threads=1
  cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --test key_watches -- --test-threads=1
  cargo run --offline --locked -j 3 --release --target "$arch-apple-darwin" -p base-nt --example many_values
done
cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host
)
cat > "$work/check.c" <<'C'
// RegQueryInfoKeyW 和 q_regenum.h 的 full。值名按字符数报，数据按字节数报。
#include <windows.h>
#include <stdio.h>
static int check(HKEY key, DWORD n, DWORD name, DWORD data) {
    DWORD count, longest, size;
    if (RegQueryInfoKeyW(key, NULL, NULL, NULL, NULL, NULL, NULL, &count, &longest, &size, NULL, NULL)) return 0;
    printf("%lu %lu %lu\n", count, longest, size);
    return count == n && longest == name && size == data;
}
int main(void) {
    HKEY key;
    DWORD how;
    BYTE bytes[37] = {0};
    if (RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\SizeTest", 0, NULL, REG_OPTION_VOLATILE,
                        KEY_ALL_ACCESS, NULL, &key, &how) || how != REG_CREATED_NEW_KEY) return 1;
    for (int i=0; i<512; i++) {
        WCHAR name[12];
        swprintf(name, 12, L"v%03d", i);
        if (RegSetValueExW(key, name, 0, REG_BINARY, bytes, 3)) return 2;
    }
    if (!check(key, 512, 4, 3)) return 3;
    if (RegSetValueExW(key, L"Longer", 0, REG_BINARY, bytes, 37) || !check(key, 513, 6, 37)) return 4;
    if (RegSetValueExW(key, L"longer", 0, REG_BINARY, bytes, 1) || !check(key, 513, 6, 3)) return 5;
    if (RegDeleteValueW(key, L"LONGER") || !check(key, 512, 4, 3)) return 6;
    return RegCloseKey(key) != ERROR_SUCCESS;
}
C
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -O2 -Wall -Werror "$work/check.c" -ladvapi32 -o "$work/$arch.exe"
  export KEAINIE_HOME="$work/$arch"
  mkdir "$KEAINIE_HOME"
  timeout 50 "$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base" --ntdll-start "$PWD/rt/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe"
  rm -rf "${KEAINIE_HOME:?}"
done
export KEAINIE_HOME="$work/home"
bash night-tools/small.sh regshare.c > "$work/scores" || { cat "$work/scores"; exit 1; }
cat "$work/scores"
awk '$1=="regshare.c" {n++; if ($2==48 && $3==48) ok++} END {exit !(n==2 && ok==2)}' "$work/scores"
)
~~~
