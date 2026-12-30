# 新建一万个小文件，少查两次状态（B173）

2026-12-28，基线 9704cc788。[上次四线程建写关](share-close.md)前后两批快慢相反。这次保留共享表和关闭顺序，量新建时能省掉的两次查询。

## 哪两次可以省

- 据 Apple stat(2)、[ADR 0320](../adr/0320-one-home-per-environment.md) 和 Server 2025 断链题，最后一段是断链时，新文件要建在链接那头，不能占链接自己的位置。[整条查路径](../../base/crates/host/src/files.rs)时，环境给的盘先用 `fstatat` 加 `AT_SYMLINK_NOFOLLOW_ANY`，末段即使是断链也能看到。原路径这一步答 ENOENT，就不必再问一次 `lstat`。上层或末段走过链接才报找不到的，仍按原路区分。父目录、盘符范围、大小写和待删照查，落盘仍用独占新建。没有缓存缺名结果。
- 据 [Server 2025 答卷](../../tools/nt-answers/windows/windows-2025.tsv) 的 basic_file、basic_folder、basic_new_readonly、basic_new_hidden 和 [ADR 0251](../adr/0251-file-attributes-and-times.md)，文件默认有存档位，目录没有。新建时给 0 或 NORMAL，筛完没有要写的位，[设置新属性](../../base/crates/host/src/winmeta.rs)就不用先查句柄是文件还是目录。保留共享登记前看钟再做的那次 `fstat`，不拿设置属性前的数据推断硬链接数。
- 单测在环境给的盘上分别经原目录和目录链接找缺名、断链以及断链自己。另查默认文件、NORMAL、默认目录、只读和隐藏。旧版先跑过两题。已有的[链接题](../../base/crates/host/tests/symlinks.rs)从 NtCreateFile 入口核对新建落点和返回码。

## 交替复测

沿用[小文件基准](files.md)的 x86_64 release，Rosetta 下走 Calls::by_number。初次另开 FILES_TIMES 定位，四线程每件累计 NtCreateFile 185.104、NtWriteFile 73.928、NtClose 60.164 微秒。线程可重叠，这一轮不计入表内。
正式跑时关闭采样和逐调用计时。每对先跑四线程的两版，再跑单线程的两版，奇数对旧版先，偶数对新版先。每次在同一工作目录新建一万项，每线程一个子目录，大小循环 1～8 KiB，每项一次写完即关。在同一批文件上再开读关五遍，每次核对读取长度，最后只开属性再关。每次跑完清掉该批，未清系统缓存。
墙钟微秒和进程 Unix 调用数分别除以一万，多线程看吞吐。开读关先取五遍中位，再分前后六对和全部十二对取中位。更快的对数逐对比墙钟。

| 线程 | 操作 | 前六对，微秒 | 后六对，微秒 | 十二对，微秒 | 变化 | 新版更快 | 十二对，Unix 次数 |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 建写关 | 32.714 → 31.426 | 29.527 → 28.622 | 30.020 → 29.737 | -0.94% | 9/12 | 12.3264 → 10.3259 |
| 4 | 开读关 | 9.465 → 9.172 | 7.453 → 8.393 | 8.399 → 8.540 | +1.68% | 3/12 | 7.8486 → 7.9010 |
| 4 | 只开属性再关 | 8.161 → 5.675 | 5.746 → 7.264 | 7.250 → 6.541 | -9.78% | 6/12 | 3.5158 → 3.4352 |
| 1 | 建写关 | 73.923 → 72.635 | 73.879 → 70.363 | 73.923 → 71.538 | -3.23% | 8/12 | 11.0028 → 9.0028 |
| 1 | 开读关 | 19.691 → 19.926 | 19.192 → 19.419 | 19.285 → 19.779 | +2.56% | 5/12 | 6.0005 → 6.0005 |
| 1 | 只开属性再关 | 16.647 → 15.593 | 16.292 → 15.705 | 16.448 → 15.619 | -5.04% | 9/12 | 3.0005 → 3.0005 |

两批建写关中位数都下降，四线程合起来只少 0.94%。两种线程数每项都少约两次 Unix 调用。只开属性的四线程对照两批方向相反，开读关总中位数则多了 1.68% 和 2.56%。这两项在普通文件上走 read_direct，没有经过本轮修改的两处。没有分清调度、缓存与编译布局的影响，不能据此断言并发吞吐稳定提高，也不能解释上轮共享表改动的波动。
本次只量本机工作目录所在卷上的同进程调用，未验其他卷、跨进程抢建、实际安装包和 Windows 程序启动。

每对建写关的原始微秒数，依次是改前和改后。

| 对 | 四线程 | 单线程 |
| ---: | ---: | ---: |
| 1 | 39.0489 → 37.7563 | 79.5341 → 81.5885 |
| 2 | 33.4516 → 32.4319 | 75.3237 → 72.7910 |
| 3 | 29.6646 → 28.1498 | 73.1525 → 74.1821 |
| 4 | 28.7848 → 30.4200 | 72.7554 → 72.4793 |
| 5 | 34.1441 → 33.5837 | 74.6943 → 68.9941 |
| 6 | 31.9770 → 27.3145 | 68.4878 → 71.4981 |
| 7 | 27.4615 → 31.2296 | 72.0885 → 70.3283 |
| 8 | 29.3996 → 27.8951 | 79.8255 → 68.6675 |
| 9 | 29.6551 → 29.0541 | 72.6764 → 71.5779 |
| 10 | 28.7790 → 28.1904 | 75.0823 → 70.3295 |
| 11 | 34.3421 → 37.3784 | 75.4030 → 70.3962 |
| 12 | 30.3746 → 27.7856 | 71.9818 → 72.7037 |

## 沙盒外复测

在有 rt、night-tools 和两套 MinGW 的验收副本根目录运行。包含另一进程设删除、正常卷和 Windows 程序入口的题。小题脚本另建 target-cx/small.*，核对后只清它这轮打印的目录。文件夹分大小写的卷还须在该卷的副本重跑。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_NAMES_AT FILES_TIMES FILES_SAMPLE
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_BUILD_JOBS=3
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/create-small.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
for arch in x86_64 aarch64; do
    (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- missing_name_and_broken_link_on_a_given_drive new_files_take_the_given_attributes winmeta:: --test-threads=1)
    (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --test symlinks -- --test-threads=1)
done
make -j 3 -f tools/base-bench/files.mk nt
(cd "$work" && "$CARGO_TARGET_DIR/filebench/nt" 4 read && "$CARGO_TARGET_DIR/filebench/nt" 1 read)
bash night-tools/small.sh fclasses.c rename.c deleting.c two-files/save.c two-files/replace.c
~~~

从基线和新版各运行同一条 make，分别把产物 target-cx/filebench/nt 存为 before、after，放到同一份 target-cx 下的新目录。在该目录中运行以下循环。每份输出首行是建写关，第六、七列是微秒和 Unix 次数。

~~~sh
set -eu
unset KEAINIE_BASE_HOME FILES_TIMES FILES_SAMPLE
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
work=$(mktemp -d "$PWD/measure.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
for i in 1 2 3 4 5 6 7 8 9 10 11 12; do
    order="before after"
    if [ "$((i % 2))" = 0 ]; then order="after before"; fi
    for n in 4 1; do
        for v in $order; do
            "./$v" "$n" read > "$n.$v.$i" && grep -qx END "$n.$v.$i" || exit 1
        done
    done
done
~~~
