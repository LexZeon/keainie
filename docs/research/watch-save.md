# 存盘覆盖的目录通知（B141①）

据 [Server 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)，Window/watch_replace 给
`2:b.txt 4:full.txt 5:b.txt`。旧稿先消失，再报临时名和正名这一对。
[WD/save_over](../../tools/nt-answers/two-files/watched.windows-2025.txt) 从建临时稿起问，前面还有
`1:doc.tmp 3:doc.tmp`。只听名字时取 1，按 Window/watch_write_names_only 不报写入。watch_between 允许两次取通知之间积累多条。
这些题约束交给程序的动作。下面的时间是 Mac 上的测量。

## 哪次能先报

[上一轮](watch-chain.md)能先报连续改名。临时稿改名盖到已有文件时，名单上少了一个名字，另一个名字换了文件号。
只凭这点看不出是改名，还是删掉两个名字又建了一个硬链接。原来即便本进程刚改完，也只能等 FSEvents。

- [宿主改名](../../base/crates/host/src/files.rs)沿用 Apple renameatx_np(2)、fstat(2) 对应的目录句柄。只在成功盖到另一个普通文件上、两头各一个名字、原件所在目录和目标目录同号同卷时，记下两端的末段名、文件号。先释放共享占用、名字锁和文件表，再交给[监看](../../base/crates/host/src/watch.rs)。没有挂 vnode 复查的监看时不为此计时或查目录。
- 只给改名前已开始的监看留一份记录。沿用 DISPATCH_VNODE_WRITE 的复查队列、250 毫秒等待和 1024 项上限。正常先听到改名就撤掉。只听到临时稿建成，去看时已经改名，这一个疑点留给复查。等起始记号、换流、搬家、有其他疑点或缺另一半改名时，仍等系统说。
- [NT 名单](../../base/crates/nt/src/notify.rs)要能确认旧稿原来就在目标名上。临时稿原来在名单上就核对文件号，不在则要同卷 APFS 起始记号之后的新号。再从原目录独立列一遍，临时名已消失，目标号换成了临时稿的号，其他名字和号全对上，才按原有改名规则交付。只听目录、还听内容、递归监看都不走这里。
- 已报的两头仍按号和名字核对迟到的原流。通知缓冲不足就按 Window/watch_room_1 交 NOTIFY_ENUM_DIR。第二稿复用临时名时看文件号，不让上一稿的删除记录吞掉这次创建。
- 仅限同进程看到的成功覆盖。两次复查之间多次覆盖、还没配齐上次原流、外部进程换稿、临时稿有其他链接或查不清目录时仍可能迟到。复查不能还原没看到的中间名。没改实际存盘、文件共享或崩溃恢复的规则。

## 复现和回归

从 e95386450 起，用[宿主题](../../base/crates/host/src/watch/tests/save.rs)在工作树临时目录写两份文件，走底座改名覆盖。
真目录、真 vnode 和定时队列，起始名单和记号预置。只把系统的名字消息推迟到第一次取完再手动交给监看。
从发起覆盖计到有通知或等满 1500 毫秒，每 5 毫秒看一次。修前用文件测试的打开助手，收尾版走按名打开，均进 files::rename。
修前 aarch64 到了上限还没收到，以下是原输出。这里没有量真实系统拥塞或应用刷新。

~~~text
覆盖 1502 毫秒 []
原流到 ["2:doc", "4:稿.tmp", "5:doc"]
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 1258 filtered out; finished in 1.60s
~~~

[NT 回放](../../base/crates/nt/src/notify/tests/save.rs)对临时稿是否已知、旧稿删除消息的三个位置和两处分批组合共 24 种逐批核对。
另测连续存盘 100 次复用临时名、第二稿先建、无关疑点、过期凭据、目录和内容筛选、0～64 字节上限。
宿主题另用同一目录的两份监看，一份先听到建临时稿，一份还没听到，测试单段名覆盖。修到一半前者只答 `["1:tmp"]`，
查到是建稿消息到达时原处已经空了。现在只在核实这次覆盖后解除这个疑点。不同目录和多名文件不记凭据。

两种架构分别跑一组相关回归、另跑四次整路径覆盖。每架构 NT 通知 66 项、宿主离线监看 14 项、改名和覆盖 35 项通过。
跳过新加的真流复测和原有的合并硬链接名计时。五轮均在交原流之前收齐三条，后来都答 `原流到 []`。

| 架构 | 覆盖到收到三条（毫秒，依次） | 中位数（毫秒） |
| --- | --- | ---: |
| aarch64 | 774、677、746、712、679 | 712 |
| x86_64 | 667、727、669、710、738 | 710 |

~~~text
test watch::tests::save::save_over_before_the_stream ... 覆盖 774 毫秒 ["2:doc", "4:稿.tmp", "5:doc"]
原流到 []
ok
~~~

## 沙盒外复验

本轮未起真 FSEvents，前轮[起流受限](watch-chain.md)。在同卷 APFS 上有 rt、night-tools、两套 MinGW-w64 和 timeout 的独立 Mac 集成树根跑。
save_over_with_system_events 等到起始记号，扣住系统送来的改名消息，先看补报，放行后只应再收到新建 next。
另核对 [watched.c](../../tools/nt-answers/two-files/watched.c) 的 27 行底。小题细账按脚本所报路径核完清掉。
再用实际编辑器覆盖已有文件，核对同进程文件列表何时刷新。跨进程仍走原流。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/watch-save.XXXXXXXX")
trap 'rm -r "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
    cd base
    for arch in aarch64 x86_64; do
        cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- notify:: --test-threads=1
        cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib --no-run
        timeout 55 cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
            --test-threads=1 --include-ignored --nocapture watch::tests::save::
    done
)
bash night-tools/small.sh two-files/watched.c
~~~
