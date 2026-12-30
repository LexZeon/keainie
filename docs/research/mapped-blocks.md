# 旧稿超过 64 KiB 时的共享映射写（B141⑭、B174）

[Server 2025 的两人存盘](../../tools/nt-answers/two-files/save.windows-2025.txt)中，`SV/writing_7_MoveFileEx` 答 `5 wrote=1 doc=later new=new`。
[两人同时另存](../../tools/nt-answers/two-files/race.windows-2025.txt)的读者没看到空名或半稿。[dragreal 的 Enter](../../tools/nt-answers/dragreal/windows-2025.tsv)已拿到拖入的文件表。
沿用[普通覆盖](cover-mapped.md)、[打印选址和目录移开](early-mapped.md)、[交出拖入稿](drop-mapped.md)和[输出稿清理](output-cleanup.md)的时点。
Mac 写者不在底座的共享表里。这里补的是 Mac 上的保护措施，不改变 Windows 的共享规则、状态码或显式 POSIX 覆盖。

## 差一个字节

按 Apple mmap(2)、kqueue(2)、pread(2)，旧稿的 MAP_SHARED 映射改一个字节，没调 msync 时，原描述符可以读到它，写入事件、长度和时间却可能没变。
旧稿从 65536 增到 65537 字节，底座就不看正文了。普通覆盖后，旧句柄仍能读到 9，却找不到有这个字节的副本。拖入后收件人改过的原件也会被清理。

起点 705ac3e7a，Apple 芯片 Mac，调试版，无头、单显示器、虚拟打印。测试线程事先建好映射，在指定时点经映射写，检查时一直不刷回。
下表每格是出错组数。只列新增长度，不按此推算日常概率。

| 入口和时点 | 组数 | aarch64 修前 | aarch64 定稿 | x86_64 定稿 |
|---|---:|---:|---:|---:|
| 普通改名、刚开即改、硬链接、打印，各在覆盖前后改 | 32 | 32 | 0 | 0 |
| 打印开始后或写完临时稿后，含另名 | 8 | 8 | 0 | 0 |
| 目录盖文件，同目录或跨目录的四个时点 | 16 | 16 | 0 | 0 |
| 拖入交付后、移开前、移开后原名被占、未改，正常和凭据两路 | 24 | 18 | 0 | 0 |

- [四种覆盖](../../base/crates/host/src/files/moves/draft/mapped.rs)按长度和偏移取 65537/65536、131072/65535、196609/131072、1048576/1048575。覆盖后那组还换走目录，预排克隆答 ENOTSUP，验抄正文。正名是完整新稿，二号不动，三号是改过的副本，别的目录没有误收。
- [选址和目录](../../base/crates/host/src/files/moves/draft/mapped/early.rs)加 65537/65536 和 262144/131071。打印必须拒绝，重选可以再交。目录覆盖要能在三号取回同一文件号的原件。
- [拖入](../../base/crates/host/src/files/remains/late.rs)取 65537/0、131072/65536、1048576/1048575。直接调用正常清理和凭据清理，六组未改都应收走。另验[输出临时稿](../../base/crates/host/src/files/remains/late/output.rs)移开前后写末字节、无改写、空稿和超限稿。

## 怎样比

Apple fstat(2)、fstatfs(2)、openat(2)。[读取](../../base/crates/host/src/files/moves/writes.rs)仍限可读的本地普通文件，排除云端占位。上限选 1 MiB，让常见的几百 KiB 稿件也能核对，同时限制持锁读量。这个大小是本项目的取舍。

1. 改名、硬链接、目录覆盖和临时稿清理短时间留一份原文。复核按 64 KiB 分块逐字节比较，最后多问一个字节。少读、出错、追加都不能认成原稿。仍用相同描述符，不移动文件位置。普通覆盖没有事件且旧稿失去最后一个名字，放锁后再比，有变化仍走原目录的克隆或抄写。
2. 据 DOC_INFO_1、EndDocPrinter，打印选址与交付可能隔很久。选址时 64 KiB 以内照旧保留原文，更大的只留长度和 64 位校验值。交付前按相同块界再算，不同就停。成功后发现改写仍尝试留副本。
3. [拖入凭据](../../base/crates/host/src/files/remains.rs)照 [ADR 0353](../adr/0353-first-hour.md) 记 d1 和八项，内存和重开共用。每 64 KiB 向同一个 DefaultHasher 写一次，末块只写实际长度。原来一块以内的算法不变。清理时先按交付校验值认稿，再逐字节比移开前后。旧八项缺校验值的范围扩大了，升级后会多留这些稿。旧版按原界限处理新凭据，超出它的界限却带校验值的也不会认领。
4. 一次短期比对最多暂用 1 MiB 原文和 65537 字节读缓冲，不含分配器、文件系统缓存和留副本。最初读正文可能改变访问时间。当时普通覆盖起初读不到仍靠监听（[后来已改](cover-reading.md)），打印选址和目录移开能打开却读错时停止。另测只写、改长度、块首尾、文件位置、旧八项凭据和按块独立生成的新凭据。

## 代价

aarch64 未优化，[刚打开即改名覆盖](../../base/crates/host/src/files/moves/draft.rs)只量改名调用。修前与定稿交替六对，每对先修前再定稿。每轮七批取中位，64 KiB 以内每批 100 次，以上每批 5 次。表中为六轮中位，单位微秒，热文件。第一版给所有新增长度都算两遍校验值，1 MiB 单轮 4422.73 微秒，因此改为短期直接比正文。

| 旧稿字节 | 修前 | 定稿 |
|---:|---:|---:|
| 3 | 101.68 | 101.27 |
| 65536 | 111.51 | 111.24 |
| 65537 | 95.03 | 112.77 |
| 262144 | 96.16 | 158.94 |
| 1048576 | 153.93 | 344.81 |
| 1048577 | 144.06 | 136.69 |

增长来自多读旧稿。上限外仍不比正文，计时波动不作提速结论。没量真实打印、批量拖入、冷读或发行版。

## 沙盒外复测

在有离线依赖和 rt 的独立 Mac 验收树根运行。脚本还包括本轮跳过的两项预设进程号探测和一项调用系统 true 的恢复题。

~~~bash
set -euo pipefail
unset KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OUTPUT_CHILD KEAINIE_TEST_DROP_CLEANUP
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/mapped-blocks.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$TMPDIR" "$KEAINIE_BASE_TRASH_TEST"
cargo fmt --all --check
cd base
cargo fmt --all --check
for arch in aarch64 x86_64; do
    export KEAINIE_HOME="$work/home-$arch" KEAINIE_BASE_HOME="$work/home-$arch/base"
    mkdir -p "$KEAINIE_BASE_HOME"
    export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER="env HOME=$KEAINIE_HOME"
    export CARGO_TARGET_X86_64_APPLE_DARWIN_RUNNER="$CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER"
    args=(--offline --locked -j 3 --target "$arch-apple-darwin")
    cargo build "${args[@]}" -p base-host
    cargo clippy "${args[@]}" --all-targets -- -D warnings
    cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --include-ignored --nocapture \
        files::remains:: calls::file_drop:: files::moves:: files::tests::cover_check:: print::
    cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 file::tests:: share::tests:: clipboard::
done
~~~

手测另用可丢弃的 65537 字节、1 MiB 和超出一字节的稿。在应用中选好打印路径，或按[拖入手测](drop.md#沙盒外手测)交出文件。让独立写者改共享映射中间一字节，保持映射不刷回。核对范围内的打印拒绝及重选、拖入稿在正常退出或意外退出再开后的去留，另验外盘和云端。不要拿唯一一份文件做测试。

本轮只在同进程定点改映射。超过 1 MiB、只写、首次取样前、读到一半或最后核对后再写或换件仍可能丢稿。校验值可能碰撞，盘满或无法克隆、无法另存时也不保证能保住副本。真实应用、跨进程映射、强退、断电、盘满和外盘未验。
