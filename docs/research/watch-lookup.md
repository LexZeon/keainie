# 读开或查过属性后，项目树漏掉旧名（B141⑥）

[Server 2025 答卷](../../tools/nt-answers/window/windows-2025.tsv)的 Window/watch_delete_tree、watch_rename、
watch_case_names、watch_move_tree、watch_stale 和 [w_watch.h](../../tools/nt-answers/w_watch.h) 给出了通知及次序。
从监看开始算，删除旧文件报消失，同目录改名报一对，只改大小写要先报消失。移到上层报旧处消失和新处新增。
原卷里有以下几行。

~~~text
Window/watch_delete_tree	ok=1 [young] 2:sub\young.txt [made] 1:sub\young.txt 2:sub\young.txt
Window/watch_case_names	ok=1 [move] 2:A2.TXT 4:A2.TXT 5:a2.txt [inside] 2:sub\b.txt 4:sub\b.txt 5:sub\B.TXT
Window/watch_move_tree	ok=1 2:inner\c.txt 1:c.txt
Window/watch_stale	told=0
~~~

## 哪一种打开会漏

从 41828c55b 起。程序启动后恢复上次打开的文件，可能直接按路径读，或先问大小、时间，没[列目录](watch-listed.md)，
没拿[删除权限](watch-open.md)，也没收到过写入通知。此时另一处把文件改名，Mac 的事件编号如果落在起始记号前，
旧文件的消息可能被当作开始前的旧事扔掉。移到上层时甚至会只报新处新增，项目树同时留着新旧两个名字。

- [文件入口](../../base/crates/host/src/files.rs)借只读打开成功或按名查属性时已有的文件状态。按 Apple fcntl(2) 的 F_GETPATH
  或 getattrlistat(2) 的 ATTR_CMN_FULLPATH 取盘上实际路径。按目录句柄查时从那个句柄找，不能照程序的写法猜大小写。
- [宿主监看](../../base/crates/host/src/watch/listing.rs)只给同卷、开始不超过 20 秒的递归监看补原件。路径求一次，
  用 Apple fstatat(2) 排除中途换成链接，核对文件和监看根的卷与文件号。查盘期间放开监看锁，回来再查根路径和监看状态。
- [通知队列](../../base/crates/nt/src/notify.rs)要求听文件名、卷上有递增编号、普通文件只有一个名字。
  文件号不晚于起始号，状态改动时间严格早于监看开始。刚建、刚走、等复查和已经见过的名字都不覆盖。
  查询本身不发通知。后续删除和[分批改名](watch-arrivals.md)仍按原有的相对名、文件号和种类核对。
- 每份监看最多从这两条入口共记 1024 个号，重复查同一原件不用再求路径。名单到 2048 项停收，
  给列目录和带删除权打开各留 1024 项，沿用改名配对的 4096 项上限。起始期结束后处理下一批时放掉这份去重表。
  没有遍历子树。多个根重叠时逐根复核，文件状态共用。

## 实盘回放

[宿主题](../../base/crates/host/src/watch/tests/listing.rs)用真文件，手送事件编号和先后。先建「项目/src/稿.txt」再登记，
只读打开后关掉，或只查属性，不经底座删除或改名。再跑一遍原先列目录的对照组。
记号取 10，按 (8,9)、(10,10)、(9,11)、(11,9)、(11,12) 送两头，同批、先旧后新、先新后旧分别用原名、
大小写不同的整条路径和相对目录句柄的名字。记号插在批前、批间或批后。删除只送一条，取每对的第一个号。
每回核对查询本身不发消息、两头之间不交半对、末尾交齐且没有未决消息。修前 aarch64 节选如下。

~~~text
查属性 "" 共 10 组，错 6 组，首例 Some((8, 9, 0, 0, [], [], false))
查属性 "项目/src/doc" 共 40 组，错 34 组，首例 Some((8, 9, 0, 0, [], [], false))
读开 "项目/src/稿.TXT" 共 40 组，错 34 组，首例 Some((8, 9, 0, 0, [], [], false))
读开 "doc" 共 40 组，错 28 组，首例 Some((8, 9, 0, 0, [], ["1:doc"], false))
~~~

[通知单测](../../base/crates/nt/src/notify/tests/mark.rs)另查查名后才收到写入和删除、短时间里查到另一文件、重复的号、
满表、过滤条件和过期。宿主在查状态和取全名之间插入换件、改写、添硬链接、中间换链接、换根、关闭，
对两层重叠监看核对各自的相对名和全名查询次数。

## 每次多花多少

aarch64 调试版，设置 KEAINIE_BASE_TEST_LOCAL_VOLUME=1。用同一份 lookup_cost 比较修前和定稿，交替四对，偶数轮先跑定稿。
查属性取完整信息，读开含查文件号和关句柄。每轮各九批，每批 256 个文件，取每次耗时的批平均，再取九批中位数，
表中为四轮中位数，单位微秒。首次每批重新登记，重复沿用同一份监看，预先查过一遍。不计登记本身。

| 入口 | 递归监看 | 修前 | 定稿 |
|---|---|---:|---:|
| 查属性 | 无 | 8.15 | 8.26 |
| 查属性 | 首次 | 7.89 | 20.28 |
| 查属性 | 重复 | 7.89 | 8.46 |
| 只读打开 | 无 | 28.84 | 29.20 |
| 只读打开 | 首次 | 28.85 | 40.73 |
| 只读打开 | 重复 | 28.67 | 32.13 |

监看初期首次查 256 个原件约多用 3.17 毫秒，首次逐个读开约多用 3.04 毫秒。重复读开的四轮中位数波动较大，
修前 28.02～32.38，定稿 29.71～33.94 微秒。无监看两组的范围也有重叠。
去重表只收成功补记的文件号。同卷但不在监看树内的文件、已经由列目录记过的文件仍可能反复求路径。
未量发布版、大量重叠监看和真实项目启动时间。

## 验收范围

早期宿主测试漏设 KEAINIE_BASE_TEST_LOCAL_VOLUME，底座的 steady 会打开 / 和 /System/Volumes/Data 查询卷能力。
下列定稿复测和上表前后八轮均只查测试文件所在卷。

两架构各跑一次，宿主文件和监看 21 项含三项计时，真实流另验。各组出错次数如下。

| 情形 | aarch64 修前 | aarch64 定稿 | x86_64 定稿 |
|---|---:|---:|---:|
| 查属性后删改 | 102/130 | 0/130 | 0/130 |
| 读开后删改 | 102/130 | 0/130 | 0/130 |
| 列目录后删改 | 0/130 | 0/130 | 0/130 |
| 新名先到 | 未跑 | 0/81 | 0/81 |
| 带删除权打开 | 未跑 | 0/58 | 0/58 |
| 写后改名 | 未跑 | 0/96 | 0/96 |

同一个进程里回放的指定乱序不能推算日常漏报率。未见过原件、多名、达到上限、换件重叠、监看根已移动、
复核完到记下之间再换件，仍可能漏报或认错名字。未跑真实 FSEvents、跨进程、原 46500 对、客体和编辑器。

## 沙盒外复验

在独立 APFS 验收树根运行，需匹配的 rt、timeout 和两套 MinGW-w64。专门的 lookup_with_system_events
走真实流，等到第一件后再建 next 查重报。随后用 [watched.c](../../tools/nt-answers/two-files/watched.c) 对照已有客体答案。
另在编辑器恢复项目时从别的进程删除子目录旧文件、改名、移到上层，确认旧名消失，新名只出现一次。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/watch-lookup.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$TMPDIR" "$work/bin" "$work/trash"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--offline --locked -j 3 --target "$arch-apple-darwin")
        cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 --include-ignored notify:: listing::
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --include-ignored --nocapture \
            --skip with_system_events watch::tests::listing:: watch::tests::mark:: files::tests::listing \
            files::tests::reading_an_existing files::tests::looking_up_the_link files::tests::new_files_take \
            files::tests::case_insensitive_folders files::tests::names_match_ignoring_case
        timeout 55 cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --ignored --nocapture \
            watch::tests::listing::lookup_with_system_events
    done
    cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$PWD/rt" "$work/small" two-files/watched.c
~~~
