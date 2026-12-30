# 查一个名字时，哪些目录项可以不转码（B173，2026-12-28）

> 下文为原分支 3f792b0d 的记录。第 3 批复核另列现树的取舍和实测。

微软《NtQueryDirectoryFile》《FsRtlIsNameInExpression》规定了查找条件和通配符。
[真卷](../../tools/nt-answers/q_listdir.h)的 `replace_restart` 覆盖了重来时换条件。
按 [ADR 0306](../adr/0306-listing-and-lookup-by-name.md)，先比名字，合格才取属性。
[上次量排序](listing-order.md)时，32 位查单名慢了 5.7%。这个条件只交回一项，排序不用比名字。
查一个已存在的名字，宿主仍逐项把 UTF-8 换成 UTF-16。这次把这段单独拿出来量。

## 哪些能省

[查找条件](../../base/crates/nt/src/listing.rs)沿用原来的拆法。首个通配符之前和末个通配符之后的字都得对上。
没有通配符时整个条件是固定前缀。宿主在[读目录项](../../base/crates/host/src/files.rs)时用游标记住的同一份条件。

- 有损转换后，UTF-16 的码元数至多等于原字节数。连固定部分都比原字节数长，可以跳过。
- 从前往后比前缀，从后往前比后缀。目录项中的 ASCII 字节独占一个码元，可直接和条件比大写。遇到非 ASCII 就停比这一端。
  例如 `ſ` 的大写是 `S`，不能见到高位字节就排除。无效 UTF-8 仍交给原先的替换规则。
- 单独的 DOS 星号不能越过最后一个点，含 ASCII 点的名字可直接跳过。带后缀、前缀的组合保持原来的判法。
- 其余仍转 UTF-16，照原规则判断，保留盘上的大小写。普通单星号全选。符号链接自己的点名和挂载名原来就是 UTF-16，直接走完整匹配。
  不记目录内容，不按第一个命中提前结束。缺名时的卷检查、取属性、排序和续读不变。

## 转码和筛选

[手量题](../../base/crates/nt/src/listing/tests/raw.rs)和 [find.c](../../tools/base-bench/find.c) 用同样的 4096 个名字。
每 16 个里一个无扩展名，一个以 `.文档.Final.Txt` 结尾，余下为 `.文档.Final.bin`。
同一发布测试程序里交替跑「全部转完再匹配」和「先比字节，再转可能命中的」。两边用相同的完整匹配器，复用一个缓冲。
先暖一轮，再量七轮，每轮各扫 16 遍取平均。下表为每轮均值的中位数，单位微秒。这里不含读盘、取属性、保留条目或排序。

| 条件 | 命中 | x86_64 全转 → 先筛 | aarch64 全转 → 先筛 |
|---|---:|---:| ---: |
| 00257-Report.文档.Final.Txt | 1 | 165.78 → 18.95 | 190.86 → 12.76 |
| *.txt | 256 | 182.12 → 27.64 | 195.47 → 21.31 |
| 000* | 100 | 169.41 → 22.47 | 191.08 → 15.21 |
| 单 DOS 星号 | 256 | 212.30 → 52.61 | 216.96 → 38.09 |
| 全选 | 4096 | 153.12 → 165.30 | 189.76 → 148.07 |
| 项目* | 0 | 166.77 → 13.27 | 191.49 → 8.49 |

全选时不能省转码，x86_64 单量多了 12.18 微秒，aarch64 少了 41.69 微秒。两边方向不同，全选不能算作稳定收益。`项目*` 这一组的目录项都以数字开头，不能代表全中文目录。
如果首尾都是非 ASCII，能提前排除的名字会更少。

## 从 Windows 程序量全程

同一配套 rt、同一层临时目录。两种位数都经 x86_64 宿主。用 [find.sh](../../tools/base-bench/find.sh) 每次建一张新盘，
从 FindFirstFileExW 量到 FindClose。每次核对名字、重复和漏项。每组先暖一次再量七次。完整条件和造数见[上次筛选](find.md)。

### 开发构建

先试了一版只比两端的改动，32 位查无扩展名从 6691.3 到 7666.5 微秒，全列从 30198.9 到 31941.1 微秒。
于是跳过空的前后缀，单独处理单星号和单 DOS 星号。这一轮不计入下表。
定稿按新旧、旧新跑了两对。各版每格 14 次取中位，单位微秒。共 392 次计时查找，8 次 END。

| 条件 | 64 位旧 → 新 | 32 位旧 → 新 |
|---|---:|---:|
| 查单名 | 4616.15 → 2044.75 | 4979.20 → 2165.25 |
| 扩展名 | 6273.55 → 3642.80 | 6751.40 → 3874.65 |
| 前缀 | 5157.20 → 2574.20 | 5507.60 → 2645.45 |
| 无扩展名 | 6106.15 → 3100.45 | 6510.35 → 3274.10 |
| 中间多星号 | 13025.00 → 10336.90 | 13709.85 → 10553.15 |
| 五个问号 | 20622.75 → 14886.20 | 21233.60 → 15152.80 |
| 全列 | 27460.60 → 26808.10 | 29610.05 → 28416.95 |

64 位全列第一对 24019.8 → 25629.9，第二对 28594.2 → 26846.2，方向不同。开发构建的降幅不能套到发布构建。

### 发布构建

对照树从本轮动手前保留的三个源码文件还原，其他代码与新树相同。两边都用工作区默认发布参数。
按新旧、旧新各跑一对，各版每格 14 次取中位，单位微秒。共 392 次计时查找，8 次 END。变化列为相对旧版的耗时变化。

| 条件 | 64 位旧 → 新 | 变化 | 32 位旧 → 新 | 变化 |
|---|---:|---:|---:|---:|
| 查单名 | 1709.50 → 1511.00 | -11.6% | 1758.30 → 1447.90 | -17.7% |
| 扩展名 | 2353.60 → 2139.75 | -9.1% | 2473.80 → 2093.60 | -15.4% |
| 前缀 | 1930.65 → 1743.50 | -9.7% | 2008.85 → 1695.85 | -15.6% |
| 无扩展名 | 2322.05 → 2100.65 | -9.5% | 2466.00 → 2039.00 | -17.3% |
| 中间多星号 | 2577.60 → 2357.90 | -8.5% | 2668.25 → 2337.95 | -12.4% |
| 五个问号 | 3305.95 → 2598.00 | -21.4% | 3153.10 → 2611.35 | -17.2% |
| 全列 | 13768.70 → 12343.50 | -10.4% | 14863.15 → 11840.75 | -20.3% |

查单名的两对中位数，64 位分别为 1713.3 → 1589.6、1705.7 → 1435.7，32 位分别为 1756.2 → 1448.3、1779.3 → 1441.5。
两对都是新版更快。全列时，64 位第一对 13390.6 → 13795.7，第二对 14479.4 → 11076.9，变化方向相反。
两对各自的新旧测量之间都隔着编译，另一次打算紧挨着量的复测没取得完整结果，检查时 target-cx 已消失。
全列仍要转换全部名字，机器负载和文件系统缓存没有隔离，不能把整程差额全部算成少转码的收益。

## 正确性和没测到的地方

- [对照题](../../base/crates/nt/src/listing/tests/raw.rs)让同一组字节分别直接转码匹配、先比两端再匹配，核对留下的原名。27 个条件各试 1040 个输入，共 28080 组。含全部单字节、高位字节前后拼 ASCII、截断序列、大小写、中文、表情、普通和 DOS 通配符。坏字节只在内存里测。
- 另查落选的五类名字不动转码缓冲。游标两次带条件重来、两次不带条件重来，核对返回的名字和长度。普通目录、盘根、挂载点、受保护的字体链接和已存的属性在宿主测。
- 用配套 rt 跑 [probe.c](../../tools/nt-answers/probe.c) 的 `only NtQueryDirectoryFile`，逐字节比较 [64 位](../../tools/nt-answers/windows/windows-2025.tsv)和 [32 位](../../tools/nt-answers/windows32/windows-2025.tsv) Server 2025 答卷的同名前缀，分别 15/15。编整卷时其他题有严格别名等警告。
- 自动审批在单量 readdir 的组合命令启动前返回 `approval request failed`，没有读目录本身的独立耗时。四次发布编译时 target-cx 消失，重建后才测成。跨进程传句柄报 `Operation not permitted (os error 1)`。只验了单进程，没验跨进程续读、外接卷、网络盘或真实软件。前一轮 32 位变慢的原因仍未分清。

## 复测

在有 rt、两种 Darwin Rust 目标、两种位数 mingw-w64 和 timeout 的测试树根运行。现树两个架构各跑两项手量，Windows 程序用 x86_64 宿主。
对照时另用改动前的树按同样参数构建，在同一棵测试树交替给 `bash tools/base-bench/find.sh` 传两版发布目录。量开发构建时去掉宿主构建的 `--release`，目录换成 debug。
沙盒外检查传句柄提示是否消失。再用 32 位解压软件向已有同名文件的目录解压，核对覆盖提示、文件名大小写和解压后的内容。

```bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US KEAINIE_BASE_SCALE=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/raw.XXXXXX")
trap 'rm -rf "${w:?}"' EXIT
export TMPDIR="$w" KEAINIE_HOME="$w"
for arch in x86_64-apple-darwin aarch64-apple-darwin; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch" -p base-nt --lib -- listing:: file::tests:: --test-threads=1)
    (cd base && cargo test --offline --locked -j 3 --target "$arch" -p base-host --lib -- listing_hands_back listings_see the_drive_root_lists case_insensitive_folders a_folder_knows_when a_folder_hung_under a_child_cannot_name_a_guarded_file --test-threads=1)
    (cd base && cargo test --release --offline --locked -j 3 --target "$arch" -p base-nt --lib -- listing::tests:: --ignored --nocapture --test-threads=1)
done
arch=x86_64-apple-darwin
(cd base && cargo build --release --offline --locked -j 3 --target "$arch" -p base-host --lib --bin keainie-base)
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
