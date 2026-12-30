# 列过子目录后，第一条消息就是删除或改名（B141⑥）

[Server 2025 原卷](../../tools/nt-answers/window/windows-2025.tsv)和[题目](../../tools/nt-answers/w_watch.h)说的是程序能收到的消息。
递归监看时，旧文件删除只报消失。同目录改名报一对，只改大小写还先报消失，移到上层报旧处消失和新处新增。
开始前的旧消息不报。以下是原卷节选。

~~~text
Window/watch_delete_tree	ok=1 [young] 2:sub\young.txt [made] 1:sub\young.txt 2:sub\young.txt
Window/watch_rename	ok=1 4:a.txt 5:b.txt
Window/watch_case_names	ok=1 [move] 2:A2.TXT 4:A2.TXT 5:a2.txt [inside] 2:sub\b.txt 4:sub\b.txt 5:sub\B.TXT
Window/watch_move_tree	ok=1 2:inner\c.txt 1:c.txt
Window/watch_stale	told=0
~~~

## 程序已经查过的旧文件

从 2ef3d28f4 起。编辑器监看项目，再列子目录。Mac 上另一处删掉文件或给它改名，事件编号落到起始记号前。
底座开始时只列顶层。此前能从[写入消息](watch-seen-delete.md)或[带删除权的打开](watch-open.md)记下子目录里的原件。
这里两样都没有，移到上层时有时只报上层来了一个，编辑器里的旧名字就留着了。

- Apple fstatat(2)、fcntl(F_GETPATH)、lstat(2)。[列目录](../../base/crates/host/src/files.rs)按原条件筛选后，
  [宿主监看](../../base/crates/host/src/watch/listing.rs)借同一次不跟链接的查询，记下结果里的位置和盘上状态。用原来的纳秒时间。
  不另外打开文件、不遍历子树。恢复临时稿需要重列时舍弃这批。列完再核对目录的路径、卷、文件号和状态改动时间，监看根也须对上路径和身份。
- [通知队列](../../base/crates/nt/src/notify.rs)只给递归听文件名、且有起始文件号的监看补记。只认单名普通文件，
  文件号不晚于起始号，状态改动时间严格早于开始。不能覆盖已收的消息、刚建的名字或等着复查的名字。列目录本身不发通知。
  后续删除仍要对上相对路径、文件号和类型，改名仍由[原来的配对](watch-arrivals.md)核对。
- 期限沿用起始的 20 秒。每次列目录最多暂存 1024 项，每份监看累计最多补记 1024 项，不占带删除权打开的名额。
  名单已有 3072 项就不再从列目录补记，给倒序配对的 4096 项上限留下 1024 项。见过的记录随原名单更新，过期不再补记。
  未列到、目录在列举中变化、多名、超过上限、没有递增文件号、重叠换件仍可能漏报。复核和入表之间再换位也可能记错。

## 实盘回放

[宿主题](../../base/crates/host/src/watch/tests/listing.rs)让程序列 项目/src，按全部、`*.TXT` 或确切名字查找。
原稿只由 Mac 文件接口写入、删除、改名。手送 FSEvents 的编号和批次。起始记号 10，改名两头取 (8,9)、(10,10)、(9,11)、(11,9)、(11,12)。
同批、旧名先到和新名先到，记号插在两端或两批之间。核对中间没有交半对、最后通知完整、没有再等另一头。
删除只有一条，五组取第一列，记号在前或后。下列是 aarch64 修前输出，最后一行只收到上层新增。

~~~text
列后 "" 共 10 组，错 6 组，首例 Some((8, 9, 0, 0, [], [], false))
列后 "项目/src/doc" 共 40 组，错 34 组，首例 Some((8, 9, 0, 0, [], [], false))
列后 "项目/src/稿.TXT" 共 40 组，错 34 组，首例 Some((8, 9, 0, 0, [], [], false))
列后 "doc" 共 40 组，错 28 组，首例 Some((8, 9, 0, 0, [], ["1:doc"], false))
~~~

另查根目录换人、目录移走和换回、筛掉的名字、符号链接、多名、带反斜杠的 Mac 名字和监看后改写。
[通知单测](../../base/crates/nt/src/notify/tests/mark.rs)还查重复列举、迟到的写入、重复删除、短缓冲、过期、名额和满表后带删除权打开。

定稿 aarch64 和 x86_64 各跑一次，两边都得到以下结果。还跑了原有的先听新名 81 组、带删除权打开 58 组、写后改名 96 组，均无误。
宿主 45 项含三项计时，通知和列目录 134 项含原来忽略的计时题。没有用真流跑关闭通知题。

~~~text
列后 "" 共 10 组，错 0 组，首例 None
列后 "项目/src/doc" 共 40 组，错 0 组，首例 None
列后 "项目/src/稿.TXT" 共 40 组，错 0 组，首例 None
列后 "doc" 共 40 组，错 0 组，首例 None
test result: ok. 45 passed; 0 failed; 0 ignored
test result: ok. 134 passed; 0 failed; 0 ignored
~~~

## 列目录的开销

aarch64 调试版，同一份 listing_cost，修前和定稿交替跑四对，偶数轮先跑定稿。
每个目录 512 个文件，全列含两个点名，查一项按 ITEM7.TXT。每轮每种情形九组，每组十二次取平均，再取九组的中位数，表里是四轮中位数，单位微秒。
只计宿主按条件读完目录，首列每次都用新登记的递归监看，重复列在同一份监看上预先列一次。未计登记、游标排序、系统送达和应用刷新。

| 查询 | 监看 | 修前 | 定稿 | 变化 |
| --- | --- | ---: | ---: | ---: |
| 全部 | 无 | 1477.35 | 1489.95 | +0.85% |
| 全部 | 首列 | 1457.05 | 2180.80 | +49.67% |
| 全部 | 重复 | 1461.85 | 2118.52 | +44.92% |
| 一项 | 无 | 231.09 | 237.51 | +2.78% |
| 一项 | 首列 | 230.23 | 244.23 | +6.08% |
| 一项 | 重复 | 232.53 | 243.50 | +4.71% |

没有监看时两组测值范围都重叠。刚开始监看时全列一次多用约 0.72 毫秒，重复列仍需按名核对，多用约 0.66 毫秒。
目录里全是已见名字时不再占名额，仍有核对开销。没有测发布版、多个监看重叠和真实项目启动时间。

## 沙盒外复验

独立 APFS 验收树根，要有 rt、timeout 和两套 MinGW-w64。先验两架构和真实 FSEvents，再对照 [watched.c](../../tools/nt-answers/two-files/watched.c)。
另在编辑器刚列完项目树时，从另一个进程改子目录文件名、移到上层、删除，查看旧名是否消失，新名是否只出现一次。
这次没跑真实事件流、跨进程、原 46500 对、客体或编辑器。安排好的乱序组数不能用来推算平时的漏报率。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/watch-listed.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$TMPDIR" "$work/bin" "$work/trash"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--offline --locked -j 3 --target "$arch-apple-darwin")
        cargo clippy "${args[@]}" --all-targets -- -D warnings
        cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 --include-ignored notify:: listing::
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --include-ignored --nocapture \
            --skip with_system_events watch::tests::listing:: watch::tests::mark:: files::tests::listing
        timeout 55 cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --ignored --nocapture \
            watch::tests::listing::listed_with_system_events
    done
    cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$PWD/rt" "$work/small" two-files/watched.c
~~~
