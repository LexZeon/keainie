# 同名存盘时，旧稿还能不能找回（B141）

> 以下实测和输出来自 `e49210e3`。合入当前树后重跑的范围见第 1 批夜报。

2026-12-27，起点 `24a8c08a`。按[真 Windows Server 2025 的答案](../../tools/nt-answers/two-files/race.windows-2025.txt)，
两个进程同时用 MoveFileEx 或文件句柄存盘，正名没有消失，也没有读到半份内容。这个答案没规定副本叫什么。
另存旧稿是[底座改名的第 2 条](../../base/crates/host/src/files/moves.rs)对 Mac 上竞争的处理。
这里只查一种情况，正常先后存盘仍然会覆盖旧稿。

## 怎样让两次存盘撞到一起

编辑器打开临时文件，准备把它改名盖到原稿上。底座核对过临时文件、还没叫 Mac 改名的那一刻，
另一个写者把新稿放到了临时文件的名字上。改名成功，正名上是新稿。原来开着的临时文件没动过，
这时底座只能用还开着的原稿克隆一份，不能再去搬动正名上的新稿。

用已有的 `STEP_IN` 固定换文件的时刻，`moved` 给出原打开没改名的结果。两份内容分别写成 `old`、`new`，
原有副本各写自己的号。通过 `rename` 入口，逐份读回并核对总数。下表每格是一次固定时序下的「目录项数 / 内容为 old 的份数」。
两次失败时改名都答成功。没有量自然碰到这段时序的概率。

| 情形 | 改前 | 改后 |
|---|---:|---:|
| 251 个 a 加 .txt | 1 / 0 | 2 / 1 |
| doc (2).txt 到 doc (99).txt 都在 | 99 / 0 | 100 / 1 |

## 怎么留

按 macOS 公开手册 `rename(2)` 和 `clonefile(2)`。在 APFS 上，拿走后放回用 RENAME_EXCL，盖错后用 fclonefileat。
两处共用同一套起名办法，已经有的都不盖。只有遇到 EEXIST 才换号，先从 2 数到 100，再试 8 次用进程号和递增数拼的大号。
名字锁里不无限试。遇到 ENAMETOOLONG 才按 255 字节缩短，留整字和完整扩展名，连正文第一个字也留不下时舍掉扩展名。
克隆时沿用开着的父目录，只有路径的先尝试无链接地打开父目录，给系统的名字只要最后一段。

还测了中文夹表情、100 号已占、移回时缩短过的名字也被占、超长扩展名和 1023 字节的路径。
最后一题把文件夹移到浅处再读回，不能据此说长过 PATH_MAX 的绝对路径能打开。
空间不足、不能克隆、打开失败、候选全占仍可能留不下副本。没改父目录在打开前被调换的时序，也未验证断电恢复。

## 复测

在仓库根目录，用 `rt/` 和这份树里的底座。先单跑四个定点测试，再跑原来的改名与文件身份测试。
普通存盘的两种位数另用 [rename.c](../../tools/nt-answers/rename.c) 和原答比。

```bash
(
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
h=$(mktemp -d "$CARGO_TARGET_DIR/save-copies.XXXXXX")
trap 'rm -rf "${h:?}"' EXIT
unset KEAINIE_BASE_HOME
export KEAINIE_HOME="$h" TMPDIR="$h" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 RUST_TEST_THREADS=2
for a in x86_64 aarch64; do
  cargo test --manifest-path base/Cargo.toml --offline -j 3 -p base-host --target "$a-apple-darwin" --lib files::moves::tests::saved_copies
  cargo test --manifest-path base/Cargo.toml --offline -j 3 -p base-host --target "$a-apple-darwin" --lib -- \
    files::moves:: files::names:: files::nolinks:: files::within:: files::tests::a_newcomer files::tests::a_file_being_renamed \
    files::tests::a_replaced_file files::tests::names_near_the_longest_path files::tests::a_move_takes_along files::tests::a_posix_rename \
    files::tests::renaming_to_the_same_name files::tests::a_folder_takes_the_name files::tests::two_names_made_one \
    files::tests::an_open_waits_for_the_rename files::tests::changing_only_the_case files::tests::a_file_open_in_another_process \
    files::tests::deleting_on_close_never files::tests::another_link_moved files::tests::what_is_being_replaced
  cargo test --manifest-path base/Cargo.toml --offline -j 3 -p base-host --target "$a-apple-darwin" --test symlinks --test file_identity
done
bash night-tools/small.sh rename.c
)
```

x86_64、aarch64 的相关单测各 64 过，含新增的 4 项。集成测试各 3 + 40 过、挂卷题各忽略 1。
小题的 64 位和 32 位各 95 行，分别与 [64 位答案](../../tools/nt-answers/rename/windows-2025.tsv)和
[32 位答案](../../tools/nt-answers/small32/rename.windows-2025.txt) 用 cmp 对过，顺序和内容都一样。原输出节选如下。

```text
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 861 filtered out; finished in 0.02s
test result: ok. 64 passed; 0 failed; 0 ignored; 0 measured; 801 filtered out; finished in 6.28s
test result: ok. 64 passed; 0 failed; 0 ignored; 0 measured; 684 filtered out; finished in 7.06s
rename.c	95	95
rename.c	95	95
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

最后一行来自原树小题的错误日志。沙盒外按[目录换位复测](save-parent.md#还要验)跑两份跨进程题，核对
`RC/saving_together_*` 的 gone、torn 和 `RC/killed_while_renaming` 的 lost、twice 都为 0。
这两份题看多个真实进程的存盘结果。固定时刻换临时文件和逐份核对旧稿仍用上面的 Rust 测试。
