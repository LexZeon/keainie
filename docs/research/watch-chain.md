# 目录通知迟到时连续改名（B141①）

据 [Server 2025 原卷](../../tools/nt-answers/window/windows-2025.tsv)，Window/watch_rename 给旧名 4、新名 5。
watch_case 和 watch_case_names 只改大小写时先给旧名 2。watch_between 在两次取通知之间按顺序留住多条动作。
[WD/renamed_then_gone](../../tools/nt-answers/two-files/watched.windows-2025.txt) 给出改名后删除的顺序。
这些答案约束交给 Windows 程序的动作。下面的分批、合并是模拟 Mac 的消息怎样到达，时间也只在 Mac 上量。

## 下一次改名

[上次](watch-vnode.md)发现，名单先报 a → b、b → c，再听到原流，底座会把 b 写回名单，两次改名都报重了。
当时在第一次补报后暂停复查，等原流对上文件号才恢复。系统忙时这段时间里，看到的文件名一直是 b。

现在仍按 Apple 公开的 dispatch/source.h 里的 DISPATCH_VNODE_WRITE 等提示。
[宿主](../../base/crates/host/src/watch.rs)收到迟到的旧事时，如果还有改名没对上，就保留已经排好的复查。
沿用原来的串行队列和定时器，离提示至少 250 毫秒，列目录和交付时放开监看锁。没有加线程或常驻轮询。

- [名单](../../base/crates/nt/src/notify.rs)只在原有范围内补报。单层只听名字、同卷 APFS、起始名单完整、至多 1024 项。一次只认一旧一新、同号同类型、没有同号的另一个名字。
- 已经补过一对而原流未到，再补只接着上一次的新名。每份监看至多记一个文件的 64 次待核改名，沿用记录刚消失名字的上限。折回旧名、同名换号、换别的文件或看不出次序，仍交原流。超限只暂停补报，通知缓冲不足则照旧交 NOTIFY_ENUM_DIR。
- 原流按文件号配对后，再看两头在这串名字里的次序。对得上的从头去掉已确认的部分，不往名单写回中间名。原流只说 a → d，而程序最后看到 c，新名确实是同一件且只有一个链接时，交 c → d。文件夹的链接数不表示有几个名字，沿用宿主 is_around 的判断。末名被删除或换人后也结束等待。
- 不能从两次名单还原其间没看到的名字。多个名字同时动、折返时原流也把消息合掉、未配成对、开始盯时还没收到记号、递归监看仍可能迟到或少报。额外复查会多读一次目录，没有量系统积压和编辑器实际刷新。

## 复现

从 ffa29a666 起，在 aarch64 上先改 two_renames_before_the_stream_arrives 的交付时刻断言，再加 consecutive_names_arrive_before_the_stream。
后者在本树临时目录里依次把甲改成乙、乙改成丙，用真正的 vnode 提示和定时复查。每步等到有答复或满 1500 毫秒，
取完两次再交原流的三个名字。计时含文件操作、5 毫秒轮询、取通知等开销。修前两个测试各失败一次。下面先列修前，再列修后。

~~~text
甲 → 乙 751 毫秒 ["4:甲", "5:乙"]
乙 → 丙 1510 毫秒 []
原流到 ["4:乙", "5:丙"]

甲 → 乙 694 毫秒 ["4:甲", "5:乙"]
乙 → 丙 727 毫秒 ["4:乙", "5:丙"]
原流到 []
~~~

1510 毫秒时还没交付，只是测量等候的上限。修后第二次在给原流之前就拿到了。没有量实际系统事件延迟。

[组合回放](../../base/crates/nt/src/notify/tests/chain.rs)连续五次改名，名单每次先看到，原流中间四个名字各可保留或合并。
对保留下来的每两件之间再试分批或合发，共 162 种，每一批都检查没有重报。最后再改回原名，检查新通知仍能到达。
另测目录筛选、只改大小写、重用旧名、硬链接、末名删除、满 64 次后恢复和缓冲不足。

第一版回放中，已报 a → b → c 后，原流只说 a → d 时仍给了 `["4:a", "5:d"]`，只说 c 删掉则还在等改名。
补上按唯一现名从 c 续报和末名消失时清账。后来又在折回 b 时得到 `left: []`，已让唯一现名优先，交出 `["4:c", "5:b"]`。
这些复测控制的是 Mac 侧消息，没重新在 Windows 上跑题。

两工作区格式、底座两架构全目标 Clippy 禁警告通过。两架构各 NT 通知 60 项、宿主离线 12 项通过。
宿主含交接、临时名、子目录硬链接、旧事不撤下一个提示和延迟送名。定稿各再跑四轮连续改名，加上第一轮，第二次改名如下。十轮原流到后均为空。

| 架构 | 第二次改名（毫秒，按实测先后） | 中位数（毫秒） |
| --- | --- | ---: |
| aarch64 | 727、740、774、699、691 | 727 |
| x86_64 | 731、761、748、720、760 | 748 |

## 沙盒外

aarch64 另跑的 closing_sends_every_request_to_the_port 在 Watch::start 返回 None 时停下。
原有测试在 unwrap 处报错，未进入关闭和完成端口断言。与 self-d-082 相同，未确认系统流起不来的具体原因。
没有跑真实 FSEvents 的其他题、跨进程、Windows 原卷或全仓。

~~~text
called `Option::unwrap()` on a `None` value
test result: FAILED. 12 passed; 1 failed; 0 ignored; 0 measured; 1244 filtered out; finished in 6.44s
~~~

在带 rt、night-tools、两套 MinGW-w64 和 timeout 的独立 Mac 集成树根复测，尤其核对真实流上的关闭、分批改名和大小写。
two-files/watched.c 的底是 27。小题另建的临时目录按脚本末尾打印的路径核完再清。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/watch-chain.XXXXXXXX")
trap 'rm -r "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
    cd base
    for arch in x86_64 aarch64; do
        cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- notify:: --test-threads=1
        cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- --nocapture --test-threads=1 \
            watch::tests::closing_sends_every_request_to_the_port watch::tests::a_late_stream_confirms_the_vnode_rename \
            watch::tests::consecutive_names_arrive_before_the_stream watch::tests::other_news_does_not_cancel_the_next_check \
            watch::tests::late_names_arrive_once watch::tests::rechecking_uses_the_open_directory \
            watch::tests::moves_are_told_at_once_and_in_pairs watch::tests::a_rename_told_in_two_halves_is_still_one \
            watch::tests::a_rename_in_steps_is_still_one watch::tests::a_change_of_case_is_a_rename
    done
)
bash night-tools/small.sh two-files/watched.c
~~~
