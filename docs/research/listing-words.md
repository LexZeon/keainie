# 在文件名中间搜几个词（B173）

依据微软《FsRtlIsNameInExpression》《NtQueryDirectoryFile》、[第四十一批题](../../tools/nt-answers/q_listdir.h)和 [ADR 0306](../adr/0306-listing-and-lookup-by-name.md)。
[上次](listing-once.md)已去掉游标里的第二次筛选。这次量剩下的一次。比如查 `*volume*shot*.dat`，固定后缀对上后，
仍要把中段每个字和条件的每一格组合起来算。改前定下目标，双词搜索至少省一成时间，全列、确名、按扩展名查不慢过一成，程序拿到的名字、顺序和页尾都不变。

## 为什么从左到右找就够

- 普通星号能吃任意长的一段，也可以不吃字。[筛选器](../../base/crates/nt/src/listing.rs)拆掉固定两端后，
  如果余下的条件以星号开头和结尾，中间只有普通星号和文字，就从左到右依次找每个非空词。第一个词换成更早出现的同一个词，
  只会给下一词留下更多位置。下次从词尾之后接着找，不能重叠。例如 `*ABA*BA*` 能选中 ababa，不能选中 aba。
- 仍按一个 UTF-16 码元换一个大写。只在中段不超过 256 个码元时走这条路，暂用栈上 512 字节，先比词尾，再核对全词。
  超过这个长度、带问号或有 DOS 特殊规则的组合仍逐行算。未改大写表、坏字节、短名、排序和续页。
- 单独能简化的是末尾的 `*"*`。这里的双引号是 DOS_DOT，到名字末尾可以跳过。第一颗星吃完剩下的名字就够了。
  后面还有固定文字时不能这样省，例如 `*"*A` 不能匹配 a。B200 还没拿到真 Windows 答案的边角保持原判。

## 实盘

2026-12-28，基线 `b4109bf4d` 和本次改动。同一台 Mac，x86_64-apple-darwin 发布版经 Rosetta，单线程，没有清系统缓存。
两版用同一份[基准](../../base/crates/host/examples/listing_masks.rs)，都临时把系统卷探测限在工作目录。4096 个空文件，
例如 `项目-volume-0000-snapshot.TxT`，每八个有一个 TxT，其他是 dat。目录只建一次。计时从新游标第一次查询开始，含读盘、筛选、查属性、排序和拼第 12 类答案。
计时后逐个核对原名、次序、偏移、末条长度、状态和 Information。分页另核对每页全部字节和读完再查的结果。
每组预热一次，取后五次中位。每批八对，单数对先旧后新，双数对先新后旧。下表是每批各版的中位微秒和相对变化。

| 条件 | 项数或页数 | 第一批 | 变化 | 第二批 | 变化 | 新版更快 |
|---|---:|---:|---:|---:|---:|---:|
| `*` | 4098 | 9889.5 → 9890 | ≈0% | 10025.5 → 10003.5 | -0.2% | 7/16 |
| `项目-VOLUME-0000-snapshot.txt` | 1 | 1731.5 → 1731 | ≈0% | 1779.5 → 1769.5 | -0.6% | 6/16 |
| `*.txt` | 512 | 2471 → 2466 | -0.2% | 2511 → 2544 | +1.3% | 6/16 |
| `*snapshot*` | 4096 | 11664 → 10442.5 | -10.5% | 11681.5 → 10513.5 | -10.0% | 15/16 |
| `*目*00*shot*.txt` | 37 | 1806 → 1588.5 | -12.0% | 1855 → 1608 | -13.3% | 16/16 |
| `*volume*shot*txt*` | 512 | 5144 → 3086 | -40.0% | 5155 → 3106 | -39.7% | 16/16 |
| `*volume*shot*.dat` | 3584 | 10478 → 9415.5 | -10.1% | 10659 → 9446 | -11.4% | 16/16 |
| `项目-Volume-0*.dat` | 875 | 3560 → 3608 | +1.3% | 3620.5 → 3610 | -0.3% | 7/16 |
| `<.txt` | 512 | 2496 → 2530 | +1.4% | 2545 → 2540.5 | -0.2% | 6/16 |
| `*->>>>-snapshot.txt` | 512 | 2648 → 2662.5 | +0.5% | 2685.5 → 2685.5 | ≈0% | 8/16 |
| `<.dat` | 3584 | 9051.5 → 9082.5 | +0.3% | 9086.5 → 9062.5 | -0.3% | 8/16 |
| `*->>>>-snapshot.dat` | 3584 | 9904.5 → 10025 | +1.2% | 9971 → 10059.5 | +0.9% | 7/16 |
| `*"*` | 4098 | 11109 → 10083.5 | -9.2% | 11267.5 → 10146.5 | -9.9% | 15/16 |
| `分页` | 74 | 10115.5 → 9938 | -1.8% | 10159 → 10155.5 | ≈0% | 11/16 |

共 32 次启动，每次 14 组各跑 6 遍，2688 次核对无误。两批双词都达到目标。全列、单名、扩展名变化在 1.3% 以内，
没有把小幅波动当作收益。这里只量工作目录所在卷的热读，未量进程峰值、真实软件启动或跨进程写入。

| 双词加扩展名，微秒 | 每次的中位数，按运行对次序 |
|---|---|
| 第一批，旧 | 10708、10331、10587、10345、10318、10369、10638、10641 |
| 第一批，新 | 9464、9426、9179、9347、9401、9407、9424、9429 |
| 第二批，旧 | 10385、10663、11751、13469、11953、10351、10546、10655 |
| 第二批，新 | 9428、9431、9787、11012、9597、9152、9155、9461 |

## 重复字

首版直接对每个候选位置换大写，第一批实盘双词省 14.1%，但在 255 个「文」里找连续 96 个「文」再加 B，
每个位置都差最后一字。临时程序单量匹配，x86_64 旧版 27350 纳秒，首版 278892 纳秒。改为只转换一次并先比尾字后，再用同一程序量，
旧版 28032 纳秒，新版 4612 纳秒。临时程序直接取两版筛选器源码，另用固定种子 753 混合生成字母、汉字、孤立代理项和各类通配符，答 `100000 对通过，命中 71481`。

[留下的计时题](../../base/crates/nt/src/listing/tests/raw.rs)在同一个发布版测试程序里交替调用原逐行函数和新版筛选器。
名字是 255 个相同的字。条件是两个星号，中间重复这个字若干次再加 B，两边都应答不匹配。
一轮各 100 次，去掉预热一轮，取后七轮每次耗时的中位数，单位纳秒。这里直接调用逐行函数，与上面单独编两版的计时分开看。

| 字 | 次数 | x86_64 | aarch64 |
|---|---:|---:|---:|
| a | 4 | 3764 → 370 | 2094 → 305 |
| a | 32 | 16110 → 363 | 9975 → 298 |
| a | 96 | 41131 → 352 | 24371 → 270 |
| 文 | 4 | 7555 → 4676 | 5191 → 3290 |
| 文 | 32 | 21612 → 4668 | 13565 → 3283 |
| 文 | 96 | 46632 → 4660 | 28868 → 3365 |
| é | 4 | 4937 → 2305 | 3432 → 1439 |
| é | 32 | 17290 → 2297 | 11237 → 1466 |
| é | 96 | 42525 → 2290 | 26371 → 1365 |

## 核对

- 文件和目录调试测试两架构各 `47 passed; 0 failed; 3 ignored`，发布版目录含手量各 `32 passed; 0 failed; 0 ignored`。
  原题穷举短串，新题对照整行匹配，覆盖连续星号、词语重叠、大小写、半个代理对、DOS 符号和 255～257 码元边界。
- 宿主单测设 KEAINIE_BASE_TEST_PLAIN=1、KEAINIE_BASE_TEST_LOCAL_VOLUME=1，两架构各 `12 passed; 0 failed`。
  包括普通目录、挂载点、链接和恢复暂存文件后重读。
- 临时只选 INFO_CALLS 第一项，沿用实盘基准的卷探测限制。两个架构直接跑目录 C 题，各过 1 项。
  x86_64 另将同组题编成 64 位 DLL，经工作树 rt 的 ntdll.dll 入口答 `单题 NtQueryDirectoryFile：全对`。选题和限卷已还原。
  这组对照仓库里的 Windows 答案，多星号的新增组合另和原算法核对。

## 复测

在有 rt、两种 MinGW、timeout 和两套 Rust 目标的 Mac 验收副本根跑。恢复默认的卷探测，最后用两种位数的 FindFirstFileExW 核对真实调用。
要做前后对照，在基线也放本次的 listing_masks.rs，分别编好两版，保持同一个临时家，只 prepare 一次。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_PLAIN=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_TEST_LOCAL_VOLUME
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/words.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
  cd base
  for arch in x86_64-apple-darwin aarch64-apple-darwin; do
    cargo test --offline --locked -j 3 --release -p base-nt --target "$arch" --lib -- --include-ignored --nocapture --test-threads=1 listing::
    cargo test --offline --locked -j 3 -p base-host --target "$arch" --lib -- --test-threads=1 \
      listing_filters_every_source_before_returning listing_hands_back_only_the_names_kept listings_see_the_records \
      the_drive_root_lists_no_dots a_folder_hung_under_a_drive_is_found_there_and_cannot_be_written \
      a_folder_knows_when_an_exact_name_is_surely_missing names_match_ignoring_case case_insensitive_folders_are_known
  done
  cargo build --offline --locked -j 3 --release -p base-host --target x86_64-apple-darwin --example listing_masks
  bench="$CARGO_TARGET_DIR/x86_64-apple-darwin/release/examples/listing_masks"
  "$bench" prepare
  "$bench"
)
bash tools/base-bench/find.sh
~~~
