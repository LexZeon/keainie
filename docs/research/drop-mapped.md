# 拖入的临时文件经共享映射改写后，清理时保住原稿（B174）

Server 2025 [dragreal](../../tools/nt-answers/dragreal/windows-2025.tsv) 的 `Enter ole` 和 `Enter refuse` 都已有 `files=2`，接下来拒收也一样。
按 [ADR 0353](../adr/0353-first-hour.md)，Mac 文件承诺每兑现一件就登记一件，松手才落盘的图片在写完时登记。程序改过的文件留在环境的临时目录。
本次只修宿主清理，不改变 Windows 接口，也不动直接从访达交给程序的已有文件。

## 什么时候会丢

[八项记录](drop-cleanup.md)能辨认改名、换件和多数写入。[移开后复核](drop-late.md)还用 kqueue 听改写、追加和属性变化。
但编辑器用 MAP_SHARED 改一个字节后还没有刷盘，原描述符已能读到变化，时间、长度和监听都可能没变。
若按[存盘覆盖](cover-mapped.md)的办法到清理前才取原文，已经写进去的内容就会被当作原稿。

1. 按 Apple openat(2)、fstat(2)、fstatfs(2)、pread(2)，在[登记](../../base/crates/host/src/calls/file_drop/content.rs)时核对文件身份、单名、归属和八项记录。
   对本地 1～65536 字节普通稿，用只读、不跟链接的描述符读原文。沿用覆盖存盘的上限，避免拖入大图时把整图再读一遍。遇到 SF_DATALESS 不为校验读正文。
2. [凭据](../../base/crates/host/src/files/remains.rs)和内存共用交付时的 64 位校验值。Rust DefaultHasher 对原字节调用一次 write，结果写在八个十进制数前面，格式为 `d1:`、16 位十六进制和一个空格。正文不进凭据，写到一半也不会留下能当作旧八项的开头。三个字段的目录、打印和套接字凭据，六个字段的通知图标凭据都不变。
3. 正常退出和下次启动都先认八项，在原目录[开始监听](../../base/crates/host/src/files/moves/writes.rs)后再从同一描述符取正文。校验值不符就不动原名。
   [独占移开](../../base/crates/host/src/files/moves.rs)后仍核对写入、长度和时间，并逐字节读回。比完再查临时名的归属、权限、文件号和链接数。改过就尝试放回，原名又有人用时按原规矩另取编号。没加第二次移动。
4. 小稿读不到、旧八项没有校验值、校验算法换版后值不同，均留稿。旧程序读不懂新前缀，也会留下文件和凭据。空文件和超过上限的仍按原八项收。小稿最多暂用 65536 和 65537 字节各一块，不把所有拖入稿的内容留到退出。

## 实盘回放

起点 1c6393fd1。用[同线程定点题](../../base/crates/host/src/files/remains/late.rs)实际建文件，记凭据后由收件人建共享映射，不调 msync，清理完再撤映射。正常退出走 DropGuard::discard，重开直接走 collect。下表每格六组，长度和写入偏移分别是 1/0、4097/4096、16385/16384、65536/0、65536/32768、65536/65535。每组核对目录项数、原文件号和完整正文。占名时同时核正名为 mine、二号为 busy、三号是改过的原件。错数只代表这些时点。

| 清理路径 | 交付后即写 | 移开前才写 | 移开后才写 | 移开后写且正名被占 | 不写 |
| --- | ---: | ---: | ---: | ---: | ---: |
| aarch64 修前正常退出 | 6 | 6 | 6 | 6 | 0 |
| aarch64 修前重开 | 6 | 6 | 6 | 6 | 0 |
| 定稿两架构各自正常退出 | 0 | 0 | 0 | 0 | 0 |
| 定稿两架构各自重开 | 0 | 0 | 0 | 0 | 0 |

另测 0、1、65536、65537 字节，0200 只写稿，旧六项、旧八项、更换校验值、八个数逐个改末位、未知版本、无效数字和逐字节截短。原有另存、改权限、链接、同名目录换件等 48 组也复跑。

## 清理未改小稿的代价

aarch64 未优化宿主单测，同一工作树修前后两个测试程序交替跑六对，偶数轮先跑定稿。每轮七批，每批 100 份四字节文件，取每份平均纳秒的中位数。正常退出不计撤凭据，重开计读凭据和撤凭据。登记、建文件和查原主都不计入。

| 路径 | 修前六轮 | 定稿六轮 | 六轮中位微秒 |
| --- | --- | --- | --- |
| 正常 | 174918、156677、173813、174840、170620、176959 | 179460、167380、181561、186852、235786、183170 | 174.33 → 182.37 |
| 重开 | 273279、256955、259627、268876、376917、265516 | 280664、259227、271874、290944、414997、288392 | 267.20 → 284.53 |

交付多读一次正文，清理最多再读两次，可能改变访问时间。没有量真实软件、冷读或大批图片的交付延迟。校验值有碰撞可能。首次取样前、读到一半或最终核对后才写入，临时名最后又换件，大稿未刷写，仍可能漏掉。中断、盘满、外盘和云端占位未实测。

## 沙盒外复测

在有 rt 和离线依赖的独立 Mac 验收树根执行。含检查预设进程号的两项和会启动系统 true 的恢复题。旧有父子题只验证退出重开，映射时序在同一进程复现。

~~~bash
set -euo pipefail
unset KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/drop-mapped.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$TMPDIR" "$KEAINIE_BASE_TRASH_TEST"
cd base
for arch in aarch64 x86_64; do
    export KEAINIE_HOME="$work/home-$arch" KEAINIE_BASE_HOME="$work/home-$arch/base"
    mkdir -p "$KEAINIE_BASE_HOME"
    export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER="env HOME=$KEAINIE_HOME"
    export CARGO_TARGET_X86_64_APPLE_DARWIN_RUNNER="$CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER"
    args=(--offline --locked -j 3 --target "$arch-apple-darwin")
    cargo clippy "${args[@]}" --all-targets -- -D warnings
    cargo test "${args[@]}" -p base-host --lib -- --test-threads=1 --include-ignored --nocapture \
        files::remains:: calls::file_drop:: files::moves::
    cargo test "${args[@]}" -p base-nt --lib -- --test-threads=1 file::tests:: share::tests:: clipboard::
done
~~~

另按[拖放手测](drop.md#沙盒外手测)用测试环境将文件承诺交给实际程序。保留一份未改稿，另一份让独立写者经共享映射改动首尾并保持打开，分别验正常退出及意外退出后重开。核对环境的 Temp/Drop-… 内保留改稿，未改稿清走。另验外盘、云端和卷满时留稿情况。
