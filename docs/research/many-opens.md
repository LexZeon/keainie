# 开着上千个文件时，另一个进程还能不能盖掉正在写的文件（B141⑮）

> 以下为旧提交 `70fc2c63` 的 self-d-014 记录。本批直接采用[第 11 版](open-bin.md)。第二批复验另列。

2026-12-27。依据真 Windows Server 2025 的 [save.c](../../tools/nt-answers/two-files/save.c)
和[原卷](../../tools/nt-answers/two-files/save.windows-2025.txt)。`writing_7_MoveFileEx` 即使允许共享读、写、删，改名覆盖仍答 5，
原句柄接着写，得到 `wrote=1 doc=later new=new`。同一文件有两个硬链接时只挡开着的那个名字，见 `that_open_name_covered` 和 `other_open_name_covered`。
这里沿用原卷的改名规则。先打开 1200 个文件再做这四道题的[真机答卷](questions-for-windows.md#b141-大量打开后存盘)还没收到。

## 复现

[文件题](../../base/crates/host/src/files.rs) `a_late_writer_keeps_its_name` 在同一张表上另开一份，先登记 960 个不同文件号，
再用真实文件和写句柄试第 961 项。改前 aarch64 的断言：

~~~
  left: (Ok(()), ["new", ""])
 right: (Err(Status(3221225506)), ["later", "new"])
~~~

第二格的空串是读不到 new。写入虽成功，关了句柄，两条路径都找不到 later。修后先拒绝覆盖，写完核对两份内容，
再试关掉写入者后改名成功。同一进程两次独立打开能验证共享表和文件操作，没走子进程启动和 Windows 接口。

## 记到哪里

[共用表](../../base/crates/host/src/shared/opens.rs)每个进程有 1024 项，留 64 项给设了删除的。
原来普通打开从第 961 项起就只在本进程有记录。现在超出的名字按设备号、文件号和槽找到一个桶，在里面借一项。
256 个桶，每桶 256 项，每项五个 64 位字。一个字记所属槽，另外四个和原表一样。各槽只在有借用时才多查一个桶。
借用和跨进程改名由同一把锁串起来，先放掉本进程的空位表锁，和关掉待删文件的拿锁顺序一致。归还只清主人和减本槽计数。
换槽先交接待删的名字，最后收回该槽借用的项。

按 [ADR 0244](../adr/0244-shared-table-between-base-processes.md) 更换表名，`shared-table-9-7340` 到 `shared-table-10-7980`。
逻辑长度 30064640 → 32686080 字节，每环境多 2.5 MiB。旧表留在原处。**同一个环境要先退出旧版进程再换新版**，两版看不到对方的锁、窗口和打开记录。
极端情况下同一个桶 256 项用完，别的桶空着也记不进。仍按原来的 OVER 处理，别的进程可能覆盖看不见的名字。
还没解决 B141⑭ 的 Mac 原生程序并发抢存、⑱ 的预留和续表都耗尽，以及没有共享表或进程槽的情形。

## 时间和空间

同一台 Mac，aarch64 release，工作树 2b6b7f32 加前轮已有改动。按旧版、各次修改的顺序各量七轮，没交替。
单线程先登记一批不同文件号，用同一表的第二次打开查一个不存在的文件 2000 次，再关到只剩头一个、再查 2000 次。
每轮登记取单项平均，查缺取单次平均。下表是七轮的中位数，单位纳秒。旧版放不下 10240 项，没拿漏记的结果比速度。

| 版本 | 名字 | 登记 | 查缺 | 只剩一个再查 |
|---|---:|---:|---:|---:|
| 改前 | 960 | 13 | 623 | 614 |
| 改后 | 960 | 17 | 675 | 655 |
| 改后 | 10240 | 44 | 815 | 683 |

960 项查缺第一版 1715 纳秒，两段分开查后 1078，本槽的文件号直接按偏移读后 675。最终仍比改前多 52 纳秒，约 8%。
只剩一项时，本槽仍查到用过的第 960 项。没量应用存盘耗时。查缺七轮原数如下。

~~~
旧   960   603 635 610 638 597 623 641
新   960   690 675 677 675 662 655 661
新 10240   816 815 837 836 798 793 812
~~~

表刚写完时两版的 st_blocks 都是 0。第 961 项文件题跑完一段时间后，`ls -ls` 看到旧表 58720、新表 30880 个 512 字节块。
两次取样距建表时间不同，不能据此推断节省磁盘或内存。上面的 2.5 MiB 按映射长度算。

在仓库根重测当前版本。改前复测只取 measure_many_opens 这道手动题到旧树，尺寸只留 960。

~~~sh
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/measure.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export KEAINIE_HOME="$work" TMPDIR="$work"
(cd base && cargo test --locked -j 3 --release --target aarch64-apple-darwin -p base-host --lib measure_many_opens -- --ignored --nocapture)
~~~

## 本次回归

底座两种架构都通过 build、全目标 Clippy 禁警告，`cargo fmt --all --check` 通过。
base-host 单线程选 shared 的 opens、tests、turn，files 的 names、lent 和相关改名、覆盖、删除题。跳过强停进程和配套的子进程入口。
两份独立打开各登记 10240 项，先关前面的再抽查后面的，另验同桶不同槽、借用位置重用、凭据随改名变化、最后关闭和换槽接手删除。
手动计时题只另跑 aarch64 release。

~~~
aarch64  test result: ok. 79 passed; 0 failed; 1 ignored; 0 measured; 679 filtered out; finished in 10.33s
x86_64   test result: ok. 79 passed; 0 failed; 1 ignored; 0 measured; 800 filtered out; finished in 10.79s
~~~

## 沙盒外复测

在允许底座父子进程通信的 Mac 上，仓库根准备好配套 rt 和 MinGW。两种位数各开自己的空 C 盘，先和原卷前四行比。
另按问题单在真 Windows 跑带 `--many` 的题，逐行比对。这里没跑真实父子进程，也没测混用旧版、强退和外接盘。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/many.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
base="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
src=tools/nt-answers/two-files
head -4 "$src/save.windows-2025.txt" | tr -d '\r' > "$work/want"
for arch in x86_64 i686; do
    export KEAINIE_BASE_HOME="$work/$arch"
    dest="$KEAINIE_BASE_HOME/drive_c"
    mkdir -p "$dest" "$KEAINIE_BASE_HOME/dosdevices"
    ln -s ../drive_c "$KEAINIE_BASE_HOME/dosdevices/c:"
    "$arch-w64-mingw32-gcc" -O1 -static -municode "$src/save.c" -o "$dest/save.exe"
    (cd "$dest" && "$base" --ntdll-start "$ntdll" save.exe --many) > "$work/raw"
    tr -d '\r' < "$work/raw" > "$work/got"
    diff -u "$work/want" "$work/got"
    echo "$arch 四行相同"
done
~~~
