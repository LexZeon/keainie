# 编辑器一次保存多个文件时的目录通知（B141①）

[Server 2025 的 WD/save_over](../../tools/nt-answers/two-files/watched.windows-2025.txt) 连做五次单稿覆盖。
[Window/watch_replace、watch_between、watch_write_names_only](../../tools/nt-answers/window/windows-2025.tsv)
分别核对覆盖的次序、两次请求之间的动作和只听名字时不报写入。以下摘自原卷。

~~~text
WD/save_over	5x 1:doc.tmp 3:doc.tmp 2:doc 4:doc.tmp 5:doc
Window/watch_replace	ok=1 2:b.txt 4:full.txt 5:b.txt
Window/watch_between	00000103 wait=0 io=00000000 next_offset=28 1:two.txt 1:three 2:two.txt
~~~

按微软 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION 和以上答卷，每次成功覆盖依次报临时名新增（还没报过才有）、正名删除、改名前、改名后。
沿用原来的请求完成和缓冲处理。两份文件交错操作时真 Windows 每次取回几条、短缓冲留哪一段，另有[真机题](questions-for-windows.md#self-d-114b141①)，尚未取回答卷。

## 原来为什么要等

[同名连存](watch-resave.md)只留一对名字。正文和索引接连存盘时，第二对会挤掉第一对。
等到复查，第一份变动就像一处没有凭据的换稿，整层核对不过。迟到的原流还可能把两次保存之间的删除排错地方。

- [宿主改名](../../base/crates/host/src/files.rs)沿用成功覆盖后已核过的两端文件号、父目录、单一链接条件，另带源件的建成时间。
  放开文件锁才向[监看](../../base/crates/host/src/watch.rs)登记。后一件开始时前一件还没登记完，就不拿登记顺序作依据。
  若换用另一临时名，且还没见过这份稿，要求建成时间在上次登记后、本次登记前。依据 Apple stat 的 st_birthtimespec。
  例如先建好两份临时稿再依次改名，不能把第二次新增排到第一次改名后。时间只用来排除可疑情况。放锁列目录时又收到操作，旧名单作废。
- [NT 复查](../../base/crates/nt/src/notify.rs)按成功顺序留每一步。不同文件不能共用名字或文件号。
  同一正名再次保存必须沿用临时名，且确实盖掉上一次的文件号。先对起始名单和各步旧号，再对全部末稿、已消失的临时名和整层其余项。
  任何一处不符就等系统事件。只在整层核对通过后按登记顺序调用原有改名逻辑。
- 先报过的改名按文件号各自等原流确认。再存时只把同一正名的前稿放入已覆盖名单，过滤它在两端的迟到消息。
  仍在的同号文件不滤。缓冲溢出时沿用 Window/watch_room_1 交重扫，仍推进到各份末稿，避免重扫后又报中间稿。
- 只补同进程、同一目录、单层听名字、起始名单完整、文件号递增的情况。仍限 1024 项，所有正名共用 64 稿未确认额度。
  递归、跨进程、混合内容通知、先到部分改名、共用一个临时名给不同文件保存，仍可能等原流。建成时间被改写或时钟跳动会影响排除判断。
  缺文件号、缺末稿一端或旧消息超出保留范围时，仍有漏报或重报风险。

## 实盘和回放

从 158d29c61 开始。[宿主题](../../base/crates/host/src/watch/tests/save.rs)用实际目录、底座改名和 vnode 定时复查。
手动给起始记号，扣住名字消息，先存正文、索引，再存索引、正文、索引。每轮从写入前开始，每 5 毫秒看一次，最多等 1500 毫秒。
两轮结束才送回 15 条原流消息。修前 aarch64 的两次读都等到上限，实际系统积压多久没有量。以下是原输出，第三行截到首次索引改名。

~~~text
同目录 2 稿 1538 毫秒 []
同目录 3 稿 1521 毫秒 []
多文件原流到 ["1:稿.tmp", "2:正文", "4:稿.tmp", "5:正文", "2:正文", "1:x.tmp", "2:index", "4:x.tmp", "5:index",
~~~

[NT 回放](../../base/crates/nt/src/notify/tests/save.rs)将每份文件的临时名改走、旧文件删除、新正名到达按三种先后排列。
两份交错有 20 种，六条之间有 32 种分批，共 3 × 3 × 20 × 32 = 5760 组。每批核对没有重报，末尾再用一次临时名。
另核先建两稿、同号、同名、整层不符、短缓冲、64 份占满后释放一份再逆序确认。旧的同名连存 2916 组一并复测。

两架构各五轮调试构建，KEAINIE_BASE_TEST_LOCAL_VOLUME=1。每轮都在手动送回名字消息之前收到 8 条和 12 条，放行后无重报。
耗时包含创建、改名、等定时复查和取通知，不能据此推算真实编辑器的刷新时间。

| 架构 | 连存几稿 | 五轮耗时（毫秒） | 中位数（毫秒） |
| --- | ---: | --- | ---: |
| aarch64 | 2 | 699、725、752、701、738 | 725 |
| aarch64 | 3 | 772、767、733、685、665 | 733 |
| x86_64 | 2 | 636、785、691、743、712 | 712 |
| x86_64 | 3 | 751、765、725、744、711 | 744 |

~~~text
同目录 2 稿 699 毫秒 ["1:稿.tmp", "2:正文", "4:稿.tmp", "5:正文", "1:x.tmp", "2:index", "4:x.tmp", "5:index"]
同目录 3 稿 772 毫秒 ["1:x.tmp", "2:index", "4:x.tmp", "5:index", "1:稿.tmp", "2:正文", "4:稿.tmp", "5:正文", "1:x.tmp", "2:index", "4:x.tmp", "5:index"]
多文件原流到 []
~~~

每架构 NT 的 notify:: 84 项通过。宿主选 save、mark、handover 以及连续改名、延迟、目录句柄、旧消息和起始序号，18 项通过，跳过 4 项真流和 1 项手动计时。
aarch64 另加 closing_sends_every_request_to_the_port 时，Watch::start 返回 None，没走到关闭或交完成端口。与[前次记录](watch-chain.md)一样，具体原因未确定。停在这里，未再启动真实事件流。

~~~text
called `Option::unwrap()` on a `None` value
test result: FAILED. 18 passed; 1 failed; 5 ignored; 0 measured; 1284 filtered out; finished in 17.83s
~~~

## 沙盒外复验

在有 rt、night-tools、两套 MinGW-w64 和 timeout 的独立 APFS 工作树根执行。真流题先扣住 FSEvents，确认补报后放行，再建 next，核对只收到新名字。
另对照 watched.c 的原底，核完按脚本提示清理这轮细账。真实编辑器、跨进程、系统忙时的延迟和[真机分批](questions-for-windows.md#self-d-114b141①)另验。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 SMALL_JOBS=1 SMALL_STRICT=1
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/documents.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
    cd base
    for arch in aarch64 x86_64; do
        args=(--offline --locked -j 3 --target "$arch-apple-darwin" --lib)
        cargo test "${args[@]}" -p base-nt -- --test-threads=1 --nocapture notify::
        cargo test "${args[@]}" -p base-host --no-run
        timeout 55 cargo test "${args[@]}" -p base-host -- --test-threads=1 --nocapture --include-ignored \
            watch::tests::closing_sends_every_request_to_the_port watch::tests::save::
    done
)
bash night-tools/small.sh two-files/watched.c
~~~
