# 子目录旧文件写完再删，通知少了一条（B141⑥）

2026-12-28。按 [w_watch.h](../../tools/nt-answers/w_watch.h) 和 [Windows Server 2025 的答卷](../../tools/nt-answers/window/windows-2025.tsv)，
递归盯文件名和大小，给旧文件写五个字节，读一次通知，再删掉它。单听名字时，原来就有的文件删掉只说没了，刚建又删的两件都说。

~~~text
Window/watch_write_tree	ok=1 [write] 3:sub\old.txt [delete] 2:sub\old.txt
Window/watch_delete_tree	ok=1 [young] 2:sub\young.txt [made] 1:sub\young.txt 2:sub\young.txt
~~~

## 怎么分清哪一份删了

[宿主](../../base/crates/host/src/watch.rs)放一个记号，从收到的事件里筛出开始盯以后的事。
Mac 的事件编号可能颠倒。起初只列根这一层，子目录没有名单。原来即使刚才查过盘、知道子目录里有这份文件，
删除编号不大于记号时也会被扔掉。程序只看见修改，文件列表里还留着旧稿。

[通知队列](../../base/crates/nt/src/notify.rs)现在按相对名查最近在盘上看到的文件号和类型。
等记号时攒在一起的，先前查过的现状也算。只给子目录里编号不大于记号、已不在原处的删除暂记，沿用五万名上限，交完一批就放掉。
没有额外列目录。普通批次的编号都在记号以后就直接交给原有的配对和筛选。
同名不同号的删除不能用掉这一份的记录。对上号只能证明删除，旧的创建标志不算新增，底座记过新建或新文件号能证明的除外。

## 复现与核对

[宿主回放](../../base/crates/host/src/watch.rs)在临时目录真写、真删，取实际文件号。只替换送进来的事件，写入编号 11、删除 9、记号 10。
aarch64 原版答 `test result: FAILED. 0 passed; 1 failed`。从原始 FILE_NOTIFY_INFORMATION 读回如下。
名称占 22 字节，两条连交时首条对齐到 36 字节，末条仍是 34 字节。重送删除都应无答复。

| 记号到达时间 | 原版 | 修后 |
|---|---|---|
| 写前 | 3，第二次取到 None | 3，2 |
| 写后删前 | 3，第二次取到 None | 3，2 |
| 删除后 | 一条 3 | 同一批 3、2 |

[NT 回放](../../base/crates/nt/src/notify/tests/watched.rs)把三种筛选、两种写入编号、三种删除编号和两种分批交叉，共 36 组。
初版 `6 passed; 2 failed`，同名旧号先到答 `[]`，把时间拨过标志保留期后答 `["1:sub\\young.txt", "2:sub\\young.txt"]`。
两处都改后另验临时号、零号、无号、另一硬链接名、换件、类型不符、小缓冲重扫、刚建就删和重复投递。

aarch64、x86_64 的 NT 通知各 `47 passed; 0 failed`，宿主离线各过 10 项，含四项换流、两项临时名、硬链接、两项 vnode 复查和本题。
宿主另选的 aarch64 真流题 closing_sends_every_request_to_the_port 在 Watch::start 返回 None 后停下，原输出如下。

~~~text
thread 'watch::tests::closing_sends_every_request_to_the_port' (1510590) panicked at crates/host/src/watch.rs:1137:93:
called `Option::unwrap()` on a `None` value
test result: FAILED. 10 passed; 1 failed; 0 ignored; 0 measured; 1047 filtered out; finished in 4.95s
~~~

## 沙盒外复测

在可接收 FSEvents、有配套 rt、night-tools、两套 MinGW 和 timeout 的 Mac 验收副本根目录执行。
先复测同一批、分批和真流，再核对 [watched.c](../../tools/nt-answers/two-files/watched.c) 的 27 行。
本轮只查临时文件所在卷，未验真实事件乱序、程序刷新和跨进程。没看见原件就删、改名、事件被合并或丢失都可能漏报。
没有重跑 B141⑥ 的 46500 对，也不能用回放的三种次序推算漏报率。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_TEST_LOCAL_VOLUME
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/watch-delete.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--offline --locked -j 3 --target "$arch-apple-darwin" --lib)
        cargo test "${args[@]}" -p base-nt notify:: -- --test-threads=1
        cargo test "${args[@]}" -p base-host -- --test-threads=1 \
            watch::tests::an_early_number_does_not_hide_a_subfolder_delete \
            watch::tests::closing_sends_every_request_to_the_port \
            watch::tests::a_mark_numbered_too_late_hides_nothing \
            watch::tests::a_young_file_deleted_right_away_is_told \
            watch::tests::age_does_not_tell_what_is_new
    done
)
bash night-tools/small.sh two-files/watched.c
~~~
