# 改名后原目录搬走，旧稿副本留在哪里（B141）

> 以下实测和输出来自 `e49210e3`。合入当前树后重跑的范围见第 1 批夜报。

依据 Server 2025 的 [race 答案](../../tools/nt-answers/two-files/race.windows-2025.txt)，两种同时存盘都答 `gone=0 torn=0 left=1`。
另给目标目录句柄时，[swap 64 位](../../tools/nt-answers/swap/windows-2025.tsv)和 [32 位](../../tools/nt-answers/swap32/windows-2025.tsv)的
`rename_across` 在线程、进程两组里都答 0。这些题没规定副本的位置。留旧稿是 [Mac 上的处理](save-copies.md)，
这里复查的是 [moves.rs](../../base/crates/host/src/files/moves.rs) 第 2 条的「旁边」到底在哪。

## 在哪一步换目录

1. 打开临时稿 tmp，准备替换 in/doc.txt。目标原文是 old，已有的 doc (2).txt 写着 keep。
2. 底座已核准源，还没动手。让另一个写者把 new 换到 tmp 上。改名成功，原来打开的源没有动过，按约定要给 old 留副本。
3. 改名刚完成，把 in 挪到 out。原位置换入另一个目录，里面也有 doc.txt，写着 other。
   原实现这时才照旧路径开父目录，结果在另一个目录里生成了含 old 的 doc (2).txt。

改前 aarch64，先给目录句柄的对照通过，再给整条路径就失败。括号里依次是搬走的目录和换来的目录，按文件名排序读内容。

```text
assertion `left == right` failed: false 目录
  left: (["keep", "new"], ["old", "other"])
 right: (["keep", "old", "new"], ["other"])
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 812 filtered out; finished in 0.01s
```

按 macOS openat(2)、stat(2)、rename(2)、clonefile(2)。已经开住旧稿准备留副本、目标只给完整路径时，
在最后一次核对目标之前打开父目录，沿途不跟链接。fstatat、renameatx_np 和 fclonefileat 都用这个目录句柄。
已有目录句柄的直接用。父目录在打开前没了或换成链接，交回上层重查。其他打开错误直接返回，尚未改名。
不另开目录的情形包括新建、只改大小写、原来就不留副本的快速路径。

## 八组固定时序

终版的 saved_copies_follow_the_destination_folder 用原有的 STEP_IN 插在底层改名的前后，单线程，不持上层名字锁。
核对改名返回、文件清单、每份原文和二号副本。新目录始终只有自己的 doc.txt。已改名的正名是 new，三号是 old。
重查的 tmp 仍是 new，正名还是 old，没有三号。

| 目标 | 挪目录的时刻 | 原位置 | 预期 |
|---|---|---|---|
| 完整路径 | 最后核对前 | 同名目录、链接、空缺 | 三组都交回重查 |
| 完整路径 | 改完名后 | 同名目录、链接、空缺 | 三组都留在 out |
| 已给目录句柄 | 最后核对前、改完名后 | 同名目录 | 两组都留在 out |

## 普通替换开销

aarch64 未优化，单线程，临时单测以完整路径在同一目录把三字节新稿盖到三字节旧稿上，文件号固定。
只计 moves::rename，开源文件、首次查目标和读回核对都在计时外。每轮 10 组，每组 120 次取均值，去首组预热。
旧、新测试程序交替跑，表中每格是该轮余下九组的中位数，单位微秒。

| 旧 | 新 | 新 | 旧 | 新 | 旧 | 旧 | 新 |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 106.461 | 87.945 | 90.186 | 85.480 | 89.361 | 85.948 | 96.117 | 97.301 |

各 36 组中位数 90.342 → 90.566 微秒，范围分别为 83.624～138.989 和 86.037～102.886。
差值小于轮间波动。未量整次存盘。计时代码已撤。

## 复测

仓库根运行。跳过要起另一个进程的收尾题。文件号是否固定由单测指定，不调用整机的卷探测。

```bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_NAMES_AT
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
h=$(mktemp -d "$CARGO_TARGET_DIR/save-parent.XXXXXX")
trap 'rm -r "${h:?}"' EXIT
export KEAINIE_HOME="$h" TMPDIR="$h" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$h/trash"
for a in aarch64 x86_64; do
    cargo test --manifest-path base/Cargo.toml --locked --offline -j 3 --target "$a-apple-darwin" -p base-host --lib -- files::moves:: files::nolinks:: --skip what_a_dead_process_left_aside_goes_back --test-threads=1
    cargo test --manifest-path base/Cargo.toml --locked --offline -j 3 --target "$a-apple-darwin" -p base-nt --lib -- file::tests:: share::tests:: --test-threads=1
done
```

先 aarch64，后 x86_64。两种架构都包含上面的八组。

```text
test files::moves::tests::saved_copies_follow_the_destination_folder ... ok
test result: ok. 26 passed; 0 failed; 0 ignored; 0 measured; 786 filtered out; finished in 0.10s
test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 1013 filtered out; finished in 0.00s
test files::moves::tests::saved_copies_follow_the_destination_folder ... ok
test result: ok. 26 passed; 0 failed; 0 ignored; 0 measured; 891 filtered out; finished in 0.09s
test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 1013 filtered out; finished in 0.00s
```

## 还要验

未测真实编辑器、跨进程、断电和外接卷。没有统计这个时序自然出现的频率。
最后一次核对和改名仍是两次调用，目录里的单个名字仍可能被换。已经打开的目录若被整个搬走，操作跟随该目录，
未另行检查搬走后的盘符范围。盘满、不能克隆、原目录已被清空并删除等情况仍可能没有副本。

在沙盒外允许读取系统卷元数据、系统字体并运行跨进程题后，用带 rt 的仓库根运行。
现树沿用[覆盖前复核](replace-target.md)。两种位数分别核对 rename 95 行、swap 22 行、race 至少 8 行、save 至少 45 行。
另用两份临时文档在编辑器里保存，移动项目目录并重建同名目录，核对各份内容。实际操作未必撞上两次换名，固定时序仍以上面的单测为准。

```sh
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_NAMES_AT
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
h=$(mktemp -d "$CARGO_TARGET_DIR/save-parent.XXXXXX")
trap 'rm -r "${h:?}"' EXIT
export KEAINIE_HOME="$h" TMPDIR="$h" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_TRASH_TEST="$h/trash"
for q in rename.c swap.c two-files/race.c two-files/save.c; do bash night-tools/small.sh "$q"; done
```
