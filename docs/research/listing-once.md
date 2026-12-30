# 大目录里每个命中的名字只匹配一次（B173）

依据微软《NtQueryDirectoryFile》《FsRtlIsNameInExpression》、[第四十一批题](../../tools/nt-answers/q_listdir.h)和 [ADR 0306](../adr/0306-listing-and-lookup-by-name.md)。
[上轮](listing-suffix.md)缩短了每次匹配要处理的后缀，宿主和游标仍各匹配一次。搜名字中间的词时，每个命中的名字原先要填两次通配符表。
这次先定下目标，命中多的多段搜索中位耗时至少降低一成，全列、确切名字和普通扩展名不慢过一成。原名、次序、状态和续查结果都得一样。

## 谁来筛选

- [宿主](../../base/crates/host/src/files.rs)从盘上读到的名字，原先就用本次条件的 `select` 转码和筛选，再取属性。挂载点和打开链接本身时合成的点名也先用同一条件的 `matches`。中途放回暂存文件后重读仍传同一个条件。
- [系统调用](../../base/crates/host/src/calls.rs)把这批结果交给 [Cursor::ask_filtered](../../base/crates/nt/src/listing.rs)，沿用原规则排序、分页和写出。能交回未筛选目录的调用方沿用 `ask`，在排序前保留命中的项。两条路共用记住条件、重来和续查的逻辑。没有缓存目录内容，也没改短名、尾点和通配符的判法。

## 交替计时

2026-12-28，基线 `d4fa75711` 和本轮，x86_64-apple-darwin 发布构建，同一台 Mac、同一目录、单线程。两版编译时都临时把系统卷探测限在工作目录，开目录在计时外。
[基准](../../base/crates/host/examples/listing_masks.rs)沿用 4096 个空文件，名字如 `项目-volume-0000-snapshot.TxT`，每八个里有一个 TxT，其他是 dat。两版都加了搜中间一个词、两个词的条件，旧版调用原来的 `ask`。
每次从新游标发问量到拿到第 12 类整页，含读盘、取属性、筛选、排序和回填。计时外逐项核对原名、次序、偏移、末条长度、状态和 Information。
每组预热一次，取后五次中位数。奇数对先旧后新，偶数对先新后旧。下表单位微秒，耗时变化按各版八轮中位数算。

| 条件 | 命中 | 中位耗时 | 变化 | 新版更快 | 旧版各轮 | 新版各轮 |
|---|---:|---:|---:|---:|---|---|
| `*` | 4098 | 12565 → 12637.5 | +0.6% | 4/8 | 12618、12512、14223、12218、13290、12239、12333、12771 | 12385、12565、13923、12467、12797、12451、13470、12710 |
| `项目-VOLUME-0000-snapshot.txt` | 1 | 1918 → 1905.5 | -0.7% | 3/8 | 1930、1911、1937、1939、1871、1890、1882、1925 | 1880、1919、1942、1867、1983、1892、2094、1873 |
| `*.txt` | 512 | 2770.5 → 2849 | +2.8% | 3/8 | 2699、2765、2776、3021、3033、2788、2741、2747 | 2684、3020、2802、2739、3318、2663、3181、2896 |
| `*snapshot*` | 4096 | 16044.5 → 14566.5 | -9.2% | 8/8 | 15759、16483、16163、17897、17124、15747、15877、15926 | 14601、14415、14933、14896、14268、13219、14886、14532 |
| `*volume*shot*.dat` | 3584 | 14815.5 → 12982.5 | -12.4% | 8/8 | 15607、14960、14671、15839、15119、14071、14330、14137 | 12574、12721、13989、13244、12623、13577、13651、12394 |
| `项目-Volume-0*.dat` | 875 | 4227 → 4113 | -2.7% | 4/8 | 4255、4271、4305、4282、4113、3883、4086、4199 | 4033、4533、4114、4051、3926、4345、4112、4353 |
| `<.txt` | 512 | 2849 → 2828 | -0.7% | 3/8 | 3366、2738、2696、2895、2985、2910、2688、2803 | 2685、3220、2862、2787、2697、3301、2794、3331 |
| `*->>>>-snapshot.txt` | 512 | 3160.5 → 3104 | -1.8% | 4/8 | 3561、2959、2973、3196、3381、3005、3125、3256 | 3067、3145、3024、3382、2896、2913、3207、3141 |
| `<.dat` | 3584 | 11095.5 → 11247.5 | +1.4% | 2/8 | 11574、10796、11049、11098、11364、11093、10858、11712 | 10633、11337、11158、11652、11666、11623、10986、10735 |
| `*->>>>-snapshot.dat` | 3584 | 13523 → 12144.5 | -10.2% | 7/8 | 13174、13085、12867、14972、14038、12862、13872、14419 | 12145、13227、12292、12157、12144、12065、11999、12108 |
| `*"*` | 4098 | 14981.5 → 13690 | -8.6% | 7/8 | 14043、15409、14915、16094、14650、15086、14744、15048 | 14316、13673、13707、13774、13539、13122、14067、13518 |

第一批搜单个词少 9.2%，普通扩展名多 2.8%。为核对波动，同两份程序、同一目录再跑一批。

| 条件 | 命中 | 中位耗时 | 变化 | 新版更快 | 旧版各轮 | 新版各轮 |
|---|---:|---:|---:|---:|---|---|
| `*` | 4098 | 12513.5 → 12207 | -2.4% | 5/8 | 12645、12382、12904、13190、12964、12119、12038、12357 | 13246、12414、12107、12325、12148、12210、11707、12204 |
| `项目-VOLUME-0000-snapshot.txt` | 1 | 1884.5 → 1883 | -0.1% | 5/8 | 1899、1882、1871、1981、1859、1887、1948、1868 | 1938、1870、1878、1912、1856、1841、1888、1919 |
| `*.txt` | 512 | 2800.5 → 2823.5 | +0.8% | 4/8 | 2906、2749、2816、2830、2687、2841、2785、2704 | 2905、2709、2964、2847、2681、2800、2935、2734 |
| `*snapshot*` | 4096 | 15873.5 → 13734 | -13.5% | 8/8 | 15774、15990、16871、16995、15897、15850、15407、15600 | 15120、14158、13712、13586、13718、14065、13750、13709 |
| `*volume*shot*.dat` | 3584 | 14365.5 → 12705 | -11.6% | 8/8 | 14835、14312、14558、15610、14299、14180、14419、13967 | 12921、12946、13136、12173、12218、12123、12898、12512 |
| `项目-Volume-0*.dat` | 875 | 4197 → 3893.5 | -7.2% | 8/8 | 4191、4180、4460、4424、4203、3900、4175、4203 | 4160、3926、3888、3899、3806、3797、3843、3983 |
| `<.txt` | 512 | 2855.5 → 2788 | -2.4% | 5/8 | 2822、2698、3299、3536、2699、2899、2889、2664 | 2913、2777、2799、2705、2667、2849、2719、2857 |
| `*->>>>-snapshot.txt` | 512 | 3157.5 → 2918.5 | -7.6% | 7/8 | 3337、3092、3617、3234、3223、3047、2946、2920 | 2869、3026、2925、2915、3003、2910、2832、2922 |
| `<.dat` | 3584 | 11163.5 → 10655 | -4.6% | 7/8 | 11225、11346、11573、12576、11102、11020、10911、10191 | 10928、10551、10986、10759、10242、10933、10346、10551 |
| `*->>>>-snapshot.dat` | 3584 | 12948.5 → 11916 | -8.0% | 8/8 | 13541、12987、13141、14608、12525、12813、12910、12028 | 11704、12025、11882、12189、11876、12661、11950、11308 |
| `*"*` | 4098 | 14435 → 13155.5 | -8.9% | 8/8 | 14436、14686、14248、15598、13958、14434、14618、14374 | 13143、13482、12782、14554、12877、13100、13168、13367 |

两批各 8 对 × 2 版 × 11 个条件 × 6 遍，逐项核对失败 0/2112。搜一个词和两个词各 16 对都快。两个词加扩展名两批都达到一成，搜一个词第一批没到一成。原有的 `*->>>>-snapshot.dat` 各少 10.2%、8.0%。
全列两批方向不同，普通 `*.txt` 两批中位时间多了 2.8%、0.8%，看不出这类简单查询有收益。没有量 Windows 程序、界面刷新或多线程并发。

## 正确性

- [宿主测试](../../base/crates/host/src/files.rs) `listing_filters_every_source_before_returning` 在改动前先跑过。普通目录含四个文件、挂载点和两个点名，打开符号链接本身只含两个点名。以全列再按 UTF-16 筛选为对照，逐项比较八个条件，含中文、表情、点名和未命中。
- [分页测试](../../base/crates/nt/src/listing/tests/raw.rs) `filtered_pages_agree_with_reading_everything` 用两份游标比整页，查 B 开头的三个步骤分别是取首项、第二项放不下、重试，再查到头，随后原条件重来、换条件和查不到。续查不重读。
- [目录题](../../tools/nt-answers/q_listdir.h)借用 [single.c](../../tools/nt-answers/single.c) 的函数指针。第一次把本机查询限为这一组，aarch64 报「底座：程序在 0x0 读或执行 0x0 时出错，底座处理不了」，退出 SIGSEGV。末尾 `ld_quota` 还要建、开管道，原先靠较早的管道题留下入口。现由目录题自己取得 NtCreateNamedPipeFile、NtOpenFile，并在[查询题](../../base/crates/host/tests/questions/main.rs)中排在管道前。题目和标准答案没改。
- 两种架构的本机 C 题只跑目录这一组。测试临时把 `queries_answer_like_real_windows` 的循环限为 `[LISTING]`，导致 aarch64 临时编译报 INFO_CALLS 未使用。卷探测限于工作目录。改后各通过一次，对照仓库里的 Windows 答卷，含 NtQueryDirectoryFile 的 15 行及 NtQueryInformationFile 的 7 行。完整查询留待沙盒外。

宿主单测设置 KEAINIE_BASE_TEST_PLAIN=1 和 KEAINIE_BASE_TEST_LOCAL_VOLUME=1。每种架构依次是 NT 文件和目录、宿主目录。忽略的两项是单量排序、转码的手动计时。

~~~text
test result: ok. 44 passed; 0 failed; 2 ignored; 0 measured; 1067 filtered out; finished in 0.32s
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 980 filtered out; finished in 0.02s
test result: ok. 44 passed; 0 failed; 2 ignored; 0 measured; 1067 filtered out; finished in 0.54s
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 1091 filtered out; finished in 0.01s
~~~

另将 `single_questions_through_the_real_entry` 的循环临时限为 INFO_CALLS 的第一项，设 KEAINIE_BASE_NTDLL 指向工作树 rt 里 x86_64 的 ntdll.dll，以 MinGW 编出的 64 位单题 DLL 经该入口执行。输出如下，临时选题和卷探测已还原。

~~~text
test single_questions_through_the_real_entry ... 单题 NtQueryDirectoryFile：全对
ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 18 filtered out; finished in 2.86s
~~~

## 沙盒外复测

在有 MinGW 和配套 rt 的工作树根运行。下段用原卷探测，先验两架构目录和文件单测，再用本机编译的题核对包括目录在内的查询，最后跑直接计时和两种位数的 FindFirstFileExW。完整 Windows 启动要枚举目录外的字体，留给沙盒外。
要复测两版，在基线树用本轮的 listing_masks.rs，把 `ask_filtered` 换回 `ask`，分别编好两版。只准备一次目录，保持同一 KEAINIE_HOME，按上面次序交替运行。

~~~bash
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_TEST_LOCAL_VOLUME
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/list-once.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp" KEAINIE_BASE_TEST_PLAIN=1
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
cd base
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo test --offline --locked -j 3 -p base-nt --target "$target" --lib -- --test-threads=1 listing:: file::tests::
  cargo test --offline --locked -j 3 -p base-host --target "$target" --lib -- --test-threads=1 \
    listing_filters_every_source_before_returning listing_hands_back_only_the_names_kept listings_see_the_records \
    the_drive_root_lists_no_dots a_folder_hung_under_a_drive_is_found_there_and_cannot_be_written \
    a_folder_knows_when_an_exact_name_is_surely_missing names_match_ignoring_case case_insensitive_folders_are_known
  cargo test --offline --locked -j 3 -p base-host --target "$target" --test questions -- queries_answer_like_real_windows --exact --test-threads=1
done
cargo build --offline --locked -j 3 --release --target x86_64-apple-darwin -p base-host --example listing_masks
bench="$CARGO_TARGET_DIR/x86_64-apple-darwin/release/examples/listing_masks"
"$bench" prepare
"$bench"
)
bash tools/base-bench/find.sh
)
~~~

收尾时删掉测试临时目录后，Git 和 Python 仍带着旧 TMPDIR，报 `couldn't get path of DARWIN_USER_TEMP_DIR; using /tmp instead`。只读核对通过，未检查目录外的临时文件。将 TMPDIR 指回工作树的 target-cx 后再查。
