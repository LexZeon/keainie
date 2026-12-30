# 读回旧稿时，写者又改了已经读过的部分（B141⑭、B174）

Server 2025 的[并发存盘卷](../../tools/nt-answers/two-files/race.windows-2025.txt)要求正名一直在，读不到半稿。
[写句柄卷](../../tools/nt-answers/two-files/save.windows-2025.txt)区分普通移动和显式 POSIX。
[硬链接卷](../../tools/nt-answers/windows/windows-2025.tsv)的 link_open_target_replace 在目标开着时答 C0000022。
这些答卷没规定 Mac 上另一个程序写着旧稿时怎样救稿。沿用[改名规矩 2、3](../../base/crates/host/src/files/moves.rs)和 [ADR 0371](../adr/0371-cover-parent.md)，
成功交付后绝不搬走正名。还没删除的原件能放回就放回，原名已占时另留编号副本。

## 怎样漏掉

按 Apple pread(2)、pwrite(2)、kqueue(2)，预先打开的写句柄在改名后仍可写原文件。例子中的两个程序在同一进程内按次序模拟。

1. 先打开旧稿，编辑器把新稿改成正名。旧稿只剩开着的描述符。
2. 底座查旧稿，没收到写入事件。放开名字锁后，开始按 64 KiB 一块[读回正文](mapped-blocks.md)。
3. 第一块刚读进缓冲区，另一个写者就从头写入三个字节，恢复原来的写入时间。内存里那一块仍然和原文相同。
4. 原来的监听已经结束，逐块比完就关文件。正名是新稿，刚才写的三个字节没有一个名字可以找回。目录盖文件、拖入和输出清理虽然还开着监听，最后一次收事件也在比正文之前。

[改过的监听](../../base/crates/host/src/files/moves/writes.rs)在覆盖后沿用原队列、文件和原文。已经认过源改名，放锁前清掉借来的源描述符编号。
读完后再查旧稿的长度和写入时间，用零超时收旧稿事件。放锁后再存一次造成的源改名不算旧稿写入。读不全、收事件失败也不能断言旧稿没改。
普通覆盖和虚拟打印已经交付，仍从手里的旧文件在原目录尝试克隆，不支持时[抄正文](cover-copy.md)。
目录覆盖、[拖入](drop-mapped.md)和[输出清理](output-cleanup.md)还没删旧文件，同样先比再收事件，发现写入就放回或另存。
据 DOC_INFO_1、EndDocPrinter，打印交付前仍可拒绝作业。拖入依据 [dragreal 的 Enter](../../tools/nt-answers/dragreal/windows-2025.tsv) 和 [ADR 0353](../adr/0353-first-hour.md)，凭据格式不变。

初次读取也有一个空当。已打开可读普通文件，取原文却报错时，原来仍可能继续覆盖。现在与[登记监听失败](cover-watch.md)一样停止，硬链接连临时名也还没建。
此处沿用原来的错误转换。没有打开旧稿的读权限、显式 POSIX、符号链接、非固定文件号卷等原有例外不扩大。

## 定点回放

起点 6292cce98。Apple 芯片 Mac，调试版，单线程，无头，单显示器，虚拟打印。每次都在本轮临时家内操作。
[首块题](../../base/crates/host/src/files/moves/aside_writes/reading.rs)在首次 read_at 成功后、检查读回的字节前做预排的实盘操作，不靠调度碰时机。
[初读失败题](../../base/crates/host/src/files/moves/aside_writes/unwatched.rs)在本线程让取正文一次答 EIO，核对两头文件号、内容、链接数和原打开名，原句柄再试一次。
表中只计指定时点的出错组数，不能推算日常丢稿概率。

| 情形 | 组数 | aarch64 修前 | aarch64 修后 | x86_64 修后 |
|---|---:|---:|---:|---:|
| 普通改名、刚开即改、硬链接 | 60 | 48 | 0 | 0 |
| 目录盖文件 | 9 | 6 | 0 | 0 |
| 拖入、输出清理 | 24 | 18 | 0 | 0 |
| 打印交付前、交付后 | 15 | 8 | 0 | 0 |
| 初读报错，改名和硬链接 | 8 | 8 | 0 | 0 |

- 三路覆盖分同目录和跨目录，各验实机克隆和模拟 ENOTSUP。三字节旧稿分别只读、改写、改写再还原时间、追加、截短。虚拟打印交付前五组原本就过，交付后还测换父目录。首次打印夹具在拒绝交付时误以为已换目录，修正后重跑才计入表。
- 目录和清理取 65536、65537、1048576 字节，读完第一块改前三个字节。清理还测原名被占，二号已有文件，三号取回相同文件号和完整正文。
- 另验放锁后又存一稿，取 65537 和 1048576 字节，源描述符保持或关闭，旧稿只读或改写后还原时间。只读不该另存。改写时第一稿、第二稿和改写的旧稿都得能按名读回。

两架构定稿各有以下输出。宿主的 10 项手动测试另跑。NT 的一项为发行版 TIFF 计时，未跑。

~~~text
读过旧稿后，三路覆盖各 20 组，错 [0, 0, 0]
读过首块后，目录、拖入、输出 9、12、12 组，错 [0, 0, 0]
打印交付前、后 5、10 组，错 [0, 0]
初读失败，改名、硬链接各 4 组，错 [0, 0]
放锁后又存一稿共 8 组
test result: ok. 242 passed; 0 failed; 10 ignored
test result: ok. 10 passed; 0 failed; 0 ignored
test result: ok. 56 passed; 0 failed; 1 ignored
~~~

## 代价

aarch64 未优化，修前、修后依次交替四对。同一版每轮取七批中位，再取四轮中位，单位微秒。刚开即改只计改名，64 KiB 及以下每批 100 次，更大时每批 5 次。
目录和虚拟打印用 64 KiB 原稿，每批 30 次。两版都编入同一个测试停点，未安排写者。

| 场景 | 修前 | 修后 |
|---|---:|---:|
| 刚开即改，3 字节 | 109.46 | 125.06 |
| 65536 字节 | 122.16 | 133.39 |
| 65537 字节 | 124.35 | 128.92 |
| 262144 字节 | 169.60 | 184.43 |
| 1048576 字节 | 396.14 | 408.94 |
| 1048577 字节 | 176.68 | 175.12 |
| 目录覆盖 | 343.18 | 348.25 |
| 虚拟打印 | 2617.62 | 2632.41 |

普通覆盖会把队列多留到放锁后比完正文，再查一次文件状态并收事件。上限外仍不读正文。各轮有波动，未量发行版和冷读。

## 复验范围

本轮只在同进程预排写入，初读错误和克隆不支持由夹具模拟。未验真实介质故障、跨进程并发、真实应用、外盘和断电。
没有写入通知且时间、长度不变的共享映射写，如果改的是已经读过的区域，仍可能漏掉。超过 1 MiB、只写、最后一次检查后换件或写入，以及无法另存时仍可能丢稿。

在有 rt、离线依赖、timeout 和两套 MinGW-w64 的独立 Mac 验收树根跑下段。沙盒内只跑相关单测，略过两项查预设进程号和一项调用系统 true 的旧题。
普通构建会打开系统卷查能力，KEAINIE_BASE_TEST_LOCAL_VOLUME 只在单测生效，客体留给外验。小题最后三列依次为题名、匹配行数和验收下限。

~~~bash
set -euo pipefail
unset KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OUTPUT_CHILD KEAINIE_TEST_DROP_CLEANUP
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/cover-reading.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$TMPDIR" "$KEAINIE_BASE_TRASH_TEST" "$work/bin"
(
    cd base
    for arch in aarch64 x86_64; do
        export KEAINIE_HOME="$work/home-$arch" KEAINIE_BASE_HOME="$work/home-$arch/base"
        mkdir -p "$KEAINIE_BASE_HOME"
        export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER="env HOME=$KEAINIE_HOME"
        export CARGO_TARGET_X86_64_APPLE_DARWIN_RUNNER="$CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER"
        args=(--offline --locked -j 3 --target "$arch-apple-darwin")
        cargo build "${args[@]}" -p base-host
        cargo clippy "${args[@]}" --all-targets -- -D warnings
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --nocapture --include-ignored \
            files::remains:: calls::file_drop:: files::moves:: files::tests::cover_check:: print::
        cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 file::tests:: share::tests:: clipboard::
    done
)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
driver=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$driver"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${driver%/*}"/*.so "$work/bin/"
export KEAINIE_HOME="$work/guest"
mkdir "$KEAINIE_HOME"
SMALL_COUNT=1 SMALL_STRICT=1 SMALL_JOBS=1 bash tools/nt-answers/small.sh "$work/bin/keainie-base" "$PWD/rt" "$work/small" \
    rename.c two-files/posix.c two-files/corners.c two-files/save.c print.c
awk 'NF != 3 || $2 !~ /^[0-9]+$/ || $2 < $3 {bad=1} END {exit bad || !NR}' "$work/small/scores.tsv"
~~~

另用两份可丢弃的本地稿在两个进程里试。先开着旧稿的写句柄，另一个进程覆盖存盘，前者等长改写旧稿开头再恢复写入时间。
检查正名是不是完整新稿，已有二号副本是否没变，写入落在核对期内且无别名时，检查三号副本的头尾。手测没有固定停点，不用一次结果推算窗口大小。
