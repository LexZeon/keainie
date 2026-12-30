# 全列目录时给文件名排序（B173，2026-12-28）

> 下文为原分支 3f792b0d 的记录。第 3 批复核另列现树的取舍和实测。

微软《NtQueryDirectoryFile》说明了第一次查询、重来和续读。[第四十一批题](../../tools/nt-answers/q_listdir.h)的
`c63_chain` 里 B1 在 B2 前面。[按名筛选](find.md)和[分批回填](listing-pages.md)之间还要排一次序。
这次只改[排序](../../base/crates/nt/src/listing.rs)。沿用原来把 `.`、`..` 放前面、其余照大写 UTF-16 比较的约定。
大写用 [ADR 0306](../adr/0306-listing-and-lookup-by-name.md) 的单码元换法。非 ASCII 的每一对先后没有真机答卷，只核对和旧版一致。

## 少分配什么

旧版按排序键排，每个普通名字单独分配一份大写副本。现在先比相邻的名字，原字相同就跳过，不同才转大写，相等继续往后比。
如果已经排好，连下标表也不用建。只要碰到逆序，就把全部大写名字接到同一块里，每个名字开头一格表示点、双点或普通名字。
另一个数组记各段切片和原下标，先按切片、再按原下标排序。大写相同的仍按原顺序交给程序。照下标成环换位，文件名、编号和属性一起走。
一次查询返回前两个临时数组都释放，不跨次缓存目录。原来的筛选、续读和重来照旧。

试过直接拿名字反复比、遇到不同码元就换大写。4096 个首字各不相同的汉字名，x86_64 单量排序从 617.10 增至 2480.18 微秒。
所以只把这种比较用在开头判断有没有逆序，后面真正排序时用换好的键。

## 单量排序

[手量用例和对照](../../base/crates/nt/src/listing/tests/order.rs)把旧版和新版编进同一个发布构建，给两者相同的 4096 项。
先暖一轮，再量七轮，每轮交换先后，每版八次取平均，表里取七轮中位。计时只含排序和释放临时表，造名字、克隆输入和逐项对照在计时外。
普通名为五位编号接 `-Report.文档.Final.bin`，顺序从 0 到 4095，乱序用序号乘 2531 再对 4096 取余。其余三组也照这个次序。
汉字组从 U+4E00 加编号再接「记录.txt」，短名只用编号，长前缀在普通名前加 16 次「项目文档存档」。

| 输入（码元数） | x86_64 旧 → 新（微秒） | 变化 | aarch64 旧 → 新（微秒） | 变化 |
|---|---:|---:|---:|---:|
| 顺序（25） | 406.03 → 26.32 | -93.5% | 257.77 → 22.60 | -91.2% |
| 乱序（25） | 751.45 → 583.59 | -22.3% | 530.73 → 449.05 | -15.4% |
| 汉字（7） | 564.38 → 425.32 | -24.6% | 375.41 → 313.45 | -16.5% |
| 短名（5） | 479.95 → 359.83 | -25.0% | 364.05 → 294.84 | -19.0% |
| 长前缀（121） | 11442.90 → 11218.21 | -2.0% | 7322.73 → 7205.56 | -1.6% |

## 第一次查询的分配

用临时的单线程 x86_64 测量程序，分别编入改前、改后的 listing.rs，优化编译。预先造好上述普通名的 4096 条 Entry。
在 `Cursor::ask` 前清零两个计数器，读目录的闭包直接移入这批条目。无筛选，查第 12 类、单条，只给固定头的 12 字节。
两版都答 `BUFFER_OVERFLOW` 并保留快照。用 Rust GlobalAlloc 把分配转给 System，每次申请累加次数和 Layout 的字节数，返回后读计数。
这是本次查询向分配器申请的总量，没量进程峰值、分配器取整和文件系统。

| 输入 | 旧次数 | 新次数 | 旧字节 | 新字节 |
|---|---:|---:|---:|---:|
| 顺序 | 4098 | 1 | 368652 | 12 |
| 乱序 | 4098 | 3 | 368652 | 311308 |

两边都含返回的 12 字节。减掉它，乱序的排序临时量少 57344 字节。新表每项有 26 个两字节码元和 24 字节的切片与原下标，
4096 × (52 + 24) = 311296 字节。名字很长时仍需一块连续的空间放全部键。目录基本排好、到最后才逆序时，前面的检查也会多走一趟。

## 从 Windows 程序量全程

同一份 [find.c](../../tools/base-bench/find.c) 和 rt，旧版在这次改动前编好留用，新旧宿主都是 x86_64 发布构建。
[脚本](../../tools/base-bench/find.sh)每次另建测试盘，从 FindFirstFileExW 到 FindClose，含取属性、核对每个返回名字和检查重复。
每组先暖一次，量七次，另查漏项。题目和数据同[筛选复测](find.md)，其中 all 是全列，exact 只查一个名字，其他条件会先筛掉大多数文件。

先跑旧新、新旧两对。32 位有些筛选变慢，再跑新旧、旧新两对。每格是该次七轮中位，合计取每版全部 28 个读数的中位，单位微秒。
末列负数表示缩短。

| 位数 | 条件 | 找到 | 第一对 | 第二对 | 第三对 | 第四对 | 合计旧 → 新 | 耗时变化 |
|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 64 | exact | 1 | 1897.8 → 1804.4 | 1868.7 → 1916.0 | 1931.4 → 1925.6 | 2052.9 → 1775.6 | 1899.70 → 1837.50 | -3.3% |
| 64 | ext | 256 | 2755.6 → 2459.4 | 2655.7 → 2684.6 | 2763.4 → 2737.6 | 2730.5 → 2613.1 | 2728.70 → 2601.75 | -4.7% |
| 64 | prefix | 100 | 2248.3 → 2018.5 | 2164.9 → 2129.4 | 2186.3 → 2253.6 | 2228.0 → 2138.7 | 2211.80 → 2133.40 | -3.5% |
| 64 | dotless | 256 | 2750.7 → 2428.2 | 2541.9 → 2604.5 | 2705.3 → 2789.1 | 2721.5 → 2443.6 | 2703.35 → 2541.85 | -6.0% |
| 64 | middle | 256 | 2925.5 → 2667.6 | 2769.3 → 2920.7 | 2956.2 → 2931.7 | 2855.1 → 2853.0 | 2904.80 → 2866.45 | -1.3% |
| 64 | questions | 256 | 3475.5 → 3228.8 | 3383.6 → 3320.9 | 3412.3 → 3523.2 | 3371.8 → 3370.9 | 3397.95 → 3336.60 | -1.8% |
| 64 | all | 4096 | 15708.1 → 14209.5 | 15204.2 → 14983.0 | 16366.6 → 15029.0 | 16904.7 → 14567.2 | 15925.20 → 14913.55 | -6.4% |
| 32 | exact | 1 | 1858.0 → 1994.1 | 1885.1 → 1950.5 | 1847.0 → 1960.0 | 1823.7 → 1960.6 | 1854.40 → 1960.30 | +5.7% |
| 32 | ext | 256 | 2605.2 → 2789.2 | 2663.9 → 2821.8 | 2693.5 → 2679.7 | 2572.3 → 2744.1 | 2657.00 → 2753.35 | +3.6% |
| 32 | prefix | 100 | 2106.1 → 2232.3 | 2149.3 → 2291.4 | 2192.0 → 2071.3 | 2177.4 → 2228.5 | 2163.45 → 2230.40 | +3.1% |
| 32 | dotless | 256 | 2678.5 → 2691.2 | 2630.6 → 2734.5 | 2672.5 → 2703.6 | 2598.6 → 2767.5 | 2632.00 → 2714.70 | +3.1% |
| 32 | middle | 256 | 2978.0 → 2891.3 | 2846.8 → 2976.2 | 2950.2 → 2934.2 | 2903.7 → 2910.7 | 2918.70 → 2943.30 | +0.8% |
| 32 | questions | 256 | 3528.4 → 3483.0 | 3444.0 → 3407.8 | 3536.4 → 3467.0 | 3471.1 → 3296.0 | 3514.50 → 3431.85 | -2.4% |
| 32 | all | 4096 | 15766.9 → 15493.9 | 15816.3 → 15807.2 | 16098.2 → 15758.3 | 15476.5 → 17246.5 | 15779.60 → 15802.25 | +0.1% |

64 位全列四对都缩短，合计 15.93 → 14.91 毫秒。32 位全列前三对略短，第四对反向，合计 15.78 → 15.80 毫秒，没量到全程提速。
32 位查单名和无点名四对都更慢。查单名时只有一项，两版都不用比较名字，不能把差额归给排序本身。
这里没有把读盘、转码、取属性和跨位数调用逐段拆开，不能断定原因。真实 32 位软件还要复测这些条件。

## 核对

- 第 63 类单条续读。22 个条目轮换和反过来轮换，共 44 组，逐条对文件号和 UTF-16 原字节。含点名、只差大小写、空名、内嵌零、表情和孤立代理项。异常名字只用合成输入。
- 7 个不同的排序键试遍 5040 种排列。另按每页 256 个分批覆盖全部 65536 个 UTF-16 码元，核对相邻项正反比较和整批结果。预期由旧排序生成。
- 用新宿主跑 [probe.c](../../tools/nt-answers/probe.c) 的 `only NtQueryDirectoryFile`，取同名前缀的行，逐字节对 [64 位](../../tools/nt-answers/windows/windows-2025.tsv)和 [32 位](../../tools/nt-answers/windows32/windows-2025.tsv) 的 Server 2025 答卷，分别 15/15。编整卷时其他题有类型别名、初始化等警告。
- 沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只验单进程，未验跨进程续读、真实软件启动或网络盘。

## 复测

在带 rt、两种位数的 mingw-w64、timeout 和两个 Rust 目标的仓库根运行。先核对排序、回填和宿主的读目录，再跑单进程查找和真卷。
比较旧版全程时，另用改前的工作树编好发布目录，在同一棵测试树把目录传给 `bash tools/base-bench/find.sh`。
沙盒外核对传句柄的提示是否消失。脚本只测单进程，多个进程共用目录句柄要另测。

```bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US KEAINIE_BASE_SCALE=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/q.XXXXXX")
trap 'rm -rf "${w:?}"' EXIT
export KEAINIE_HOME="$w" TMPDIR="$w"
for cpu in x86_64 aarch64; do
    arch="$cpu-apple-darwin"
    (cd base && cargo test --offline -j 3 --target "$arch" -p base-nt --lib -- listing:: file::tests:: --test-threads=1)
    (cd base && cargo test --offline -j 3 --target "$arch" -p base-host --lib -- listing_hands_back listings_see the_drive_root_lists case_insensitive_folders a_folder_knows_when --test-threads=1)
    (cd base && cargo test --release --offline -j 3 --target "$arch" -p base-nt --lib -- listing::tests:: --ignored --nocapture --test-threads=1)
done
arch=x86_64-apple-darwin
(cd base && cargo build --release --offline -j 3 --target "$arch" -p base-host --lib --bin keainie-base)
build="$CARGO_TARGET_DIR/$arch/release"
bash tools/base-bench/find.sh "$build"
out=$(find "$build/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$build/keainie-base" "$build/libbase_host.dylib" "${out%/*}"/*.so "$w/"
for cpu in x86_64 i686; do
    h="$w/$cpu"
    mkdir "$h"
    CC="$cpu-w64-mingw32-gcc" bash tools/nt-answers/answers.sh build "$h/q.exe"
    (cd "$h" && HOME="$h" KEAINIE_HOME="$h" TMPDIR="$h" timeout --foreground 40 "$w/keainie-base" \
        --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$h/q.exe" only NtQueryDirectoryFile </dev/null) \
        | tr -d '\r' | grep '^NtQueryDirectoryFile/' > "$w/actual"
    standard=windows
    if [ "$cpu" = i686 ]; then standard=windows32; fi
    grep '^NtQueryDirectoryFile/' "tools/nt-answers/$standard/windows-2025.tsv" > "$w/wanted"
    diff -u "$w/wanted" "$w/actual"
    wc -l "$w/actual"
done
```
