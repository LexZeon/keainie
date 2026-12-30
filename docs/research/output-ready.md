# 打印和拖出文件，交付前临时稿被换掉（B174）

微软 DOC_INFO_1 的 pOutputFile、EndDocPrinter 和 Apple NSFilePromiseProviderDelegate 都把选定位置与交付文件分开。
按 [ADR 0334](../adr/0334-base-print.md) 和[拖出约定](drop.md#从-windows-拖出)，写完、同步以后才改名。
不能把半稿交给访达，指定文件写不成也不能改投打印队列。
Server 2025 的[存盘题](../../tools/nt-answers/two-files/save.windows-2025.txt)区分开着的原件和新搬入的同名文件，
[并发题](../../tools/nt-answers/two-files/race.windows-2025.txt)检查正名是否完整。

~~~text
SV/own_open_deleted_other_moved_in	0,0 a=y
RC/saving_together_MoveFileEx	gone=0 torn=0 left=1
~~~

这些题没有规定 Mac 上怎样保管隐藏稿。本轮沿用[原目录](print-folder.md)、[输出残稿](output-cleanup.md)和[回读旧稿](cover-reading.md)的做法，没新增 Windows 错误码。

## 从写完到改名

起点 ac219d8ca。以打印到已有的稿.pdf 为例。原来先核对目录和临时稿的文件号，再从头读一遍旧稿。
在读第一块以后把临时名换成符号链接，结束作业仍答成功。稿.pdf 变成了链接，连原来的正文也不在正名上了。
只改隐藏稿正文时文件号不变，连新建文件和拖出都可能交付错误的内容。交付因另一件事失败时，重新取当下状态清理，还可能删掉刚改过的内容。

1. 按 Apple openat(2)、fstat(2)、pread(2)、fsync(2)，[输出](../../base/crates/host/src/files/output.rs)在原目录独占建读写稿，申请权限 0600。原目标的权限要求不变。
   写者返回成功、同步以前，记录写句柄所指的普通文件，要求只有一个名字。本地 1 字节到 1 MiB 的稿另留原文，沿用[正文比对](../../base/crates/host/src/files/moves/writes.rs)，不移动写指针。
2. Apple mmap(2)、kqueue(2)、fstatat(2)、renameatx_np(2)。覆盖时先读旧稿，再比临时稿，随后才核对目录、临时名、旧稿写入事件和正名。新建只比临时稿、认目录和临时名，再独占改名。
   临时名要核对设备号、文件号、单名、状态变动时间、权限、归属、长度和写入时间。未刷的映射写可能只改正文。覆盖仍在原有共享检查内，写稿回调在加锁前就结束。
3. Apple unlinkat(2)、[ADR 0353](../adr/0353-first-hour.md)。写完以后交付失败，[清理](../../base/crates/host/src/files/remains.rs)借用拖入稿的八项和正文校验值，移开前后都查。拿不准的留在隐藏名上。只在清理时算校验值，凭据格式未改。中途停笔和重开清理没有写完的样本，仍沿用原办法。

## 实盘预排

[宿主题](../../base/crates/host/src/files/output/tests.rs)只在本线程安排另一位写者。虚拟打印从选址到结束作业传七字节 RAW。拖出调用实际的写文件入口，未启动访达。
每行九种动作各三次，分别是只读、换入普通稿、换入符号链接、添硬链接、换目录、把目录换成指回原处的链接、等长改写并还原时间、截短和共享映射改末字节。
覆盖时旧稿及拖出时新稿分别用 7、65537、1048576 字节。新建打印三次均为七字节。只读应成功，其余应失败。核正名、原件文件号、二号、隐藏稿、换入目录和目录项数。失败后从真实位置重试，核改稿仍在。

| 动手的时点和入口 | 每行组数 | aarch64 修前错 | aarch64 修后错 | x86_64 修后错 |
|---|---:|---:|---:|---:|
| 读完旧稿首块，打印覆盖 | 27 | 24 | 0 | 0 |
| 同步后，打印覆盖 | 27 | 12 | 0 | 0 |
| 同步后，打印新建 | 27 | 12 | 0 | 0 |
| 同步后，拖出新建 | 27 | 12 | 0 | 0 |

另让另一位写者先存正名，临时稿也被改过或只被读过。覆盖和新建各五组，查原件和残稿。两架构分别随宿主相关测试跑过，又各单跑三轮，输出如下。

~~~text
两稿都动过及只读对照共 10 组
读旧稿时、同步后覆盖、新建、拖出各 27 组，错 [0, 0, 0, 0]
~~~

## 代价和边界

aarch64 未优化，修前、修后交替四对，每对调换先后。每轮七批每批十次，先取批均值的中位数，再取四轮中位，单位毫秒。
计时含选址、写入、同步、检查和交付。覆盖时两稿同长。新建用空名，不计删稿时间。第一次计时夹具在覆盖后留下同名文件，新建报 AlreadyExists，修正后两版重测。
临时稿在交付期间最多多留 1 MiB 原文，回读缓冲至多 65537 字节。覆盖时持锁期间也要读临时稿，未量多进程等待。

| 字节 | 覆盖修前 | 覆盖修后 | 新建修前 | 新建修后 |
|---:|---:|---:|---:|---:|
| 7 | 2.715 | 2.680 | 2.930 | 2.669 |
| 65537 | 3.597 | 3.613 | 2.918 | 2.946 |
| 1048576 | 9.746 | 9.939 | 2.798 | 3.063 |

1 MiB 新建四轮修前为 2.691、2.781、2.815、3.538，修后为 2.926、3.548、2.920、3.201。波动较大，不能从小稿数字推断提速。
写者返回前或取样时已经混入的内容、超过上限或非本地稿的无事件映射写、已读块再被映射改写、最后核对到改名间再换件仍可能漏掉。读盘出错、身份有疑问或清理失败可能留下隐藏稿。未验断电、盘满、真实外盘、真实应用和进程间争用。

## 沙盒外复验

在带 rt、离线依赖、timeout 和两套 MinGW-w64 的独立 Mac 验收树根运行。下面包括三项本轮略过的宿主题，两项查预设进程号，一项调用系统 true。
普通构建会打开系统卷查文件号是否固定，单测的 KEAINIE_BASE_TEST_LOCAL_VOLUME 对它无效，所以客体题也留在这里。最后三列是题名、对上的行数和底。

~~~bash
set -euo pipefail
unset KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OUTPUT_CHILD KEAINIE_TEST_DROP_CLEANUP
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/output-ready.XXXXXXXX")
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
        cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --include-ignored --nocapture \
            files::output:: files::remains:: files::moves:: files::tests::cover_check:: calls::file_drop:: print::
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
    print.c rename.c two-files/save.c
expected=$(awk -F '\t' '$1=="print.c" || $1=="rename.c" || $1=="two-files/save.c" {n++} END {print n}' tools/nt-answers/small.txt)
awk -v n="$expected" 'NF!=3 || $2 !~ /^[0-9]+$/ || $2<$3 {bad=1} END {exit bad || !NR || NR!=n}' "$work/small/scores.tsv"
~~~

另在可丢弃的测试目录里用虚拟打印输出文件，或从 Windows 程序拖出虚拟文件。用另一个进程在写完后、交付前改隐藏稿或替换它，
核对目标和被改过的隐藏稿都在。再选同一目标重试，检查前次改稿未被清掉。真实并发没有固定停点，单次成功不能证明没有空当。
