# 覆盖存盘，卷不支持克隆时留住正文（B141⑭、B174）

Windows Server 2025 的[两人存盘](../../tools/nt-answers/two-files/race.windows-2025.txt)和[换目录](../../tools/nt-answers/swap/windows-2025.tsv)有这几行。

~~~text
RC/saving_together_MoveFileEx	gone=0 torn=0 left=1
RC/saving_together_handle	gone=0 torn=0 left=1
Swap/a_thread/hard_link	0
~~~

正名不能空，不能给人读到半稿。答卷没有规定 Mac 上怎样留副本。沿用[改名规矩 2](../../base/crates/host/src/files/moves.rs)、
[编号副本](save-copies.md)和 [ADR 0371](../adr/0371-cover-parent.md)。交付成功后不再动正名，补救失败也不能叫程序重交。

## 哪一份会丢

[临时名被替换](cover-draft.md)时，正名可能已经是另一位作者的新稿。[在覆盖时写旧稿](cover-writes.md)时，
原稿也可能刚收到新内容。这两种情况，底座原来从还开着的旧稿克隆一份。卷答 ENOTSUP，最后一个描述符关了，没有其他名字的文件就找不回了。

按 Apple clonefile(2)、openat(2)、pread(2)、pwrite(2)、fstatat(2)、renameatx_np(2)，只在克隆答不支持时做以下几步。

1. 改名、硬链接和[虚拟打印](../../base/crates/host/src/files/output.rs)沿用同一个判断。留下原文件和目标目录的描述符，登记完新名字，放开文件表、名字和共享锁再抄。没有固定文件号的盘仍沿用原来的限制。
2. [留正文](../../base/crates/host/src/files/moves/rescue.rs)只从能读的普通文件取。以稿.pdf 为例，先在原目录独占建「稿.pdf (2).partial」，不跟链接，申请权限 0600。
   依 [ADR 0060](../adr/0060-archive-quarantine-and-space.md) 和 Apple fgetxattr(2)、fsetxattr(2)，有下载标记先原样带上。不复制原来的执行权、其他扩展属性、时间或访问控制表。
3. 开始时量一次长度，每次最多 64 KiB。全零的中间块跳过，最后一块照写。同步后另拿一块缓冲逐字节核对两份，另查原件的变化时间、长度和副本的链接数。
4. 按已核对的文件号和变化时间重认草稿，独占改名为「稿 (2).pdf」。有重名再试三号，每次都重认。两种名字分别避让，不覆盖原有的文件或链接。
   盘满、复制中断、改稿、不能独占改名时可能留下 .partial，里面可能只有一部分。不要拿它直接盖正名。

## 同一时刻换稿

起点 576c314ae。沿用[四路宿主题](../../base/crates/host/src/files/moves/draft.rs)，仅在本线程让克隆答 ENOTSUP。另跑原来的克隆对照。
普通改名、刚开即改、建硬链接各 32 组，覆盖前换临时名或覆盖后另存正名、换不换父目录、有无旧稿别名、写不写旧稿、源和目标同目录或分开。
打印稿总在目标目录，虚拟 RAW 作业 16 组。核对所有文件的内容、文件号和目录项数。普通改名发现确实盖错，即使有别名也按老规矩留副本。
修前 50 组少了预期副本，逐条数输出，42 组没有别名，8 组仍能通过另一个硬链接找到旧稿。这里的比例不代表实际存盘时的发生率。

~~~text
修前 aarch64
不能克隆 32、32、32、16 组，错 [20, 12, 12, 6]
修后 aarch64、x86_64 各一轮
不能克隆 32、32、32、16 组，错 [0, 0, 0, 0]
~~~

另验 255 字节原名、二至一百号全占、候选名被符号链接占用、独占改名不可用、尾块改写、截短、追加、草稿被换或另有硬链接。
0、1、65535、65536、65537、196609 字节逐字读回，含中间全零块，核下载标记、权限和原读指针。
克隆答 EIO、ENOSPC 或 EACCES 不改走复制。只写描述符、目录、链接本身、未固定目录都不另存。

根和底座均过格式及两种架构的全目标 Clippy 禁警告。两种架构的底座分别编译，宿主按改名、共享、监看凭据、输出和打印筛选，两边各得到下面的结果。
九项忽略中八项计时、一项虚拟 PDF 内存另跑。NT 取文件和共享两组。最后两线程同跑换稿和救稿题，每种架构三轮，略过已单测的计时。

~~~text
test result: ok. 248 passed; 0 failed; 9 ignored
test result: ok. 8 passed; 0 failed; 0 ignored
test result: ok. 1 passed; 0 failed; 0 ignored
test result: ok. 21 passed; 0 failed; 0 ignored
test result: ok. 12 passed; 0 failed; 1 ignored
~~~

## 正常交付的开销

本机 aarch64 调试版，修前和修后各一轮七批的中位数，单位为纳秒。普通路径未预排克隆失败。

| 每次 | 修前 | 修后 |
|---|---:|---:|
| 刚打开就改名覆盖 | 93010 | 94917 |
| 硬链接覆盖 | 854597 | 891286 |
| 虚拟打印覆盖 | 3943849 | 2717043 |

轮间有波动，不能据此说打印变快。补救时要读两遍原件，写、同步和读回一遍副本。大文件和稀疏文件仍可能等很久。

## 复跑

本轮只在同一进程内预排，真实外盘、跨进程、断电、盘满、应用存盘和客体卷未验。仍可能漏掉未刷出的映射写、最后核对后的换件或写入。
副本核对无法保证读到某一刻的完整快照。下载标记取不到或写不上、目录消失、只写权限等都可能没有可用副本。

在沙盒外有配套 rt、两套 MinGW-w64 和 timeout 的独立 Mac 树根跑。前半段可在支持固定文件号、硬链接和独占改名但不支持克隆的测试卷另跑，
看没有预排错误的四种换稿对照。后半段在 APFS 跑，核对客体的跨进程改名、存盘和虚拟打印，旧题还会起系统的 true。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/cover-copy.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/trash" "$work/bin"
for arch in aarch64 x86_64; do
    cargo test --manifest-path base/Cargo.toml --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
        --test-threads=1 --nocapture files::moves::draft:: files::moves::rescue::
done
cargo test --manifest-path base/Cargo.toml --locked -j 3 --target aarch64-apple-darwin -p base-host --lib -- \
    --test-threads=1 what_a_dead_process_left_aside_goes_back
cargo build --manifest-path base/Cargo.toml --locked -j 3 --target x86_64-apple-darwin -p base-host
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$PWD/rt" "$work/small" \
    rename.c swap.c two-files/save.c two-files/race.c print.c
~~~
