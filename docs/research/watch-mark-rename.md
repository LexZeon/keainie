# 起始记号乱序时的子目录改名（B141⑥）

按 [Server 2025 的原卷](../../tools/nt-answers/window/windows-2025.tsv)和[题目](../../tools/nt-answers/w_watch.h)，
同层改名报一对，单改大小写先多报旧名消失，跨层移动则报原处消失、新处出现。
watch_copy_tree 同时听名字和大小，已有内容的文件搬进子目录也只说两条。

~~~text
Window/watch_rename	ok=1 4:a.txt 5:b.txt
Window/watch_case_names	ok=1 [move] 2:A2.TXT 4:A2.TXT 5:a2.txt [inside] 2:sub\b.txt 4:sub\b.txt 5:sub\B.TXT
Window/watch_move_tree	ok=1 2:inner\c.txt 1:c.txt
Window/watch_copy_tree	ok=1 [copy] 1:sub\copy.txt 3:sub\copy.txt [extract] 1:sub\ex.txt 3:sub\ex.txt [move_in] 2:src.txt 1:sub\in.txt
~~~

## 旧名去了哪里

起始记号用来剔除开始盯以前的事。它的编号偶尔比后发生的事还大。
[写后删除](watch-seen-delete.md)已经能靠此前在盘上见过的文件补报。改名不同，一头的去留还会改变另一头的意思。
旧名编号偏小，子目录没有起始名单，旧名被扔掉。新名编号偏小，看到文件还在，原来会把改名当成内容或属性变化。
程序可能只看见一头，也可能两头都收不到。

[NT 通知队列](../../base/crates/nt/src/notify.rs)在过滤前按文件号看两头。只查递归监看中有改名编号不大于记号的批次。
把上一批还在等新名的旧名也算上。先听到旧名或先听到新名都可以，前提是在这两条之前已经看过原件，
包括等起始记号时先积下的现状。旧名须在子目录里，原处已经空了，新处的类型、文件号相符，状态时间没有倒退。
普通文件要能确认只有一个名字。零号、临时号、同号多个去处和同名换件不拿来补报。候选超过 4096 个号时退回原规则。

[宿主](../../base/crates/host/src/watch.rs)只听到旧名且编号偏小时，提前沿用 Apple fsgetpath(2) 和现状核对，
确认文件还在树里才留给下一批。没有递归列目录。确认后交回原有改名配对、筛选、缓冲区和等候期限。
移到别处时再比旧处看到的长度和写入时间，没变的旧写入标志不再跟着新名报。

## 对照

[宿主题](../../base/crates/host/src/watch/tests/mark.rs)在临时目录写入文件，再真改名。文件号、名字、类型都从盘上查。
替换的是 FSEvents 的消息和记号。三种改名各试四个放记号的位置，旧名与新名编号分别取 8/9、9/11、11/10、11/12，
记号为 10，两头同批或分批。中途先取一次，不能先读出半对。aarch64 修前节录如下。

~~~text
实盘改名 96 组，错 64 组
("sub/存.txt", 0, 8, 9, false, [], [])
("sub/存.txt", 0, 9, 11, false, [], ["1:sub\\存.txt"])
("sub/存.txt", 0, 11, 10, false, [], ["2:sub\\稿.txt"])
~~~

[NT 回放](../../base/crates/nt/src/notify/tests/mark.rs)交叉三种筛选、两头各三种编号、四种分批，共 108 组。
另试 17 组证据不足、正反顺序下 0～72 字节缓冲、覆盖后删除和两目录 400 文件旧名先来、新名倒序到达。
中途一轮 `4 passed; 2 failed`。一处是测试把末条交到名字末尾的 70 字节当成了判满线，已按队列原有的两条各 36 字节核对。
另一处是跨目录搬走时还报了一次 `3:elsewhere\new.txt`，补上大小和写入时间核对后只报原处修改、消失和新处出现。

从 f9fa1f8f8 起，修后 aarch64 和 x86_64 各跑一次整组。两边都得到以下输出。
宿主另含换流、临时名、写后删除、硬链接和延迟送达的改名与存盘。忽略的是要起真流的 save_over_with_system_events。

~~~text
test watch::tests::mark::subfolder_rename_across_mark ... 实盘改名 96 组，错 0 组
test result: ok. 72 passed; 0 failed; 0 ignored
test result: ok. 16 passed; 0 failed; 1 ignored
~~~

## 沙盒外复验

这次没起真 FSEvents，也没重跑 B141⑥ 原来的 46500 对。上面的分组刻意制造编号乱序，不能用来估算实际漏报率。
未见原件、多个硬链接、同号连续改名、新名先到且两头分批、隔过等候期限或文件号被复用仍可能漏报或错配。
在同卷 APFS 的独立 Mac 集成树根跑下段，备好 rt、night-tools、两套 MinGW-w64 和 timeout。
另在编辑器中改子目录里的旧文件名，核对项目树刷新。小题核对完按输出清理本轮细账。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/watch-mark.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--offline --locked -j 3 --target "$arch-apple-darwin" --lib)
        cargo test "${args[@]}" -p base-nt -- --test-threads=1 notify::
        cargo test "${args[@]}" -p base-host -- --test-threads=1 --nocapture watch::tests::mark::
        timeout 55 cargo test "${args[@]}" -p base-host -- --test-threads=1 \
            watch::tests::a_mark_numbered_too_late_hides_nothing watch::tests::a_change_of_case_is_a_rename \
            watch::tests::moves_are_told_at_once_and_in_pairs watch::tests::a_rename_told_in_two_halves_is_still_one
    done
)
bash night-tools/small.sh two-files/watched.c
~~~
