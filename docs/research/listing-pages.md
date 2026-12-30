# 大目录分批返回（B173）

8192 项排好序后继续查名字，每项中位耗时从 146.89 降到 29.84 纳秒。读完最后一页，游标保留的目录项和名字容量从 917504 字节降到 0。
实盘读 4096 个文件并返回全部名字，14.318 → 13.873 毫秒。七对里六对更快，一对慢 1.641 毫秒。不能据此推算软件启动时间。

## 假设和停线

[上次](listing-masks.md)改的是筛选。按 [q_listdir.h](../../tools/nt-answers/q_listdir.h) 的 c63_chain 和 c63_next_short，
续查只要拼好本页能交的那些项，放不下的下次再写。旧版先给名字和单条记录分配临时空间，再追加到整页。
一页装不下时，连下一页头一条也提前写了一次。猜想分配次数随目录项数增长，是续查的一笔开销。
开测前定的门槛是分页至少快一成，实盘全列不慢过一成，已知答案和分页边界不变。

## 一页怎样填写

- 依据微软 NtQueryDirectoryFile、FILE_NAMES_INFORMATION 和 [第四十一批题](../../tools/nt-answers/q_listdir.h)，
  先按固定部分和 UTF-16 名字长度算本页大小。下一条开头对齐到 8 字节，最后一条不补。只按实际返回量分配，没用调用方给的上限预留。
- 直接填入这一页。首条名字放不下时只交出放得下的前缀，名字长度仍是全长，游标不动。第二条起放不下的留在队首。
  奇数字节仍取和旧版相同的前缀，[补题](questions-for-windows.md#self-d-028b173)等真 Windows，没改这条规则。
- 据 end、replace_restart，重查时仍从头读、重新排序。已交出的名字随页释放，交完最后一页就放掉队列，保留筛选条件和是否问过。
  没改筛选、排序、查盘和宿主写回。

第 12 类 8192 个名字 item0000 到 item8191，每页 4096 字节。按实际容器容量乘元素大小相加。
改前测试打印「第一页后 917504 字节，读完后 917504 字节」，首轮改后「第一页后 915456 字节，读完后 0 字节」。
旧版在返回 NO_MORE_FILES 后读数。新版还核对了交出最后一页、尚未再问时的读数。
只计目录项数组和名字，不含筛选条件、返回页、分配器开销和排序临时空间。尚有未读项时，数组本身仍占原容量。

## 怎么量

2026-12-28，同一台 Apple 芯片 Mac，底座 085adc2a 和本次改动。x86_64-apple-darwin release，单线程、无窗口。
未采集芯片型号、系统版本或其他程序的负载。两版用同一份基准，改动前留存旧版程序，确认重编后的两个程序都和旧版不同。
每对各跑一遍，奇数对先旧后新，偶数对反过来。表中每行取七次中位数，最后两列按配对顺序列出。

[内存分页](../../base/crates/nt/examples/listing_pages.rs)先取一条，让读目录、筛选和排序都在表外完成。
再取 8192 项，含分配和释放返回页、判断到尾、释放游标。每轮核对状态和字节数。每次预热一轮，取后十一轮中位数。
前两行每页 4096 字节，第三行每次一项。单位为纳秒每项。

[实盘](../../base/crates/host/examples/listing_masks.rs)沿用上次的 4096 个空文件，计入读目录、筛选、查属性、排序和拼好第 12 类答案，
到返回为止。逐项比名字、偏移和末尾长度，核对和游标析构都在表外。每次预热一轮，取后五轮中位数。单位为微秒每次全查。
未经过 FindFirstFileEx、应用界面或跨进程通知。

| 信息类和每页项数 | 中位数（纳秒） | 耗时变化 | 旧版各轮 | 新版各轮 |
|---|---:|---:|---|---|
| `12 73` | 146.89 → 29.84 | -79.7% | 149.56、146.89、147.82、143.66、144.13、145.67、147.25 | 30.43、29.84、29.85、30.54、29.54、28.83、29.18 |
| `63 25` | 176.12 → 38.87 | -77.9% | 176.12、184.50、174.27、177.43、175.61、170.66、177.46 | 38.54、38.55、38.87、39.18、38.81、39.11、38.96 |
| `63 1` | 177.16 → 67.59 | -61.8% | 177.16、180.52、177.61、175.28、173.21、175.52、178.67 | 67.59、67.01、67.68、68.74、67.80、67.15、65.96 |

| 实盘条件和项数 | 中位数（微秒） | 耗时变化 | 旧版各轮 | 新版各轮 |
|---|---:|---:|---|---|
| `* 4098` | 14318 → 13873 | -3.1% | 15112、14594、16773、13788、13783、14318、13774 | 14192、14121、13873、15429、13460、13101、13428 |
| `项目-VOLUME-0000-snapshot.txt 1` | 2845 → 2831 | -0.5% | 2961、2845、2970、2833、2884、2808、2786 | 2911、2835、2878、2831、2827、2766、2814 |
| `*.txt 512` | 3828 → 3720 | -2.8% | 3938、3862、3946、3805、3828、3721、3691 | 3788、3759、4054、3702、3710、3720、3692 |
| `项目-Volume-0*.dat 875` | 5489 → 5244 | -4.5% | 5323、5623、5900、5489、5543、5271、5319 | 5633、5477、5507、5244、5221、5188、5180 |
| `<.txt 512` | 5580 → 5593 | +0.2% | 5580、5826、5760、5518、5564、5637、5528 | 5676、5685、5679、5510、5509、5593、5550 |
| `*->>>>-snapshot.txt 512` | 8281 → 8307 | +0.3% | 8006、8464、8356、8118、8639、7991、8281 | 8307、8479、8496、8087、8178、8053、8544 |

## 续接复测

复查时工作树改动和旧进度消失，HEAD 仍是 085adc2a。从本地 Git 对象恢复后，核对了 listing.rs（f186d7b3）、
基准（d495872c）和补题（b6a98066）。重跑底座编译、格式、双架构全目标 Clippy 和相关测试，每种架构四组均为
`33 passed`、`7 passed`、`1 passed`、`3 passed`，均为 `0 failed`。两边都输出「第一页后 915456 字节，读完后 0 字节」。

从 085adc2a 单独取出 base，复制同一份 listing_pages.rs，用两个构建目录各编一次 x86_64 release。
只复量内存分页，单位为纳秒每项。四次按运行次序列出，不计入上表。

| 信息类和每页项数 | 旧 | 新 | 新 | 旧 |
|---|---:|---:|---:|---:|
| `12 73` | 143.36 | 30.26 | 29.53 | 145.62 |
| `63 25` | 169.85 | 38.54 | 38.21 | 181.68 |
| `63 1` | 172.66 | 69.29 | 66.35 | 179.63 |

listpage.c 两种位数重新编译通过。实盘、临时逐字节对照和 rt 小题沿用中断前的记录。

## 初版记录

旧版单跑，续查三行依次 148.38、175.59、176.63 纳秒，实盘六行依次 14742、2759、3804、5490、5812、8282 微秒。
随后第一次交替七对，数字如下。Clippy 提示用 as_chunks_mut，把完整的两个字节和尾端分开，改后重新量了上表，没混算两版。

| 信息类和每页项数 | 中位数（纳秒） | 耗时变化 | 旧版各轮 | 新版各轮 |
|---|---:|---:|---|---|
| `12 73` | 147.98 → 30.44 | -79.4% | 150.52、146.88、150.46、147.98、147.03、146.83、162.56 | 30.71、32.16、30.44、30.39、31.07、30.31、29.86 |
| `63 25` | 178.56 → 39.23 | -78.0% | 179.76、178.56、179.61、174.50、176.22、176.93、187.96 | 40.61、40.98、38.92、39.23、39.44、39.14、38.87 |
| `63 1` | 177.21 → 68.23 | -61.5% | 176.22、175.64、178.87、175.90、177.90、177.21、195.67 | 67.92、71.56、68.23、68.58、67.91、68.43、68.23 |

| 实盘条件和项数 | 中位数（微秒） | 耗时变化 | 旧版各轮 | 新版各轮 |
|---|---:|---:|---|---|
| `* 4098` | 15691 → 15665 | -0.2% | 15363、15345、16276、15833、16436、15691、15559 | 15196、16686、15441、16657、16742、15665、14978 |
| `项目-VOLUME-0000-snapshot.txt 1` | 2952 → 2963 | +0.4% | 2893、2963、2952、3086、3257、2865、2940 | 2978、2881、2963、2992、2970、2944、2917 |
| `*.txt 512` | 4085 → 4125 | +1.0% | 4085、4016、3853、4380、4187、4024、4169 | 4041、3905、4125、3974、4191、4167、4263 |
| `项目-Volume-0*.dat 875` | 5873 → 5719 | -2.6% | 5873、5886、5763、5910、8430、5690、5724 | 5733、5705、5719、5933、6079、5677、5475 |
| `<.txt 512` | 6064 → 5912 | -2.5% | 5971、6859、5983、6093、7432、6018、6064 | 6001、5757、5765、6050、6339、5912、5893 |
| `*->>>>-snapshot.txt 512` | 8972 → 8817 | -1.7% | 8983、8504、8702、9489、8972、8986、8808 | 9336、8757、8338、8817、9927、8891、8342 |

## 对照和余项

- 据 q_listdir.h 的 c63_chain、c63_next_short，对 13 类逐字节移动页尾，核对含中文和代理对的名字、偏移、填充、状态、长度和下次从哪条开始。
  另测 64 页读完立即释放和重查。改前新增测试中只有释放失败，改后两架构目录和文件单测各 33 项、宿主筛选各 7 项、真机答卷对照各 1 项、链接入口各 3 项通过。
- 另用临时程序把旧版 listing.rs 和新版一起编入 aarch64 调试程序。13 类加无效的第 4 类，长度 0～800，每种各问单条和多条。
  每个游标问 9 次，交替换类、续查、重查、换条件，8 个名字含点、双点、大小写、中文和表情。输出 `201852 次调用逐字节一致`，包括状态和 Information。
- 用 rt 跑 `probe.c` 的 `only NtQueryDirectoryFile`，按同位数 windows-2025.tsv 逐行比 NtQueryDirectoryFile，两种位数各 15/15。
  32 位编旧 probe.c 时 q_vmx2.h、q_token2.h 有常量溢出和指针宽度警告，那两组没跑。
  fclasses 的 FL/list_ 两份各 166/166。整卷其他类仍报 NtQueryInformationFile、NtSetInformationFile 部分用法和 NtSetVolumeInformationFile 未实现。
  以下三列是题、得分、下限。

```text
fclasses.c          452 452
fclasses.c          455 455
two-files/random.c  319 319
```

- 补题用 MinGW-w64 的 -Wall -Wextra -Werror 编过，两种位数各 16 行且相同。以下只作底座对照，info 是十六进制。还没在真 Windows 上问。

```text
ListPage/12_17_0	80000005 info=11 touched=17 step=0 name=6 first=1 lo=1 hi=0
ListPage/12_17_1	00000000 info=2a touched=42 step=24 name=6 first=1 lo=1 hi=1
ListPage/12_18_0	00000000 info=12 touched=18 step=0 name=6 first=1 lo=1 hi=1
ListPage/12_18_1	00000000 info=12 touched=18 step=0 name=6 first=2 lo=1 hi=1
ListPage/12_41_0	00000000 info=12 touched=18 step=0 name=6 first=1 lo=1 hi=1
ListPage/12_41_1	00000000 info=12 touched=18 step=0 name=6 first=2 lo=1 hi=1
ListPage/12_42_0	00000000 info=2a touched=42 step=24 name=6 first=1 lo=1 hi=1
ListPage/12_42_1	80000006 info=0 touched=0 step=2779096485 name=2779096485 first=0 lo=0 hi=0
ListPage/63_119_0	80000005 info=77 touched=119 step=0 name=6 first=1 lo=1 hi=0
ListPage/63_119_1	00000000 info=f0 touched=240 step=120 name=6 first=1 lo=1 hi=1
ListPage/63_120_0	00000000 info=78 touched=120 step=0 name=6 first=1 lo=1 hi=1
ListPage/63_120_1	00000000 info=78 touched=120 step=0 name=6 first=2 lo=1 hi=1
ListPage/63_239_0	00000000 info=78 touched=120 step=0 name=6 first=1 lo=1 hi=1
ListPage/63_239_1	00000000 info=78 touched=120 step=0 name=6 first=2 lo=1 hi=1
ListPage/63_240_0	00000000 info=f0 touched=240 step=120 name=6 first=1 lo=1 hi=1
ListPage/63_240_1	80000006 info=0 touched=0 step=2779096485 name=2779096485 first=0 lo=0 hi=0
```

日志报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。跨进程通知留到沙盒外。
后续先复测 watched.c，再量真实程序用 FindFirstFileEx 分批列目录的开销。这里没跑图形界面，也没量整进程峰值。

## 从仓库根复测

需要本机已有两种架构的 Rust 工具链、rt 和 night-tools。实测基线为 085adc2a。合并后用同一份底座，只把基线的 listing.rs 换回当时的文件。
在空的 target-cx 里重建两版，分开存构建产物。每次只删本轮临时目录。小题脚本另报细账目录。

```sh
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p target-cx
work=$(mktemp -d "$PWD/target-cx/pages.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$work/baseline"
git archive HEAD base | tar -xf - -C "$work/baseline"
git cat-file blob 92d5590eb1d6b6a347eddd08c994c5b9c2f8050e > "$work/baseline/base/crates/nt/src/listing.rs"
cp base/crates/nt/examples/listing_pages.rs "$work/baseline/base/crates/nt/examples/"
for v in old new; do
    src=base
    if [ "$v" = old ]; then src="$work/baseline/base"; fi
    export CARGO_TARGET_DIR="$work/build-$v"
    (cd "$src" && cargo build --offline --release -j 3 --target x86_64-apple-darwin \
        -p base-nt --example listing_pages -p base-host --example listing_masks)
    for ex in listing_pages listing_masks; do
        cp "$CARGO_TARGET_DIR/x86_64-apple-darwin/release/examples/$ex" "$work/$ex-$v"
    done
done
"$work/listing_masks-old" prepare
for i in 1 2 3 4 5 6 7; do
    order="old new"
    if ((i%2==0)); then order="new old"; fi
    for v in $order; do
        echo "$i $v"
        "$work/listing_pages-$v"
        "$work/listing_masks-$v"
    done
done
export CARGO_TARGET_DIR="$PWD/target-cx"
(cd base && cargo test --offline -j 3 --target x86_64-apple-darwin -p base-nt --lib listing::tests:: -- --nocapture --test-threads=1)
bash night-tools/small.sh fclasses.c two-files/random.c two-files/watched.c
)
```
