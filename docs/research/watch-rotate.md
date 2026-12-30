# 每次另取临时名存盘时的目录通知（B141①）

[Server 2025 的 WD/save_over](../../tools/nt-answers/two-files/watched.windows-2025.txt) 有一份临时稿覆盖正名的五次记录。
[Window/watch_replace、watch_write_names_only、watch_between、watch_room_1](../../tools/nt-answers/window/windows-2025.tsv)
给了覆盖的次序、只听名字时的筛选、两次请求之间的动作和放不下时的重扫。原卷摘录如下。

~~~text
WD/save_over	5x 1:doc.tmp 3:doc.tmp 2:doc 4:doc.tmp 5:doc
Window/watch_replace	ok=1 2:b.txt 4:full.txt 5:b.txt
Window/watch_write_names_only	ok=1
Window/watch_between	00000103 wait=0 io=00000000 next_offset=28 1:two.txt 1:three 2:two.txt
Window/watch_room_1	00000103 wait=0 io=0000010C bytes=0 again=00000103 wait=258
~~~

按微软 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION，单层只听文件名时，新建临时稿再覆盖正名，依次报临时名新增、正名删除、改名前、改名后。
这里仍按每次已证实的改名交付动作。连续覆盖时 Windows 一次取回多少条、短缓冲留下哪几条，另有[真机题](questions-for-windows.md#self-d-116b141①)，没有改请求分批的规则。

## 为什么第二稿以后要等

[同名连存](watch-resave.md)和[多文件交错存盘](watch-documents.md)都要求同一正名配同一临时名。
第一次用甲.tmp 盖 doc，第二次用乙.tmp 盖 doc，宿主登记第二次成功改名时就会清掉整串。
即使两次复查各赶上一稿，第一次还没等到原流确认，第二次也接不上。直接放宽这个条件还有两个问题。
名单里可能原本就有乙.tmp，不能把它报成新增。原流也可能单独补说甲.tmp 走了，拿乙.tmp 去认就会重报。

- [NT 的监看](../../base/crates/nt/src/notify.rs)按正名核对前稿文件号。每个临时名第一次用时独立查起始名单，已知的名字只消耗一次。
  一批中另取临时名时，沿用[宿主](../../base/crates/host/src/watch.rs)的建成时间检查。若名单没见过它，又不能确认它在上一稿之后建成，就等原流。
- 每一稿都要避开另一件还没确认的名字和文件号。末稿、所有临时名的消失、其余名单都核过才一起补报。
  每次覆盖已补报的文件，直接保留前稿的文件号和它自己的两个名字。收到迟到消息先对号和名字，现场仍是原件的交原规则。
  旧号换新临时名再来，正名那一端仍可能混淆，整批等原流。补这项检查前，回放在「旧号 12」失败。
- 仍只在同进程、同层、单名普通文件、起始名单完整且有递增文件号时补报。上限仍是 1024 项、64 稿。临时名可以轮换再用。
  交错存盘时不同正名共用一个临时名、改名重叠、缺号、建成时间被改、消息迟到超过保留范围仍可能迟报、漏报或重报。

## 实盘与回放

基线 eba7ec869。[宿主题](../../base/crates/host/src/watch/tests/save.rs)用真实目录、底座改名和 vnode，手动给起始记号、扣住系统名字消息。
先用甲、乙两份临时稿覆盖 doc。复查后用丙覆盖 doc，另存 index，再用甲覆盖 doc。两轮各从写入前计时，每 5 毫秒看一次，最多等 1500 毫秒。
两轮后一次交回 15 条消息。还核对末稿内容、有没有重报和未确认的改名。aarch64 修前两轮都等到上限，放行后第二次删除 doc 排在乙.tmp 新增前。

~~~text
轮换 2 稿 1526 毫秒 []
轮换 3 稿 1529 毫秒 []
轮换原流到 ["1:甲.tmp", "2:doc", "4:甲.tmp", "5:doc", "2:doc", "1:乙.tmp", "4:乙.tmp", "5:doc", "1:丙.tmp", "2:doc", "4:丙.tmp", "5:doc", "1:x.tmp", "2:index", "4:x.tmp", "5:index", "1:甲.tmp", "2:doc", "4:甲.tmp", "5:doc"]
~~~

[NT 回放](../../base/crates/nt/src/notify/tests/save.rs)连存三稿，末稿另取新名或重用首名，补报有四种分批。
原流九条消息按两种次序送回，八处可切开，共 2 × 4 × 2 × 256 = 4096 组。每批核对动作，收齐后再用第二份临时名新建文件。
另验已列过的两份稿、未确认的别件、旧号再用、五种短缓冲和重扫后再改名。

修后调试版，各五轮。每轮在放行前收齐 8 条和 12 条，放行后都没收到重复通知。这里的毫秒数包含创建、改名、等复查和取通知的时间，没量真实系统积压或编辑器刷新。

| 架构 | 稿数 | 五轮耗时（毫秒） | 中位数（毫秒） |
| --- | ---: | --- | ---: |
| aarch64 | 2 | 724、782、744、674、671 | 724 |
| aarch64 | 3 | 725、746、721、773、699 | 725 |
| x86_64 | 2 | 682、677、758、677、768 | 682 |
| x86_64 | 3 | 716、756、710、726、762 | 726 |

~~~text
轮换 2 稿 724 毫秒 ["1:甲.tmp", "2:doc", "4:甲.tmp", "5:doc", "1:乙.tmp", "2:doc", "4:乙.tmp", "5:doc"]
轮换 3 稿 725 毫秒 ["1:丙.tmp", "2:doc", "4:丙.tmp", "5:doc", "1:x.tmp", "2:index", "4:x.tmp", "5:index", "1:甲.tmp", "2:doc", "4:甲.tmp", "5:doc"]
轮换原流到 []
~~~

两架构分别跑 NT 的 notify::，各 88 项过，含原同名连存 2916 组、交错 5760 组。宿主各 19 项过，略过五项真流和一项手动计时。
宿主选 save、mark、handover，以及连续改名、延迟、目录句柄、旧消息和起始序号。

## 沙盒外复验

在有 rt、night-tools、timeout 和两套 MinGW-w64 的独立 APFS 工作树根执行。真流题扣住 FSEvents，收到补报再放行，建 next，核对只报一次新增。
再跑 watched.c 的原底，按提示清理细账。未验真实流、应用刷新、跨进程、客体或 Windows 新题。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/rotate.XXXXXXXX")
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
