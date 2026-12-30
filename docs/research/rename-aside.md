# 先移开目标再改名，半路换了父目录（B141⑭）

2026-12-28。真 Windows Server 2025 的 [Rename/other_name_3](../../tools/nt-answers/rename/windows-2025.tsv)
把同一文件的两个名字合成一个，原名消失，目标仍是原文。[Swap/rename_across](../../tools/nt-answers/swap/windows-2025.tsv)
的线程、进程两组都答 0。[ADR 0375](../adr/0375-rename-parent.md) 说按句柄给的目录即使改了名也要跟着走。

[普通覆盖](save-parent.md)测试过旧稿副本落在哪。这里的两条路在 Mac 上都要先把目标移到旁边。
一条是同一文件的两个硬链接名合成一个，另一条是目录盖普通文件。后者沿用 a_folder_takes_the_name_of_a_file
测的普通改名。POSIX 标志 3 的 folder_over_file_3 在上层就答 C0000103，不经过这里。真机卷没有规定 Mac 内部的停点。

## 复现

让 src/from 去占 dst/to。底座拿走 to 并核对完以后，测试线程把 src 或 dst 搬到 moved，原位置新建一个目录，
只有一份写着 unrelated 的 from。aarch64 修前两条路都答成功。下列三列文件名依次是原来的源目录、原目标目录和新来的目录。

```text
aside_link_source、aside_folder_source
  left: (Some(()), ["from"], ["to", "to (2)"], [])
 right: (None, ["from"], ["to"], ["from"])
aside_link_destination、aside_folder_destination
  left: (Some(()), [], ["to"], ["from", "to"])
 right: (None, ["from"], ["to"], ["from"])
test result: FAILED. 0 passed; 4 failed; 0 ignored; 0 measured; 917 filtered out; finished in 0.01s
```

源目录被换时，移走的是别人的 from，原目标只能放成 to (2)。目标目录被换时，原目标放回了原目录，
我们的稿子却落在新目录。旧题只搬走目录，旧路径断了，没测到这两种情况。

## 固定两头

按 Apple openat(2)、fstatat(2)、renameatx_np(2)。[make_way](../../base/crates/host/src/files/moves.rs)
沿用拿走目标时开着的目录。整条路径给的目标先看父目录的设备号、文件号还对不对。和[改名入口](../../base/crates/host/src/files.rs)
共用 checked_source，能借源或目标目录句柄就借，否则另开源目录，核对之前认出的那一项。对不上时把目标放回，交上层重认。
上层仍可按完整路径重新查找，单测的 None 只表示这一次没搬。改成后用同一目录核对结果，再决定是否收掉临时名。

两条路各换源或目标，各有完整路径和给句柄两种，各插四个停点，共 32 组。直接调用底层，不持名字锁。
每组核对返回值、三个目录的清单、原句柄和稿件内容。给句柄时把要换的目录预先打开。

| 换目录的时刻 | 完整路径 | 给了句柄 |
|---|---|---|
| 移开目标后，尚未核对 | 放回，重认 | 跟着原目录 |
| 核对了移开的目标，未固定两头 | 放回，重认 | 跟着原目录 |
| 固定两头后，改名前 | 跟着原目录 | 跟着原目录 |
| 改名后，收尾前 | 跟着原目录 | 跟着原目录 |

最后一次核对后仍能单独换掉末段文件。原题 whoever_is_there_after_the_move_stays 改在这次核对之后换末段，
仍要求改名后不再搬动别人的稿件，原文要留作二号副本。没有重测 B141⑭ 的 1.8%、带备份存盘、外接盘、真实进程或断电。

## 实测

aarch64 调试版，临时计时单测用同一目录内两个完整路径，硬链接指向三个字节，目录为空。
只计 take_place_of 或 rename，准备和读回不计，每次都核对原名消失、目标仍是开着的文件。
每轮 8 组，每组 80 次取均值，去首组取中位数。8 对逐对交换新旧先后，16 次都通过。计时单测已撤。

| 操作 | 旧版 8 轮中位数 | 新版 8 轮中位数 | 变化 |
|---|---:|---:|---:|
| 合并硬链接名 | 620.12 微秒 | 635.06 微秒 | +2.4% |
| 目录盖文件 | 181.88 微秒 | 191.81 微秒 | +5.5% |

底座正式改动两种架构各跑 moves::tests（跳过另起系统程序的旧题），另测改名入口、两张表并发改名、硬链接和目录对换。
补测 29 项时临时将 names::steady 的卷探测限到当前目录，已还原。初次入口冒烟沿用原探测，会打开 / 和 /System/Volumes/Data 查卷属性。
补测误选 a_rename_that_cannot_be_done_moves_nothing，旧题会尝试改名到工作树外的 /dev/keainie-other-disk，断言改名失败且源名未消失，两架构均通过。
下方不含该题。two_processes_never_lose_the_file 用同一进程的两张表。两种架构均有以下输出。

```text
test result: ok. 27 passed; 0 failed
整路径源 128 次，成功 128，核对不符 0
test result: ok. 29 passed; 0 failed
```

## 沙盒外复测

在有 rt、night-tools、两套 MinGW 的仓库根执行。复测正常卷探测、两位数改名和跨进程目录对换。
小题得分对照 rename 两份各 95，swap 两份各 22。细账在脚本打印的 target-cx/small.*，看完只清本轮的。

```sh
(
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/rename-aside.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
for arch in aarch64 x86_64; do
  (cd base && cargo test -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
    files::moves:: files::within::tests:: two_processes_never_lose_the_file a_folder_takes_the_name \
    two_names_made_one a_newcomer_on_the_other_name_stays folder_replace_rechecks rename_rechecks link_rechecks \
    --skip what_a_dead_process --test-threads=1 --nocapture)
done
bash night-tools/small.sh rename.c
bash night-tools/small.sh swap.c
)
```
