# 同一临时名连续存盘的目录通知（B141①）

[Server 2025 的 WD/save_over](../../tools/nt-answers/two-files/watched.windows-2025.txt) 连做五轮单次覆盖，
每轮都报临时名新增、写入、正名删除、改名前和改名后。
[Window/watch_write_names_only、watch_replace、watch_between](../../tools/nt-answers/window/windows-2025.tsv)
分别核对只听名字时不报写入、覆盖时先删旧名和两次取通知之间还能积累后面的动作。
据此按每次成功的操作交付，沿用微软 ReadDirectoryChangesW 的筛选和 FILE_NOTIFY_INFORMATION 的记录格式。
真 Windows 连存三次再取时的分批和短缓冲已有[补题](questions-for-windows.md#self-d-112b141①)，这轮没改请求完成时机。

## 为什么第二稿没报

[单次存盘](watch-save.md)能在系统消息积压时先报一次改名覆盖。编辑器继续用 tmp 存 doc，会遇到两处限制。
第一稿已补报，等着 Mac 确认改名，第二稿的号换了，不能当成同一文件接着改名。
如果第二、三稿都在下一次复查前完成，名单里只有第三稿，连第二稿的去向也看不出来。

- [宿主](../../base/crates/host/src/watch.rs)沿用原来成功覆盖后交给监看的两端名字、文件号。下一次的临时名、正名必须相同，且被盖掉的号就是前一稿的号。
  目录句柄仍在放锁后列。列的时候又收到成功覆盖，就留到下一轮拿末稿复查，不能把旧名单交给新稿。
- [NT 名单](../../base/crates/nt/src/notify.rs)先核原正名，首稿可以已经在临时名上，后续稿件必须是监看开始后的新号。
  整层复查只允许正名换成末稿、临时名消失，其余名字、文件号和种类须逐项一致。全部对上才依次按原有改名规则处理。
  只补同进程、同一目录、单一链接、单层只看名字的情况，仍限 1024 项且起始名单和递增文件号都齐全。
- Mac 迟报中间稿时，两端可能已经各剩一条，甚至只剩一端。进改名配对之前，按中间稿的号和两端名字滤去旧消息。
  只记最近 64 份已被下一稿盖掉的中间稿。名字相同但号不同的、还能看到原件的都照常处理。末稿仍沿用[连续改名](watch-chain.md)的处理，可以再改名。
- 原流未确认前累计最多补 64 稿，超出留给原流。缓冲不足沿用 Window/watch_room_1，交 NOTIFY_ENUM_DIR，名单仍前进到末稿。
  多个文件同时换稿、别的进程操作、起始记号不齐、递归监看或还要看内容时都可能迟报。没有文件号、消息超出保留范围或缺了末稿的一头，仍有漏报或重报风险。

## 测量

从 0efa6f756 开始，[宿主题](../../base/crates/host/src/watch/tests/save.rs)走真实目录和底座改名，交替用单段和整路径。
起始名单和记号预置，真 vnode、定时复查。扣住名字消息，第一稿后取一次，再连存两稿取一次，最后手动送回三稿的九条消息。
每 5 毫秒查一次，最多等 1500 毫秒，计时含写文件、改名和取通知。修前 aarch64 输出如下。

~~~text
连存 1 稿 697 毫秒 ["1:tmp", "2:doc", "4:tmp", "5:doc"]
连存 2 稿 1503 毫秒 []
原流到 ["2:doc", "1:tmp", "4:tmp", "5:doc", "1:tmp", "2:doc", "4:tmp", "5:doc"]
~~~

1503 毫秒是本题等待到期，系统积压时要多久没有实测。迟来的第二稿中，旧稿删除还排到了临时名新增之前。
[NT 回放](../../base/crates/nt/src/notify/tests/save.rs)从三稿中选六条旧消息逐条留或去掉，放在末稿两端之前或之后，
再遍历每个可能的分批位置，共 2916 组。每批检查无重报，最后用另一稿重占临时名。
另测旧号不对、起始名单已有临时名、硬链接、缓冲不足、64 稿上限、放行后再存和末稿再改名。

定稿两种架构各五轮，十轮都在送名字消息前收齐三稿的 12 条，放行后没有重报。以下为调试构建的耗时。
定稿的宿主测试设 KEAINIE_BASE_TEST_LOCAL_VOLUME=1，直接按测试目录句柄查文件号是否稳定，修前用原有卷缓存。

| 架构 | 从哪次写入起算 | 五轮耗时（毫秒） | 中位数（毫秒） |
| --- | --- | --- | --- |
| aarch64 | 第一稿 | 749、714、774、669、721 | 721 |
| aarch64 | 连存第二、三稿 | 685、675、756、734、698 | 698 |
| x86_64 | 第一稿 | 750、781、701、734、744 | 744 |
| x86_64 | 连存第二、三稿 | 748、704、763、701、699 | 704 |

~~~text
连存 1 稿 749 毫秒 ["1:tmp", "2:doc", "4:tmp", "5:doc"]
连存 2 稿 685 毫秒 ["1:tmp", "2:doc", "4:tmp", "5:doc", "1:tmp", "2:doc", "4:tmp", "5:doc"]
原流到 []
~~~

两架构各过 NT 通知 77 项、宿主 16 项，含单稿覆盖、换流、目录搬家、连续改名和 96 组子目录改名。
保留中间稿会多记文件号和两端名字。批里有迟到的中间稿时，先复制其余消息再做配对，未量大批消息的额外开销。

## 沙盒外复验

在有 rt、night-tools、timeout 和两套 MinGW-w64 的独立 APFS 工作树根执行。带 system_events 的两题扣住真实事件再放行，
放行后再建 next，只应看到这一个新名字。另跑 watched.c 对 27 行旧底，核完按脚本所报位置清理本轮细账。实际编辑器的刷新和跨进程另验。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/resave.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--offline --locked -j 3 --target "$arch-apple-darwin" --lib)
        cargo test "${args[@]}" -p base-nt -- --test-threads=1 notify::
        cargo test "${args[@]}" -p base-host --no-run
        timeout 55 cargo test "${args[@]}" -p base-host -- --test-threads=1 --include-ignored --nocapture watch::tests::save::
    done
)
bash night-tools/small.sh two-files/watched.c
~~~
