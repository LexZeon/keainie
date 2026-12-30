# 目录改名通知的配对时间（B141㉑）

2026-12-28。真 Windows Server 2025 的 [Window/watch_rename、watch_case、watch_replace](../../tools/nt-answers/window/windows-2025.tsv)
分别答旧名 4、新名 5，只改大小写在前面再报 2，覆盖则先报原目标 2。
[WD/two_folders_renaming](../../tools/nt-answers/two-files/watched.windows-2025.txt) 两个文件夹各改 200 次，旧名、新名各 400 条，别的 0 条。
微软公开的 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION 和上次[普通批次的实测](notify-cost.md)是这次核对的起点。

## 少做了什么

[Watcher::saw](../../base/crates/nt/src/notify.rs) 仍按文件号配对。没有待配的旧名，也没有改名时走普通分支。
有改名时先借这一批，只有要把上批留下的一头排到前面，或同一个名字说了两遍、须合并建过和写过的标志时，才需要整批副本。
在一批 128 对不同名的基准里，省去复制 256 个事件及其 256 份名字。没有量进程峰值。

- 只有新名也走了才可能是对换后删除。遇到这种情况仍拿全部改名查反向的一对。
- 按事件下标记旧名是否配上。有旧名还在监看范围里才从后往前找每个文件的最后一件，普通写入也算。转回原次序再截到 4096 项。
- 只改大小写的判断仍把 UTF-16 解成字符再转大写，遇到不等就停。测试和原来整串转大写比 225 对，含一个字符变多个、代理对和残缺单元。
- [两夹改名回放](../../base/crates/nt/src/notify/tests/watched.rs)分别把 0、1、400 个旧名提前交，余下旧名和倒序新名一起交。每次逐对查名字、先后和有无积压。倒序是模拟 Mac 分批，真机答案只给三项计数。

## 同机对照

从 a987c13f4 和改后代码各编一份 release，用同一份[基准](../../base/crates/nt/examples/notify_cost.rs)。每版预热一回，单线程交替十对，奇数轮先旧，偶数轮先新。
每格每轮建 32 份名单，每份 1024 个文件。从交给底座一批事件到取回通知，每件耗时的十轮中位数，单位纳秒。改名一对算一件。
准备名单和逐字节比对都在计时外。每批核对状态、动作、顺序、名字、偏移和补零。
「交错」先报全部旧名，再倒序报新名。「分批」在中间断开，先确认没有通知可取、还在等下文。普通「改名」两头相邻。

| 每批件数 | 动作 | x86_64 前 → 后 | 变化 | 更快 | aarch64 前 → 后 | 变化 | 更快 |
|---:|---|---:|---:|---:|---:|---:|---:|
| 1 | 新建 | 538.95 → 530.35 | -1.60% | 9/10 | 405.30 → 404.15 | -0.28% | 6/10 |
| 1 | 写入 | 563.15 → 556.40 | -1.20% | 9/10 | 395.75 → 386.55 | -2.32% | 9/10 |
| 1 | 删除 | 287.95 → 277.70 | -3.56% | 9/10 | 186.00 → 177.85 | -4.38% | 10/10 |
| 1 | 改名 | 2777.80 → 1865.05 | -32.86% | 10/10 | 1569.50 → 1061.40 | -32.37% | 10/10 |
| 1 | 分批 | 3632.85 → 2911.45 | -19.86% | 10/10 | 2037.10 → 1595.95 | -21.66% | 10/10 |
| 128 | 新建 | 449.20 → 446.55 | -0.59% | 7/10 | 334.85 → 334.80 | -0.01% | 5/10 |
| 128 | 写入 | 506.20 → 506.00 | -0.04% | 7/10 | 366.30 → 363.55 | -0.75% | 7/10 |
| 128 | 删除 | 229.55 → 229.60 | +0.02% | 3/10 | 148.55 → 148.10 | -0.30% | 6/10 |
| 128 | 改名 | 2306.00 → 1551.75 | -32.71% | 10/10 | 1336.75 → 865.65 | -35.24% | 10/10 |
| 128 | 交错 | 2299.35 → 1532.05 | -33.37% | 10/10 | 1347.05 → 873.15 | -35.18% | 10/10 |
| 128 | 分批 | 2930.10 → 2277.90 | -22.26% | 10/10 | 1763.05 → 1346.65 | -23.62% | 10/10 |

第一版 x86_64 每批 128 件改名少 33.52%，普通新建、写入、删除的六格却多 2.12%～4.63%。
把配对拆成单独函数、核对完没有疑项也没有半对就跳过整理，再跑上表十对。普通事件最多多 0.02%，小差值不判快慢。
两架构各五组改名各十对都更快。基准从系统已经交出事件开始，没量查盘、FSEvents、实际软件的刷新延迟或跨进程。
B141① 的系统积压仍待复测。

每批 128 对、两头相邻的原始输出，按配对轮次列每对的纳秒数。

| 架构 | 版本 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| x86_64 | 改前 | 2309.9 | 2399.9 | 2302.1 | 2276.9 | 2283.0 | 2297.7 | 2329.2 | 2453.9 | 2408.7 | 2173.2 |
| x86_64 | 改后 | 1552.3 | 1545.0 | 1551.2 | 1588.0 | 1541.3 | 1532.1 | 1556.0 | 1570.8 | 1576.4 | 1467.0 |
| aarch64 | 改前 | 1339.1 | 1339.3 | 1349.9 | 1333.3 | 1331.4 | 1334.3 | 1328.9 | 1359.1 | 1334.4 | 1372.5 |
| aarch64 | 改后 | 863.7 | 869.7 | 866.9 | 868.6 | 855.4 | 860.8 | 867.6 | 869.6 | 860.9 | 864.4 |

## 沙盒外复测

在有配套 rt、night-tools、两种 MinGW 和 timeout 的 Mac 验收副本根目录运行。先复测基准和真目录的改名、分批、大小写，再跑原卷，核对 `two-files/watched.c` 得 27、底 27。
若要对照原版，在 a987c13f4 的另一份源码放入同一份 notify_cost.rs，分别编好，按上面的顺序交替运行两份 release/examples/notify_cost。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/rename-watch.XXXXXX")
trap 'rm -r "$work"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
    cd base
    for arch in x86_64 aarch64; do
        cargo run --offline -j 3 --release --target "$arch-apple-darwin" -p base-nt --example notify_cost
        cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-nt --lib notify:: -- --test-threads=1
        cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- --test-threads=1 \
            watch::tests::moves_are_told_at_once_and_in_pairs watch::tests::a_rename_told_in_two_halves_is_still_one \
            watch::tests::a_rename_in_steps_is_still_one watch::tests::a_change_of_case_is_a_rename
    done
)
bash night-tools/small.sh two-files/watched.c
~~~
