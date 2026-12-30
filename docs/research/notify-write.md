# 监看目录里原文件的写入（B141㉑）

2026-12-28。Windows Server 2025 [Window/watch_write、watch_write_names_only、watch_write_size_only、watch_write_tree](../../tools/nt-answers/window/windows-2025.tsv)
分别给出修改、无通知、修改、先修改后删除。属性看同卷的 watch_attributes_tree，建立与访问时间看 [watchtime 答卷](../../tools/nt-answers/firefox/watchtime.windows.txt)。
[上次](notify-renames.md)量了改名配对。这次看普通写入进了底座以后，一次要查几遍名字。

## 保留原名

[Watcher::unpaired](../../base/crates/nt/src/notify.rs) 原来查到名字后要从有序表里取走，处理完再复制 UTF-16 名字插回去。
现在只要这条记录的来历已确定、记下的文件号和当前文件号相同、没有改名、名单没超限，就查一次，原位更新。仍清理同名的离开记录和匹配的创建记号。
原位更新和重新插入都用 Known::update 比较原件的变化。先比较原来的大小、时间和属性再记下这次的状态。即使程序只听名字，也要记下这次看到了什么。
换号、来历不明或改名时，仍需判断是否换了文件、带着子目录搬过家或只在原地清空重写。

[回放](../../base/crates/nt/src/notify/tests/watched.rs)有三道新题。连续写八次，每次把同一笔再交一遍，核对四种筛选和重报。
另两题分别在 50000 项直接写回，以及搬家后补列一项再写回。这个上限是底座内部的记账规则。
正好满时改原件不挤掉别的名字，再添新名才清表。补列后暂时超限，原先删掉一项后仍有 50000 项，插回时就从头记。
优化中途漏了后者，aarch64 回放答 `11 passed; 1 failed`，留下 50001 项，原版只留 1 项。超限改回旧路径后两者一致。

另在临时程序里把原版和定稿接到同一组输入。九种筛选 × 128 种标志组合 × 十种现状 × 四种起始记录，每个架构 46080 组。
依次交一次事件、同一件重报、原号写入、原号删除。每步比有无通知、是否要再核对、返回状态和通知字节，两个架构均一致。
其中包含为了碰到边界拼出的标志组合，只检查两版是否相同。另用现有随机回放从种子 1 跑到 16000，按通知还原的名单与模拟盘面相符。

## 同机交替

基线 895064092，原版和定稿使用同一份[基准](../../base/crates/nt/examples/notify_cost.rs)。每种架构的发布版各预热一次，奇数轮先旧，偶数轮先新。
单线程，每格每轮 32 份名单，每份 1024 次操作。写入是 1024 个已列名的文件各写一次，续写是 128 个文件各写八次，每次改写入时间，长度不变。
改名一对算一件，交错时先送全部旧名再倒序送新名，分批时在两组中间断开。
从交出事件量到取回通知。建名单和核对结果在计时外，逐批核对状态和完整字节，包括动作、名字、次序、偏移、补零。
下表为十轮中位数，每件纳秒。末列分别列出各架构十对中新版更快的对数。

| 每批件数 | 操作 | x86_64 前 → 后 | 变化 | aarch64 前 → 后 | 变化 | 更快（x86_64、aarch64） |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 新建 | 530.75 → 528.40 | -0.44% | 433.00 → 421.90 | -2.56% | 8、8 |
| 1 | 写入 | 556.20 → 254.40 | -54.26% | 421.30 → 194.65 | -53.80% | 10、10 |
| 1 | 续写 | 513.05 → 222.10 | -56.71% | 373.20 → 165.85 | -55.56% | 10、10 |
| 1 | 删除 | 276.55 → 281.15 | +1.66% | 192.15 → 189.10 | -1.59% | 3、7 |
| 1 | 改名 | 1849.05 → 1878.15 | +1.57% | 1129.45 → 1127.90 | -0.14% | 1、4 |
| 1 | 分批 | 2887.85 → 2907.90 | +0.69% | 1684.40 → 1702.85 | +1.10% | 4、2 |
| 128 | 新建 | 447.70 → 444.25 | -0.77% | 365.95 → 359.05 | -1.89% | 8、7 |
| 128 | 写入 | 509.75 → 220.00 | -56.84% | 397.45 → 177.60 | -55.32% | 10、10 |
| 128 | 续写 | 464.45 → 178.75 | -61.51% | 347.50 → 138.90 | -60.03% | 10、10 |
| 128 | 删除 | 229.65 → 230.25 | +0.26% | 158.40 → 158.40 | 0.00% | 4、5 |
| 128 | 改名 | 1522.25 → 1525.70 | +0.23% | 933.30 → 928.40 | -0.53% | 4、4 |
| 128 | 交错 | 1519.05 → 1518.60 | -0.03% | 937.60 → 937.40 | -0.02% | 6、5 |
| 128 | 分批 | 2251.20 → 2244.20 | -0.31% | 1423.30 → 1421.40 | -0.13% | 8、4 |

每批 128 件续写的原数，按配对轮次列出。

| 架构和版本 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| x86_64 前 | 463.5 | 464.0 | 464.7 | 463.1 | 465.0 | 464.4 | 463.4 | 498.6 | 469.7 | 464.5 |
| x86_64 后 | 177.8 | 178.8 | 178.9 | 177.9 | 170.8 | 178.3 | 185.3 | 179.0 | 180.2 | 178.7 |
| aarch64 前 | 352.3 | 347.5 | 347.4 | 352.5 | 347.5 | 347.9 | 349.1 | 346.5 | 333.4 | 338.5 |
| aarch64 后 | 139.2 | 138.8 | 138.9 | 138.6 | 139.4 | 144.2 | 143.2 | 137.5 | 138.9 | 138.3 |

两种架构、两种批量下，写入和续写各十对都更快。其余项目变化在 −2.56% 到 +1.66% 之间。
其中 x86_64 单件改名十对里九对较慢，中位多 1.57%。同两份程序另跑十对，1831.70 → 1821.60 纳秒，七对更快。
aarch64 单件改名第二批 1097.45 → 1117.55 纳秒，八对较慢。前后方向都不稳定，不能断定改名快慢。
第二批每批 128 件续写，x86_64 459.00 → 176.05 纳秒（少 61.64%），aarch64 337.90 → 136.35 纳秒（少 59.65%）。
写入、续写各档仍是十对都快。没有测进程峰值、查盘、系统投递、跨进程或实际软件的刷新时间。
B141① 中 FSEvents 的积压问题仍在。

## 沙盒外复测

在能收 FSEvents、有配套 rt、night-tools、两套 MinGW 和 timeout 的 Mac 验收副本根运行。
核对实际文件夹的写入、时间、刷盘、删后再写和子目录，再看两种位数的 [watched.c](../../tools/nt-answers/two-files/watched.c) 各得 27 行。
如要对照本轮原数，在 895064092 的另一份源码放入同版 notify_cost.rs，分别编好后按上面次序交替运行 release/examples/notify_cost。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_TEST_LOCAL_VOLUME
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/watch-write.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME"
(
    cd base
    for arch in x86_64 aarch64; do
        args=(--offline --locked -j 3 --target "$arch-apple-darwin")
        cargo run "${args[@]}" --release -p base-nt --example notify_cost
        cargo test "${args[@]}" -p base-nt --lib notify:: -- --test-threads=1
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 \
            watch::tests::a_real_folder_tells_what_changed \
            watch::tests::a_real_folder_tells_which_time_was_set \
            watch::tests::a_flush_tells_what_was_written \
            watch::tests::a_file_deleted_and_written_again_is_told_every_time \
            watch::tests::an_early_number_does_not_hide_a_subfolder_delete
    done
)
bash night-tools/small.sh two-files/watched.c
~~~
