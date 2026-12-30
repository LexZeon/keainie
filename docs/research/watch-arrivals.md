# 递归监看时先听到新名（B141⑥）

[Server 2025 原卷](../../tools/nt-answers/window/windows-2025.tsv)的[目录通知题](../../tools/nt-answers/w_watch.h)记录了程序该收到什么。
同目录改名是一对，只改大小写时还先报旧名消失，跨层是原处消失、新处新增。搬进来的文件已有内容，也没有多报一次修改。

~~~text
Window/watch_rename	ok=1 4:a.txt 5:b.txt
Window/watch_case_names	ok=1 [move] 2:A2.TXT 4:A2.TXT 5:a2.txt [inside] 2:sub\b.txt 4:sub\b.txt 5:sub\B.TXT
Window/watch_move_tree	ok=1 2:inner\c.txt 1:c.txt
Window/watch_copy_tree	ok=1 [copy] 1:sub\copy.txt 3:sub\copy.txt [extract] 1:sub\ex.txt 3:sub\ex.txt [move_in] 2:src.txt 1:sub\in.txt
~~~

## 两头隔了一批

编辑器打开项目后，底座只列顶层。子目录有些文件[从写入见过](watch-mark-rename.md)，有些在[打开时见过](watch-open.md)。
Mac 的两条改名消息同批到，已有的配对能认出倒序。旧名先来，宿主也能查文件还在不在树里，等新名。
可新名单独先来，若编号比起始记号小，就可能只算修改。编号大时又可能先报新增。旧名随后到了，反而留着等已经来过的新名。

[宿主](../../base/crates/host/src/watch.rs)查完现状、拿到起始记号，在按编号过滤前交给[通知队列](../../base/crates/nt/src/notify/arrivals.rs)。

- 只给递归听文件名、还在起始期的监看找落单的新名。沿用 20 秒的旧标志期限。文件号须不大于起始号，排除零号和临时号。
  名单里同号恰好一项，旧处在子目录，新旧都是单名文件，状态时间不早于起始和上次所见。没有再列目录或开文件。
- 记下旧名和新消息的原编号。后批说旧处空了，名字和文件号都唯一相符，才把两头一起交回原来的过滤、配对和打包。中间不相干的文件照常交付。
  同批多次动同一项、同名换件或有目录搬走时，放回原规则。等待沿用原流的记号和两轮收拾，等不到旧名按原编号处理新名，漏事件就清掉等待交重扫。
- 每份监看最多留 1024 条。已有名单或来的一批超过 4096 项，不再找新候选。没见过原件、硬链接多名、连续换名、超过期限或上限仍可能漏报或错序。

## 实盘回放

起点 302028e11。[宿主题](../../base/crates/host/src/watch/tests/mark.rs)在临时目录写好文件，登记监看，再带 DELETE 打开。
同目录改成 doc 和搬到上层走底座，改大小写用系统改名。最后在新名上真删。替换的是 FSEvents 送来的次序和编号。
起始记号编号 10，新名取 8、10、12，旧名取 9、10、11，记号先到、夹在两批中间或最后到。记号最后到时两条会一起处理。
中间读须为空，随后读完整通知且没有待配的项，删除只报一次新名消失。修前 aarch64 输出节录如下。

~~~text
"sub/doc" 新名先到 27 组，错 18 组，首例 Some((8, 9, 0, [], [], true, ["2:sub\\稿.txt", "2:sub\\doc"]))
"doc" 新名先到 27 组，错 18 组，首例 Some((8, 9, 0, ["1:doc"], [], true, ["2:sub\\稿.txt", "2:doc"]))
~~~

[通知单测](../../base/crates/nt/src/notify/tests/mark.rs)还交错了无关新增、400 个倒序旧名、同名换件、旧消息、多个硬链接、短读、过期、丢失和等待上限。
初修实盘已过，单测又发现两条编号都大于记号、跨层且带旧写入标志时，多报一次修改。
原输出为 `left: ["2:sub\\old.txt", "1:new", "3:new"]`。现按旧处的大小、写入时间过滤旧标志，另测大小真变了仍报修改。

定稿 aarch64 和 x86_64 各自得到以下输出，含通知单测的计时题。另两套实盘回放分别是先见原件后的删除、改名 58 组和先写后改名 96 组，均无误。

~~~text
"sub/doc" 新名先到 27 组，错 0 组，首例 None
"sub/稿.TXT" 新名先到 27 组，错 0 组，首例 None
"doc" 新名先到 27 组，错 0 组，首例 None
test result: ok. 99 passed; 0 failed; 0 ignored
test result: ok. 4 passed; 0 failed; 2 ignored
~~~

## 开销

调试构建，每批 128 对，先全部新名再全部旧名，两批合一或分开。计从按编号过滤到入队，九轮取单对平均的中位数，单位纳秒。
名单 4096 项时子目录原件 1024 项，其余是顶层名字。修前用相同的计时题直接调 after_mark。没量系统送达或编辑器刷新。

| 名单 | 消息 | aarch64 修前 | aarch64 定稿 | x86_64 定稿 |
| ---: | --- | ---: | ---: | ---: |
| 128 | 同批 | 14554 | 14862 | 20244 |
| 128 | 分批 | 10153 | 18098 | 24747 |
| 4096 | 同批 | 16016 | 15931 | 21701 |
| 4096 | 分批 | 10755 | 25008 | 32981 |

分批修前没有配成，修后要找原件、等旧名和打包。名单 4096 项时，aarch64 每批多用约 1.82 毫秒。
只在有落单候选时扫一次已有名单。没有量过多份监看同时遇到大量分批改名。

## 沙盒外复验

aarch64 另选的关闭通知题要起真实 FSEvents。Watch::start 返回 None，在注册监看之前就停了。
[此前同一题](watch-seen-delete.md)也在这里失败。本轮没有继续起真流。原输出节选如下。

~~~text
thread 'watch::tests::closing_sends_every_request_to_the_port' (4666500) panicked at crates/host/src/watch.rs:1412:93:
called `Option::unwrap()` on a `None` value
test result: FAILED. 18 passed; 1 failed; 6 ignored
~~~

在有 rt、timeout 和两套 MinGW-w64 的独立 APFS 工作树根执行。先核通知、关闭和真流题，再核 [watched.c](../../tools/nt-answers/two-files/watched.c) 的 27 行。
另请在编辑器打开项目后马上改子目录里的旧文件名、改大小写和移到上层，核项目树和删除后的刷新。
没有重跑原来的 46500 对、跨进程、客体或实际应用。人为安排的编号不能用来估算漏报率。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/arrivals.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR" "$work/bin"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--offline --locked -j 3 --target "$arch-apple-darwin" --lib)
        cargo test "${args[@]}" -p base-nt -- --test-threads=1 --include-ignored --nocapture notify::
        cargo test "${args[@]}" -p base-host -- --test-threads=1 --nocapture watch::tests::mark:: watch::tests::closing_sends_every_request_to_the_port
        timeout 55 cargo test "${args[@]}" -p base-host -- --test-threads=1 --ignored --nocapture watch::tests::mark::first_departure_with_system_events
    done
    cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$PWD/rt" "$work/small" two-files/watched.c
~~~
