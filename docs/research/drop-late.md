# 清理拖入文件时，编辑器刚好存了一稿（B174）

真 Windows Server 2025 的 [dragreal](../../tools/nt-answers/dragreal/windows-2025.tsv) 在 thread/ole 的 Enter 就能拿到两项。
[ADR 0353](../adr/0353-first-hour.md) 规定了 Mac 上怎样保管这些临时文件。只有交出以后没动过、仍属本用户且只剩一个名字的普通文件才收走。
这次沿用[八项记录](drop-cleanup.md)，不改 Windows 拖放接口，也不改 pending-1 的格式。

## 两条路，最后一步

程序正常退出时还有当初打开的目录。原主没收尾，下次启动时只剩路径和凭据。
两边都会比设备号、文件号、创建时间、长度、写入时间和状态改变时间。后三种时间里，创建时间按纳秒合成一项，另两种各占秒和纳秒两项。
但是查完名字再按名字删，中间足够做一次另存。凭据清理还会重新走整条路径，父目录刚换过就会删掉新目录里的同名稿。

[现在的清理](../../base/crates/host/src/files/remains.rs)按 Apple openat(2)、fstatat(2) 固定目录。正常退出仍查完整路径和原目录，凭据清理认准了拖入稿才打开父目录。
在目录里再核对八项。其他种类的凭据和删空目录另走原路。

[移开和收尾](../../base/crates/host/src/files/moves.rs)按 Apple kqueue(2)、renameatx_np(2)、unlinkat(2) 办。

1. 沿用[目录盖文件时的监听](aside-writes.md)。先开原件听写入、追加和属性，再核对开到的文件和状态改变时间。用 RENAME_EXCL 移到同一目录的临时名。任何一步失败都不在原名上删。
2. 移开本身会改变 ctime。移开后用文件号和设备号对准一直开着的原件，再查单名、权限、归属。从描述符比长度、写入时间，收取这段时间的事件。微软 SetFileTime 允许改回写入时间，等长改写也得听。
3. 认得出且没改才删。其它情况先尝试放回。正名被占时沿用[编号副本](save-copies.md)，不覆盖下一稿。正常退出时清理失败可能留稿。重开时准备或移开报错，凭据也留给下次。

## 实盘复现

起点 74a63ef08。[定点题](../../base/crates/host/src/files/remains/late.rs)在同一线程插入真实文件操作，正常退出调用 DropStamp::discard，重开直接让 collect 读那份凭据，不探测进程。分别查内容、文件号、名字、权限、链接数和目录项数。下表是预排时序下的错误组数。

| 时点 | 动作 | aarch64 修前正常退出 / 重开 | 定稿两架构各自正常退出 / 重开 |
| --- | --- | --- | --- |
| 核对后，移开前 | 同名另存、换符号链接、添硬链接、等长改写并还原时间、截短、改权限、换父目录、只读。中文短名和 255 字节名各一轮 | 12/16、14/16 | 0/16、0/16 |
| 移开后，删之前 | 上面八项里把添硬链接换成旧句柄继续写且正名又被占。中文短名一轮 | 原来没有此步 | 0/8、0/8 |

原先只读对照正确。换父目录时正常退出保住了新目录里的文件，重开没保住。其它六种两边都误删。
移开后继续写且正名被占的那组，正名读出 mine，已有的二号仍是 busy，三号读出 late，文件号是原稿的。
[失败题](../../base/crates/host/src/files/moves/aside_writes/unwatched.rs)在本线程分别预排建队列失败、登记失败和不支持独占改名，未改原件均能留下，取消故障后直接重试能收走。

## 代价

未优化宿主单测，先建好 100 份和凭据，再量 100 次清理，取每份纳秒，七批排序。正常退出只量逐件清理，未计最后撤凭据。重开含读取和撤凭据，不含找凭据、查原主。没有量真实软件退出时间。

| 架构、清理路径 | 修前 | 定稿 |
| --- | --- | --- |
| aarch64 正常 | 38414, 40276, 40817, **41845**, 42973, 45103, 50042 | 154237, 165236, 172037, **175255**, 176285, 180450, 181189 |
| aarch64 重开 | 112670, 115902, 116859, **120754**, 123369, 141215, 153038 | 230628, 235638, 238728, **252823**, 260708, 262064, 263927 |
| x86_64 正常 | 未量 | 229576, 233427, 236396, **238640**, 238661, 244188, 247067 |
| x86_64 重开 | 未量 | 367869, 382739, 389667, **398719**, 405093, 411530, 427037 |

## 复测和边界

~~~text
凭据=false 移开后=false Save 字节数=7 留稿=None 项数=0
凭据=true 移开后=false Parent 字节数=255 留稿=None 项数=0
核对后各 16 组，正常和重开错 [12, 14]
~~~

定稿两种架构分别测过下面几项。两道定点题各用独立目录，另以两个测试线程同时跑四轮，均通过。另有独立子进程收下两批，其中一批正常释放，另一批跳过析构，等它退出后父进程再按凭据清理。没有实际强杀。

~~~text
核对后各 16 组，正常和重开错 [0, 0]
移开后各 8 组，正常和重开错 [0, 0]
test calls::file_drop::content::tests::drop_cleanup_agrees_after_exit ... ok
~~~

仍有空当。移开时原名可能短暂空着，拿错的新稿也可能短暂被移开。监听没有报出的映射写入、最后核对临时名后再换件或写入，仍可能丢稿。
移动后若进程中断、目录不再可写或放不回，文件可能留在临时名下。长名不一定能把原名编进临时名。文件号随改名改变、独占改名或监听不可用的卷上，未改稿也可能留下。
没测真实断电、盘满、外盘、客体或窗口。目录本身、凭据本身和打印草稿的最后一次删除没有改。

在独立验收树根复跑。外验段含本轮跳过的两项旧凭据测试，涉及检查预设进程号是否存在。另一项旧的临时名恢复题会运行系统程序，单独留给外验。

~~~bash
set -eu
unset KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 RUST_TEST_THREADS=1
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/drop-late.XXXXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$TMPDIR" "$KEAINIE_BASE_TRASH_TEST" "$work/user"
export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER="env HOME=$work/user"
export CARGO_TARGET_X86_64_APPLE_DARWIN_RUNNER="$CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER"
cd base
for arch in aarch64 x86_64; do
    export KEAINIE_HOME="$work/home-$arch"
    export KEAINIE_BASE_HOME="$KEAINIE_HOME/base"
    mkdir -p "$KEAINIE_BASE_HOME"
    args=(--offline --locked -j 3 --target "$arch-apple-darwin")
    cargo clippy "${args[@]}" --all-targets -- -D warnings
    cargo test "${args[@]}" -p base-host --lib -- --nocapture --include-ignored \
        files::remains:: calls::file_drop:: files::moves::
    cargo test "${args[@]}" -p base-host --lib -- --test-threads=2 --nocapture files::remains::late::after_
    cargo test "${args[@]}" -p base-nt --lib -- file::tests:: share::tests:: clipboard::
done
~~~

另在隔离测试环境按[拖放手测](drop.md#沙盒外手测)的收件步骤，分别用两种位数收下松手才生成的文件。只用测试稿。
一份保持不动，一份在接收程序退出时另存覆盖，一份经已打开的句柄改写。先确认另存和写入成功，分别验正常退出和意外退出后重开。
查同一环境的 Temp/Drop-… 和编号副本，未动稿应收走，改动过的两份要能读回。
