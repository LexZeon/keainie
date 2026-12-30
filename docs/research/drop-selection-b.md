# 访达拖入时换了同名文件或目录（B162，2026-12-28）

> 这里记录的是 b 线原分支的实测。合并后还按 [a 线的检查](drop-selection.md)核对原路径和盘符。本次合入和复测见第 1 批夜报。

依据 Apple NSDraggingInfo.draggingSequenceNumber、stat(2)、link(2)、symlink(2)，微软 IDropTarget::DragEnter、DragOver、Drop 和 DROPFILES。接口出处和盘符约定见 [ADR 0327](../adr/0327-file-drop.md)、[ADR 0372](../adr/0372-first-hour-four.md)。怎样把一次 Mac 拖动交给 Windows 程序是底座的选择。

## 为什么光对路径还会交错

复查 b25b9cb6。原来会把 Windows 名字顺查回 Mac 路径，能发现挂载遮挡。但原目录被挪走、同名目录补上时，路径仍能对上。拖文件会把整个所在目录共享给环境，换目录后即使把原文件硬链接回来，新目录里的其他文档也会跟着共享。

[AppKit 入口](../../base/crates/host/src/cocoa/incoming.rs)从进入到离开或松手复用同一个 Content。[投递线程](../../base/crates/host/src/calls/file_drop.rs)每次都重选盘符。最后一轮选完以后，窗口还能在 DragEnter 或 DragOver 里改文件。因而有两处要验。

1. [普通文件拖入](../../base/crates/host/src/calls/file_drop/content.rs)记住第一次列出的整批文件。每次重算都按顺序核对实际路径、设备号和文件号。拖文件还要核对父目录的设备号和目录号，直接拖目录只认目录本身。任何一项不符就不交，重新拖入才会重新选。原地改字和往目录里添文件仍允许。
2. [松手交付](../../base/crates/host/src/calls/file_drop/paths.rs)在回调返回后、建第一个盘前复核整批。轮到每个新盘，再核那一个目录。按 Windows 路径顺查后，再核一次原件。用已有的 [fstatat 封装](../../base/crates/host/src/files/nolinks.rs)查解开后的路径，中间不再跟链接。

[文件承诺](drop-early.md)交到 C 盘的是副本，收件程序可以在第一次回调里换稿。仍用原来的交付和保稿规则。面板和台子没有访达这次拖动的记录。旧盘符不撤，悬停不新建盘。

## 无窗口复现

- 已有 S 盘，两件中文名文件。先原地编辑第一件，再把第二件挪开并在原处写入同长新稿。依次看原地编辑能否交付、旧计划能否交付换稿、同次悬停还能否取得文件表、重新拖入能否交付。
- 隔离的测试家里，两个文件来自尚未共享的两个目录。换掉第二个目录，用硬链接放回同一个文件，另放一份未选的文档。看同次悬停、旧计划交付、盘符数。恢复原目录后另验 Y 和 X 的实际指向。子进程只用来隔离环境变量。
- 直接拖目录，往里加文件要能交付。换成同名目录、改作指向原目录的链接都要拒绝。

前两题先在原实现上跑。aarch64 改前输出节选如下。

```text
finder_same_name_in_batch
  left: (true, true, true, true)
 right: (true, false, false, true)
finder_changed_share_before_release
  left: (true, true, 2)
 right: (false, false, 0)
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 792 filtered out; finished in 0.03s
```

## 复测

在仓库根运行。每个架构用 cargo 打出的库测试程序另跑面板序列和两项计时。面板用脚本选择，粘贴用内存文件表，不碰系统剪贴板。

```sh
(set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
h=$(mktemp -d "$CARGO_TARGET_DIR/drop.XXXXXX")
trap 'rm -rf "${h:?}"' EXIT
unset KEAINIE_BASE_HOME
export KEAINIE_HOME="$h" TMPDIR="$h" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
cd base
for a in aarch64 x86_64; do
    cargo test --offline -j 3 --target "$a-apple-darwin" -p base-host --lib -- file_drop:: calls::panels:: calls::clipboard::paste:: dosdevices:: --test-threads=1
    bin=$(cargo test --offline -j 3 --target "$a-apple-darwin" -p base-host --lib --no-run --message-format=json | python3 -c 'import json,sys
for row in map(json.loads,sys.stdin):
    if row.get("executable") and row["target"]["name"] == "base_host":
        print(row["executable"])')
    (cd .. && make -j 3 -f base/tests/panels.mk sequence BIN="$bin")
    "$bin" --ignored --nocapture --test-threads=1 first_hour_drop_cost paste_cost
    cargo test --offline -j 3 --target "$a-apple-darwin" -p base-nt --lib -- clipboard:: --test-threads=1
done
cd ..
)
```

## 改后结果

上面命令已在带 rt 的仓库根跑完。宿主 aarch64、x86_64 先分别过 32、33 项。每边的三个忽略项按要求另跑，面板序列一项、拖入和粘贴计时两项。NT 各过 22 项。子进程不重复计数。面板题覆盖共用的盘符逻辑，不能代替真拖放。

```text
test calls::file_drop::paths::tests::finder_changed_share_before_release ... ok
test calls::file_drop::paths::tests::finder_directory_itself ... ok
test calls::file_drop::paths::tests::finder_same_name_in_batch ... ok
test result: ok. 32 passed; 0 failed; 3 ignored; 0 measured; 760 filtered out; finished in 0.11s
test result: ok. 33 passed; 0 failed; 3 ignored; 0 measured; 867 filtered out; finished in 0.19s
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
x86_64 文件面板 54 项通过
i686 文件面板 54 项通过
```

### 核对文件号的开销

aarch64 未优化测试，已有 S 盘，两个文件。改前就把计时入口改为每次从空的 Content 开始，算到 commit 返回。每组一千次，七组取中位数。相同的 target-cx/tmp 目录，改前 89.222 微秒，改后 104.640 微秒，增加 15.418 微秒，约 17%。这一步只测宿主，没量真实窗口和首次建盘。上面整套复测用了另一个临时路径，改后中位数 115.945 微秒。各次机器负载可能不同。

```text
拖入两项（纳秒）[88826, 89055, 89112, 89222, 89364, 89963, 92742]
拖入两项（纳秒）[103859, 103880, 104385, 104640, 105213, 105704, 108018]
```

## 沙盒外的真窗口复测

只在隔离测试机由人操作。按[拖放手测](drop.md#沙盒外手测)使用 macfeel.c，把构建并行数改为 3，RT 指向仓库根的 rt，KEAINIE_BASE_ONE_DISPLAY 和 KEAINIE_BASE_OPEN_TEST 均设为 1。另备两个没有共享过的测试目录，只放自制文档。先试登记了 IDropTarget 的窗口，再按 W 换只收 WM_DROPFILES 的窗口。每次用新环境。

1. 在访达里同时选两件，拖到窗口内，等光标表明可以放下。保持在同一窗口里。让另一人从终端把第二份移走并在原处写同名文件。稍微移动再松手。检查没有新的 `files=2`，也没新增盘符。
2. 重新选中这两份再拖，检查 `files=2`、两行 `read=4` 和前四字节。另用空环境试整个目录换掉、目录里放回同一文件的硬链接。
3. 自动测试只调用宿主的选择和交付检查。真实的 AppKit、OLE 回调和投文件消息、云端同步、跨进程换名、外接盘都没验。只在首次成功列出到这次退出目标视图或松手之间记原件。文件号重用可能认错，卷重挂后也可能拒收。程序早在 DragEnter 就能取得已有盘上的名字。
4. 查名和建链接、最后一次查名和程序实际打开之间仍能换文件。检测到变化后拒绝交付，按 ADR 0327 不擅自撤回已经建成的共享。此处没有把检查和交付做成原子操作。
