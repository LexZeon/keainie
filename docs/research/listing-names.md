# 列目录时保留原名的开销（B173）

据微软《NtQueryDirectoryFile》《FILE_NAMES_INFORMATION》、[第四十一批题](../../tools/nt-answers/q_listdir.h)
和 [ADR 0306](../adr/0306-listing-and-lookup-by-name.md)，按名字筛选后仍要交回原来的大小写和 UTF-16 名字。
[先比字节](listing-raw.md)省掉了一部分落选项的转码。那次手量反复用同一块缓冲，
而[宿主](../../base/crates/host/src/files.rs)每接收一个名字就取走整块缓冲，下次要重新分配。
这次目标是全选英文、中文和带表情的三组，单量各快至少一成，留下的名字容量不增加，实盘全列不慢过一成。

## 什么时候算长度

[Filter::select](../../base/crates/nt/src/listing.rs) 仍先看能否按字节排除。只改要转码的部分。

- ASCII 每字节一个码元，直接展开。迭代器事先知道长度。
- 其余仍用原来的有损转换。新缓冲先按字符累加 UTF-16 长度，给补充平面字符留两格，再按原顺序转码。
  坏字节仍交给同一个转换函数，按产生的替换字符计长。没改大写表、通配符、排序或分页。
- 第一版在容量小于输入字节数时都计算长度。混合名占 31 个 UTF-8 字节、27 个 UTF-16 码元。
  用中文条件连续筛掉 4096 项，每个都重算，八对全慢。x86_64 中位 283.44 → 335.42 微秒，aarch64 为 235.855 → 290.56。
  因此只在没分配过空间时预留。已有的缓冲仍可继续长大，落选长名后再命中短名也不强制缩小。
  下面的容量只代表指定目录。

## 量法

2026-12-28，同一台 Apple 芯片 Mac，a6d3e8cc 与本轮改动，release，单线程。两版用同一份新基准。
本轮没同时编译或跑别的重活，没查用户进程或清系统缓存。每组八对，奇数对旧版先，偶数对新版先，按版本分别取八次中位数。
时间单位是微秒，括号内是新版耗时更少的对数。每次都核对结果。

[留名基准](../../base/crates/nt/examples/listing_names.rs)每轮 4096 个名字，后半段为四位序号和 snapshot，八个里一个 TxT，其他 dat。
前四组全选，后两组沿用混合名。只量筛选、转码和把原名交给列表。造名、预留外层列表、按输入顺序逐项对照、统计容量和释放列表在计时外。
预热一轮，后 31 轮取中位数。字节数是所有命中项的 Vec 容量乘二，两种架构相同，不含容器头、分配器取整和临时空间，没量进程峰值。

| 前缀和条件 | 命中 | 名字容量，字节 | x86_64 | aarch64 |
|---|---:|---:|---:|---:|
| project-volume | 4096 | 393216 → 262144 | 643.895 → 96.94（8） | 463.25 → 73.96（8） |
| 项目资料归档目录 | 4096 | 229376 → 212992 | 494.29 → 361.15（8） | 387.15 → 332.69（8） |
| 项目-volume | 4096 | 360448 → 221184 | 641.54 → 292.92（8） | 476.165 → 252.48（8） |
| 📷📁😀 | 4096 | 360448 → 196608 | 638.00 → 281.50（8） | 460.06 → 236.79（8） |
| 混合名，`*.TXT` | 512 | 45056 → 27648 | 104.56 → 60.27（8） | 79.33 → 48.60（8） |
| 混合名，`文件*` | 0 | 0 → 0 | 283.54 → 285.69（1） | 236.00 → 239.185（0） |

四种全选都达到目标。混合名少留 136 KiB。全落选两种架构仍分别慢 0.76%、1.35%，这组原本就只分配一次缓冲，
新版另有 ASCII 判断。两种架构各对照 8 × 2 × 6 × 32 轮，名字和次序不符 0 / 3072。

## 实盘

沿用 [listing_masks](../../base/crates/host/examples/listing_masks.rs)，x86_64，同一目录 4096 个混合名文件。
两版都把 files/names.rs 的两处系统卷探测路径暂时限到工作目录，测后还原。打开目录在计时外。
从首次查询到第 12 类整页，含读目录、按名筛选、查属性、排序、回填。预热一轮，后五轮取中位数。
计时后逐项查名字、偏移、长度、末尾和状态。

| 条件 | 项数 | 耗时 | 变化 |
|---|---:|---:|---:|
| `*` | 4098 | 12762.5 → 12194.5（7） | −4.45% |
| `项目-VOLUME-0000-snapshot.txt` | 1 | 1919.5 → 1919（3） | −0.03% |
| `*.txt` | 512 | 2844.5 → 2791.5（8） | −1.86% |
| `项目-Volume-0*.dat` | 875 | 4157.5 → 4048.5（8） | −2.62% |
| `<.txt` | 512 | 2849 → 2789.5（8） | −2.09% |
| `*->>>>-snapshot.txt` | 512 | 3130 → 3077（6） | −1.69% |
| `<.dat` | 3584 | 11150 → 10827（7） | −2.90% |
| `*->>>>-snapshot.dat` | 3584 | 13145.5 → 12697（7） | −3.41% |
| `*"*` | 4098 | 14679 → 14183.5（6） | −3.38% |

实盘对照共 8 × 2 × 9 × 6 次查询，不符 0 / 864。查单名中位基本没变。全列含点名两项，八对分别为
12809 → 12018、12541 → 12183、12439 → 12928、12624 → 12560、12716 → 12257、13563 → 12206、12859 → 12117、12929 → 12004。

## 测试与复测

[回归测试](../../base/crates/nt/src/listing/tests/raw.rs)改前在 aarch64 报 `a × 7，长 7，容量 8`。
覆盖 1～4 字节 UTF-8 边界、组合字符、坏字节、长短名和落选后复用。已有题另查单字节变化、点名、DOS 通配符、排序和分页。
未跑 Windows 程序，不能据此推算软件启动或解压耗时。

在带两种 Rust 目标、MinGW、timeout 和配套 rt 的 Mac 测试树根运行下行。前半段用正常的系统卷探测，
末行另跑两种位数的 FindFirstFileExW。复现对照时，把 listing_names.rs 也放入 a6d3e8cc 测试树，
分别编好两版，按上面顺序交替跑同架构的同名程序。实盘共用一份 KEAINIE_HOME，prepare 只做一次。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_PLAIN=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/names.XXXXXX")
export KEAINIE_HOME="$work" TMPDIR="$work"
trap 'rm -rf "${work:?}"' EXIT
(
  cd base
  for arch in x86_64-apple-darwin aarch64-apple-darwin; do
    cargo test -j 3 -p base-nt --lib --target "$arch" listing:: -- --test-threads=1
    cargo test -j 3 --release -p base-nt --lib --target "$arch" listing:: -- --include-ignored --test-threads=1
    cargo test -j 3 -p base-host --lib --target "$arch" -- --test-threads=1 \
      listing_hands_back_only_the_names_kept listings_see_the_records the_drive_root_lists_no_dots \
      a_folder_hung_under_a_drive_is_found_there_and_cannot_be_written \
      a_folder_knows_when_an_exact_name_is_surely_missing names_match_ignoring_case case_insensitive_folders_are_known
    cargo run -j 3 --release -p base-nt --target "$arch" --example listing_names
  done
  cargo build -j 3 --release -p base-host --target x86_64-apple-darwin --example listing_masks
  bench="$CARGO_TARGET_DIR/x86_64-apple-darwin/release/examples/listing_masks"
  "$bench" prepare
  "$bench"
)
bash tools/base-bench/find.sh
~~~
