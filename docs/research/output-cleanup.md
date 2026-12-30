# 打印和拖出失败后，清理隐藏残稿时换件（B174）

微软 DOC_INFO_1 的 pOutputFile、EndDocPrinter 和 Apple NSFilePromiseProviderDelegate 分开指定目标和写完文件。
按 [ADR 0334](../adr/0334-base-print.md) 和[拖出约定](drop.md#从-windows-拖出)，指定的文件写不成要报失败，不能转交给实体队列，也不能把半份稿交给访达。
[Server 2025 的 SV/own_open_deleted_other_moved_in](../../tools/nt-answers/two-files/save.windows-2025.txt) 区分原文件和新搬入的同名稿。
这里只改 Mac 上的残稿处理，没有从这道题推断打印接口的新返回值。

## 哪一步会删错

起点 52e3da55d。[输出](../../base/crates/host/src/files/output.rs)写在选定目录里的隐藏文件，名字为 `.keainie-print-进程号-序号`。
[原有的目录保护](print-folder.md)管到了作业结束。写到一半中断，或选好空位却被别人先存了一份，底座会检查临时名是不是自己的，然后删除。
检查完到删除之间，别人还能换件。下次启动按[凭据](../../base/crates/host/src/files/remains.rs)清理时，整个目录也可能在这一步被换走。

1. Apple openat(2)、fstat(2)、fstatat(2)。当次失败仍留着原目录和写句柄。重开先核对登记过的路径、进程号、设备号、文件号和出生时间，再固定目录。两路都在目录里重认当下的八项，另查归属、普通文件、单个名字。凭据在写第一笔以前就建好，不拿建稿时的零长度来判定。
2. Apple kqueue(2)、pread(2)、mmap(2)。沿用[拖入稿的监听和正文比对](../../base/crates/host/src/files/moves/writes.rs)，从准备清理起听写入、追加和改属性。对本地 1～65536 字节的稿件多读两次，防止共享映射改写没有事件。输出稿此前没有交付给收件人，不用拖入稿交付时的校验值。旧八项拖入小稿仍要留着。
3. Apple renameatx_np(2)、unlinkat(2)。在[原目录独占移开](../../base/crates/host/src/files/moves.rs)，再查原句柄、临时名、权限和链接数。拿错或改过就尝试放回，原名被占用时另取编号。移不开不就地删除。清理失败不改作业的返回值。成功交付、通知图标、套接字、凭据格式都没改。

## 在本地卷复现

[定点测试](../../base/crates/host/src/files/remains/late/output.rs)在同一线程执行预排动作。打印跑虚拟 RAW 作业，选好空位后先存一份 saved，让交付失败。拖出写入 ours 后返回 Interrupted。重开先建三项凭据，再写正文、关文件，调用 collect。检查正名、残稿正文、文件号、链接和目录项数。

| 时点 | 每路组数 | 虚拟打印错 | 拖出错 | 重开错 |
| --- | ---: | ---: | ---: | ---: |
| aarch64 修前，原检查后即将删除 | 8 | 6 | 6 | 7 |
| 两架构各自修后，移开前 | 8 | 0 | 0 | 0 |
| 两架构各自修后，移开后 | 8 | 0 | 0 | 0 |

两批都试另存、替换成符号链接、等长改写再恢复时间、截短、改权限、换父目录、只读。第八组分别试新加硬链接，以及写原句柄同时占回原名和二号、核对三号。原版没有移开后的时点。数字只反映这些顺序。

另测三种[清理失败](../../base/crates/host/src/files/moves/aside_writes/unwatched.rs)，分别让创建监听队列、登记事件或独占改名失败，拖出仍答 Interrupted，残稿还在。重开题对 1、4097、16385、65536 字节稿在移开前后经共享映射改末字节，不调 msync，八组都保住原件。未改的六组含 0 和 65537 字节，均收掉。

另起自己的测试子进程，写四份隐藏稿，只登记三份，退出时跳过撤凭据。在父进程里连收两次。只删掉单名原稿，另有硬链接的、换入的、移走的和没登记的都在。没有强停进程。

## 重开时多花多久

aarch64 未优化测试程序，原版带预排入口和计时题，定稿用同一计时题。轮流先跑原版或定稿，共六对。每轮七批，每批一百张凭据，各指向四字节稿。下表取每批总时长除一百，再取七批的中位数，单位纳秒。含读凭据、删稿和撤凭据，不含建稿、查原主和扫目录。

| 版本 | 六轮每份耗时 | 六轮中位，微秒 |
| --- | --- | ---: |
| 原版 | 108914、113497、125726、110826、109655、104755 | 110.24 |
| 定稿 | 237767、230114、258201、239831、230573、234122 | 235.94 |

多约 126 微秒一份。成功交付不经清理，没量真实应用或整次启动。输出的三项凭据没有原文，开始清理前已经写入的同一文件无法分辨。大稿没刷的映射写、读正文途中或最后核对后又换件仍可能丢稿。小稿读不到、非本地卷取不到正文、监听或独占改名失败都可能留下隐藏稿。当次失败收不掉也会撤凭据，不保证下次重试。移动中断或放不回时还可能留下临时名。

2026-12-29 补：FAT32、exFAT 对独占改名答 ENOTSUP，以前新名字每次都存不成，残稿也收不掉。
现在交付走 [unheld-move](unheld-move.md) 的占名办法，收残稿和删文件一样先看没有再移开。这两种盘上改名自己会报一次 NOTE_ATTRIB，空稿的文件号也会变（本机的小映像上量过），不再当成别人动过。
监听失败仍留稿。写到一半被杀的，FAT32、exFAT 上写第一笔文件号就变，下次启动仍认不出来。

## 沙盒外复测

在有 rt 和离线依赖的独立 Mac 验收树根跑。下段含查预设进程号的两题和调用系统 true 的一题，沙盒内略过这三题。NT 略过要求 release 的 TIFF 计时。

~~~bash
set -euo pipefail
unset KEAINIE_BASE_BATCH KEAINIE_TEST_OTHER_VOLUME KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OUTPUT_CHILD KEAINIE_TEST_DROP_CLEANUP
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/output-cleanup.XXXXXXXX")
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

另在可丢弃的测试目录手验虚拟打印到文件和访达接收虚拟文件，写到一半从另一进程另存同名文件，核对两份内容和作业失败提示。强退、盘满、云端占位、网络卷和外盘不支持独占改名时的残留也待验。
