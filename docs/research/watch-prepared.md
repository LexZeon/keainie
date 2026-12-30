# 先建几份临时稿再存盘的目录通知（B141①）

[Server 2025 的目录题](../../tools/nt-answers/window/windows-2025.tsv)给了新建、覆盖、两次请求间动作的顺序。
[单稿覆盖](../../tools/nt-answers/two-files/watched.windows-2025.txt)还把临时稿的写入单列出来。

~~~text
Window/watch_create	ok=1 1:a.txt
Window/watch_between	00000103 wait=0 io=00000000 next_offset=28 1:two.txt 1:three 2:two.txt
Window/watch_replace	ok=1 2:b.txt 4:full.txt 5:b.txt
WD/save_over	5x 1:doc.tmp 3:doc.tmp 2:doc 4:doc.tmp 5:doc
~~~

按微软 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION 和 Window/watch_write_names_only，单层只听文件名时，新增是 1，删除是 2，改名前后是 4、5。
这次只核对成功操作的先后。反序存盘时一次取回多少条、写不下后还留下哪些消息，等[预建两稿真机题](questions-for-windows.md#self-d-118b141①)，没有改分批规则。

## 先有乙，先用甲

从 5e4a52b08 开始。[上一轮](watch-rotate.md)用临时稿建成时间排除一种错序。如果建完乙、甲才用甲覆盖正文，再用乙覆盖索引，
第二稿乙早在第一次覆盖前就已存在。不能在第一次覆盖后才补乙的新增，也不能从改名次序倒推创建次序。原来整组等系统事件。

- [新建](../../base/crates/host/src/files.rs)只在有单层目录复查时记开始时刻。成功独占新建的普通文件若只有一个名字、卷有固定文件号，
  [宿主监看](../../base/crates/host/src/watch.rs)用 Apple fcntl 的 F_GETPATH 核对末段，再用 lstat 核对父目录的卷和文件号。
  对每份监看按顺序记临时名、文件号和此前已完成几次覆盖。新建与改名交叠时撤掉这一批。换目录、丢事件、放弃复查时一起丢弃。
- [NT 复查](../../base/crates/nt/src/notify.rs)先核对每次覆盖和整层最终名单。只有建稿和改名交错才另排新增。
  逐件核对记录，缺稿、重复文件号、同名旧稿还没改走、另有没对上的新建，都不补整组。已在名单里的同号稿不再补新增。
  其余按新建次序放在对应的两次改名之间，改名照成功的先后。沿用原有迟到消息核对和短缓冲重扫。
- 仅限同进程、单层只听名字、名单完整且有递增号的小目录。仍限 1024 项、64 稿，另留最多 64 条新建记录。
  其他进程预建、父目录同时换位、跨复查才凑齐的稿、硬链接、系统消息缺号等仍可能迟报或错序。没有修改文件内容、改名或删除行为。

## 核对

[宿主题](../../base/crates/host/src/watch/tests/save.rs)用真目录、真 vnode，手工交起始记号，暂扣系统消息。
独占新建、写一字节、关闭，再另开句柄改名。第一轮按乙、甲建稿，先用甲覆盖 doc，再用乙覆盖 index。
第二轮按甲、丙建稿，丙、甲依次覆盖 doc。每轮从建第一稿计时，每 5 毫秒看一次，最多等 1500 毫秒。
两轮后一起放行 12 条原流消息，核对两件文件的内容和有无重复。aarch64 改前两轮都等到上限，放行后先报甲，下一次删除 doc 还排到了乙的新增前。

~~~text
预建 index 1541 毫秒 []
预建 doc 1521 毫秒 []
预建原流到 ["1:甲.tmp", "2:doc", "4:甲.tmp", "5:doc", "2:doc", "1:乙.tmp", "2:index", "4:乙.tmp", "5:index", "1:丙.tmp", "4:丙.tmp", "5:doc", "1:甲.tmp", "2:doc", "4:甲.tmp", "5:doc"]
~~~

另验先收到首件新增、余两件仍按建成次序补报。原来用 Mac 直接建两份临时稿的反例仍等系统消息。
[NT 题](../../base/crates/nt/src/notify/tests/save.rs)固定三次改名顺序，遍历各稿先建后改的 15 种次序、第一轮改名前先到的新增前缀，共 48 组。
九条原流消息在八个位置各分或不分，共 12288 组。另验缺记录、临时名复用和缓冲 0～175 字节。
最初回放没标明末稿仍在本目录，拆开两头后还有一项改名等待确认。照宿主 sort_out 补上末稿的 around 标记后通过。查不到末稿的情形未解决。

两架构调试版各五轮，放行前每批收齐八条。表中毫秒数包含新建、写、关闭、覆盖、等复查和取通知，不代表系统实际积压或应用刷新时间。

| 架构 | 先盖正文再盖索引（毫秒） | 中位 | 连盖两次正文（毫秒） | 中位 |
| --- | --- | ---: | --- | ---: |
| aarch64 | 662、706、765、752、741 | 741 | 710、737、715、725、713 | 715 |
| x86_64 | 564、684、683、762、710 | 684 | 679、753、703、767、720 | 720 |

~~~text
预建 index 662 毫秒 ["1:乙.tmp", "1:甲.tmp", "2:doc", "4:甲.tmp", "5:doc", "2:index", "4:乙.tmp", "5:index"]
预建 doc 710 毫秒 ["1:甲.tmp", "1:丙.tmp", "2:doc", "4:丙.tmp", "5:doc", "2:doc", "4:甲.tmp", "5:doc"]
预建原流到 []
~~~

代价也量了一遍。打开同目录单层监看，每轮新建 64 件，各写一个字节再关。首轮预热，后五轮各取单件平均，单位纳秒。
aarch64 基线只加宿主测试，暂时撤回本次实现再测。定稿两次的中位数分别高约 6% 和 19%。有监看时多了查路径、目录号和登记的开销。
没有单层复查的进程只查监看计数。未量大量不同目录同时监看。

~~~text
aarch64 原树  [80778, 83268, 86906, 84289, 82837] 中位 83268
aarch64 改后  [88462, 77821, 92807, 96761, 84830] 中位 88462
aarch64 复测  [92429, 89505, 102126, 103322, 99153] 中位 99153
x86_64 改后   [93990, 87284, 109998, 101117, 91335] 中位 93990
~~~

两架构各跑 NT 的 notify:: 91 项，宿主监看离线 21 项，打开和新建 9 项，均过。宿主选择 save、mark、handover、连续改名、迟到、目录句柄、旧消息和起始序号。
略过六项真流和三项计时，本题计时另跑。两种位数的补题均用 MinGW-w64 禁警告编过。

## 沙盒外复验

在有 rt、night-tools、timeout 和两套 MinGW-w64 的独立 APFS 工作树根执行。含真流预建两稿、扣住名字消息、反序覆盖，放行后新建 next，核对只报一次新增。
再比 watched.c 的 27 行底，按提示清理细账。真实 FSEvents、应用刷新、跨进程和客体未在本轮验证。Windows 分批另见上面的真机补问。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/prepared.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--offline --locked -j 3 --target "$arch-apple-darwin" --lib)
        cargo test "${args[@]}" -p base-nt -- --test-threads=1 --nocapture notify::
        cargo test "${args[@]}" -p base-host --no-run
        timeout 55 cargo test "${args[@]}" -p base-host -- --test-threads=1 --nocapture --include-ignored watch::tests::save::
    done
)
bash night-tools/small.sh two-files/watched.c
~~~
