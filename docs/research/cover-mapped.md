# 旧稿的共享映射改过一个字节，存盘时怎样留住（B141⑭、B174）

在本地小文件上，覆盖前后用原描述符比正文，能发现没有写入通知、长度和时间也没变的改写。aarch64 的 108 组定点复现里，做错的从 60 组降到 0 组。

## 为什么要看正文

真 Windows Server 2025 的[两人同时存盘](../../tools/nt-answers/two-files/race.windows-2025.txt)要求读者看不到空名和半稿。
[写句柄](../../tools/nt-answers/two-files/save.windows-2025.txt)还区分普通移动和显式 POSIX。以下是原卷。

~~~text
RC/saving_together_MoveFileEx	gone=0 torn=0 left=1
RC/saving_together_handle	gone=0 torn=0 left=1
SV/writing_7_MoveFileEx	5 wrote=1 doc=later new=new
SV/writing_7_posix	0 wrote=1 doc=new
~~~

Mac 写者不在底座的共享表里。按 [ADR 0371](../adr/0371-cover-parent.md) 和[改名规矩 2](../../base/crates/host/src/files/moves.rs)，交付只改一次名，已经盖掉又失去最后一个名字的改稿另存。副本是 Mac 的补救，答卷没有规定副本或映射写冲突的答法。

Apple mmap(2)、msync(2)、kqueue(2)。[上次单测](cover-writes.md)里，改 MAP_SHARED 映射后不刷回，旧描述符已经能读到新内容，却没听到写入，写入时间也没变。
这次拿一个字节的变化来验。正名里的交付稿必须完整，二号文件不许动，旧稿已无别名就得从独立的三号副本逐字节读回。有别名的从别名读回，不多留一份。
按微软 DOC_INFO_1、EndDocPrinter 和[原来的打印交付规矩](print-writes.md)，查完共享、交付前就能发现的变化应停止交付，保住原件。

## 读哪一份

- [监听](../../base/crates/host/src/files/moves/writes.rs)照旧先登记。按 Apple fstat(2)、fstatfs(2)、stat(2) 的 SF_DATALESS 和 pread(2)，只读手里同一份普通文件。限能确定为本地卷、没有云端占位标记、长度 1～65536 字节。起头读不到仍靠原有的事件、长度和时间。只写权限不另开。
- 打印查完共享后多比一次正文。覆盖成功后，有明确写入或盖错证据的照旧补救。没有提示又失去最后一个名字的，留下原描述符和读到的正文，登记好名字，放开锁再读一次。多问一个字节以发现追加。读不全或不一样都尝试在原目录留副本，绝不回头修改正名。按 Apple clonefile(2) 克隆，只有卷不支持时才[抄正文](cover-copy.md)。
- 64 KiB 是本轮给普通存盘定的读量上限，与抄正文的一块一样大。两块缓冲合计最多 131073 字节。改名和硬链接在持锁期间要读第一遍。打印在查共享前读第一遍，锁内再比。读文件可能改变访问时间。没扩大到目录盖文件、拖入稿清理和显式 POSIX。

## 同一进程里的实盘回放

起点 809d7efb1。Apple 芯片 Mac，Rust 1.100.1，未优化，无头单显示器，串行。本轮没查机器型号、系统版本或其他进程负载。
[映射题](../../base/crates/host/src/files/moves/draft/mapped.rs)在交付前开好共享可写映射，改名前最后一次核对后、改名刚返回时各做一轮。打印另有一轮在共享检查结束时改。
文件长度和改写位置分别为 1 和 0、8193 和 4096、65536 和 65535。另名留或不留，走实机克隆或本线程预排 ENOTSUP，其余文件操作实做。
所有核对都在撤映射前完成。以下计数只表示指定时序下的错误组数。

| 入口 | 组数 | aarch64 修前 | 两种架构修后各 |
|---|---:|---:|---:|
| 普通改名 | 24 | 12 | 0 |
| 刚打开即改名 | 24 | 12 | 0 |
| 硬链接覆盖 | 24 | 12 | 0 |
| 虚拟 RAW 打印 | 36 | 24 | 0 |

其中 48 组交付后没留住无名旧稿。还有 12 组打印在共享检查结束时改稿，旧版仍交付，6 组没有另名，6 组有另名。

~~~text
Rename 覆盖前 1 字节偏移 0 另名=false 旧句柄=9 副本=false
未刷映射共 108 组，错 [12, 12, 12, 24]
未刷映射共 108 组，错 [0, 0, 0, 0]
换目录 16 组
~~~

另验 16 组。复核后挪走原目录，原路径换入有同名文件的新目录，写第 16385 个字节。副本只出现在挪走的目录。
边界题另查空文件、65537 字节、换件、只写描述符、追加、截短和文件位置。

两种架构各自的回归结果如下。宿主包括改名、移开、硬链接、监听、先前的克隆补救和虚拟作业。八项手动计时另跑。NT 只跑文件和共享。没跑会起目录外 true 的旧题。

~~~text
test result: ok. 240 passed; 0 failed; 8 ignored
test result: ok. 8 passed; 0 failed; 0 ignored
test result: ok. 21 passed; 0 failed; 0 ignored
~~~

## 正常存盘的开销

aarch64 调试版，[刚开即改](../../base/crates/host/src/files/moves/draft.rs)只量改名这一段。每批 100 次取每次平均纳秒，每轮七批取中位数。修前修后交替六对，偶数轮修后先跑。文件刚写过，没有预排写者。

| 旧稿字节 | 修前六轮 | 修后六轮 | 六轮中位纳秒 |
|---:|---|---|---|
| 3 | 99749、100059、107358、96926、97959、97427 | 102835、106587、105327、101482、104222、100713 | 98854 → 103528.5 |
| 65536 | 98434、102400、109585、98154、98497、97616 | 115637、120530、115452、115333、130323、113867 | 98465.5 → 115544.5 |
| 65537 | 99760、102652、104943、97833、98773、97741 | 104512、99796、99510、100696、98592、101703 | 99266.5 → 100246 |

最初单轮三档为 104729、104947、103362。第一版扩充缓冲、分块比对为 118659、305070、104298。改用直接分配清零缓冲和一次读回后为 96587、106296、90598。上表另量，64 KiB 每次多约 17 微秒。没有量冷读、实际应用或大量并发保存。

## 还要验证

最初读正文前已有的改动、读到一半再改和最终比完才写都可能漏。期间改动再恢复原字节也看不出来。大文件、网络卷、只写文件和没有固定文件号的卷仍有原来的局限。盘满、强退、真正的外盘和云端占位文件均未验。

沙盒外在有 rt、两套 MinGW-w64 和 timeout 的独立 Mac 验收树根执行。先复跑边界和计时，再复用上一轮的外验命令，含新映射题、真父子存盘和虚拟打印。它会跑调用系统 true 的恢复题。客体题只验回归，映射时序仍由宿主单测安排。

~~~bash
set -euo pipefail
(
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
    export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/mapped.XXXXXXXX")
    trap 'rm -r -- "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
    mkdir "$KEAINIE_HOME" "$work/trash"
    cd base
    for arch in aarch64 x86_64; do
        cargo test --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
            --test-threads=1 --include-ignored --nocapture moves::writes:: moves::draft::fresh_cost
    done
)
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/cover-copy.md | sed '1d;$d' | bash
~~~
