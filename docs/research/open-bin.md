# 续表一个桶满后，另一边存盘会不会盖掉写入者（B141⑮）

> 以下为旧提交 `70fc2c63` 的 self-d-054 记录。第二批复验另列。

依据真 Windows Server 2025 的 [save.c](../../tools/nt-answers/two-files/save.c) 和[原卷](../../tools/nt-answers/two-files/save.windows-2025.txt)。
`writing_7_MoveFileEx` 即使允许共享读、写、删也答 `5 wrote=1 doc=later new=new`。
另两个硬链接名分别见 `that_open_name_covered`、`other_open_name_covered`。沿用这三行的判定，只改底座进程之间怎么记住谁开着哪个名字。

## 复现

[第 10 版](many-opens.md)每个进程有 960 项普通打开，另留 64 项给设了删除的。多出来的放到大家共用的续表，按文件号和进程槽选一个桶。
256 个桶里只要目标那个桶放了 256 项，再往里放就失败。即使另有 65280 个空位，别的进程也看不到写入者。
[大批关闭后的改动](open-tail.md)只管本槽的空位，这里复查的是续表。

[文件题](../../base/crates/host/src/files.rs)用同一张表的两份独立映射，槽和打开文件描述锁各自一份。先登记 960 个不同文件号，
再用另外 256 个不同文件号填满 `doc` 对应的桶，设备号也与目标不同。填表用的是造出来的号，最后一笔用真文件和写句柄。
尝试把 `new` 改名覆盖 `doc`，原句柄接着写入 `later`，关闭后分别读两份。改前 aarch64 原来的第 961 项通过，新增第 1217 项失败。

~~~text
  left: (Ok(()), ["new", ""])
 right: (Err(Status(3221225506)), ["later", "new"])
~~~

第二个空串是 `new` 已经读不到了。写入虽然成功，关掉句柄就找不到内容。改后两档在同一槽先后跑，避免两题并行互占续表。
两次都要先拒绝覆盖，读回两份内容，再在写入者关掉后成功覆盖。真机大量打开另见[题单](questions-for-windows.md#b141-大量打开后存盘)。

## 查到哪里

按 [ADR 0244](../adr/0244-shared-table-between-base-processes.md)，[登记](../../base/crates/host/src/shared/opens.rs)从原桶起找空项，
过了表尾再从头找，最多一圈。找到后不搬，先记本槽这批打开最远跨了几个桶，再写主人。查名字、跟着改名、换槽交接删除都看这个范围。
归还时只清主人并减计数。前面有空位不代表后面没有记录，只有续表计数从零变一时才重新算范围。
这次沿用登记和改名共用的锁，没给归还加锁。

- [绕回测试](../../base/crates/host/src/shared/opens.rs)从最后一个桶起，填满两桶，再登记同一文件的另一个名字。前两桶关空，重用原桶的一项，核对后一个名字跟着改名。全部关掉，再开只查一个桶。
- 两槽共用同一个桶，只有借到下一桶的槽扩大范围。另验跨桶的待删名交接，先关闭和换槽接手两条路都跑。
- 整张续表填满后，只空出从目标桶起最后才查到的那一项，核对能登记也能查到。再放一件才触发溢出，另验保留给删除的 64 项仍能用。

**换版前先退出同一环境的旧进程**。每槽多一个 64 位字，512 槽多 4096 字节，映射长度 32686080 → 32690176 字节。
`shared-table-10-7980` 和 `shared-table-11-7981` 分开，旧进程不会看到新进程的记录，反过来也一样。
仍有限制。整张续表占满时照旧留溢出标记，未登记的名字仍可能被覆盖。借得很远的槽在还清以前，查别的名字也会多扫，极端时查 65536 项。

## 对普通打开和查找的影响

2026-12-28，工作树 2b6b7f32 加上本轮前已有改动，aarch64 release，沿用[上一轮](open-tail.md)的 `measure_many_opens`。
按顺序各测七轮，登记为单项平均，另开一份表查缺名 2000 次，关到只剩头一个再查 2000 次。单位纳秒，改前、首版、分段、最终均为七轮中位数。
这些文件号分散，测常用路径。极限容量题只核对正确性。

| 名字数 | 操作 | 改前 | 首版 | 分段 | 最终 | 改前七轮 | 最终七轮 |
|---:|---|---:|---:|---:|---:|---|---|
| 960 | 登记 | 14 | 14 | 14 | 14 | 21、14、15、13、14、14、14 | 33、14、14、14、14、13、14 |
| 960 | 查缺 | 654 | 842 | 785 | 616 | 659、657、654、642、649、660、634 | 616、609、609、620、625、613、636 |
| 960 | 剩头一项查缺 | 236 | 331 | 241 | 252 | 236、247、243、236、236、249、232 | 248、253、257、245、252、253、246 |
| 10240 | 登记 | 37 | 41 | 44 | 42 | 81、36、54、40、37、32、34 | 78、42、39、39、35、53、44 |
| 10240 | 查缺 | 773 | 1281 | 947 | 722 | 775、772、773、780、745、783、762 | 734、722、727、711、723、719、716 |
| 10240 | 剩头一项查缺 | 235 | 333 | 240 | 244 | 232、236、235、234、231、239、246 | 244、249、237、245、237、242、244 |

首版把表尾、表头两段接成一个迭代器，10240 项查缺复跑中位数仍为 1276 纳秒。分段后分别扫描，续表直接读文件号。
最终把候选项的核对放进单独的函数，三处共用，只有文件号对上才调用。两档查缺中位数都低于旧版。
10240 项的登记多 5 纳秒，关到只剩一项时查缺多 9 纳秒。各版先后测，未交替，不能分清代码布局和系统波动，没量实际软件。

中途 target-cx 消失数次，原因未知。首次计时中断的日志也没了，另一次报「编译 Mac 接口 pdf 失败」和
`could not write output to ... No such file or directory`。复跑单测的编译也曾报 `couldn't create a temp dir: No such file or directory`。按保留的输出恢复进度，重跑中断项，表中只用完整轮次。

## 单元测试和复测命令

底座 `cargo fmt --all --check` 及两架构全目标 Clippy 禁警告通过。单线程跑共享、名字、改名、删除和句柄交接相关题。
筛掉另起程序和强停的题。最终版两种架构各有下面两行，忽略的是手动计时题。另在两架构分别跑过，均为 `1 passed; 0 failed`。x86_64 未优化，只核对结果，不和上表比时间。

~~~text
test result: ok. 109 passed; 0 failed; 1 ignored
test result: ok. 18 passed; 0 failed; 0 ignored
~~~

在仓库根执行。前后比较用同一份 `measure_many_opens`，旧版只在改动前的树上跑倒数第二句，工作目录为 base，沿用开头的设置。

~~~sh
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/open-bin.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$TMPDIR" "$KEAINIE_BASE_TRASH_TEST"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
cd base
for arch in aarch64 x86_64; do
    cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
        shared::opens:: shared::turn:: shared::tests:: files::names:: files::moves:: files::lent:: \
        files::tests::a_late_writer files::tests::a_file_open_in_another files::tests::a_move_takes \
        files::tests::a_delete files::tests::the_last_process files::tests::no_name_is_left \
        files::tests::an_open_waits files::tests::a_name_just files::tests::what_ \
        files::tests::a_posix_rename files::tests::folder_replace files::tests::rename_checks \
        files::tests::hard_link_checks files::tests::replacing_beside files::tests::a_newcomer_on \
        files::tests::a_replaced_file files::tests::deleting_ files::tests::delete_on_close \
        --test-threads=1 --skip a_killed_process --skip child_holds --skip what_a_dead_process_left_aside_goes_back
    cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- share:: file::tests:: --test-threads=1
done
cargo test --offline --locked -j 3 --release --target aarch64-apple-darwin -p base-host --lib measure_many_opens -- --ignored --nocapture
cargo test --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib measure_many_opens -- --ignored --nocapture
~~~

## 配套运行时和沙盒外复测

在仓库根的配套 rt 上运行 `bash night-tools/small.sh rename.c two-files/posix.c two-files/corners.c`。
下面是得分和原下限。另用 `cmp` 比过四份输出，和 small.txt 指定的原卷逐字节相同。改名题有两种位数，其余两题是 64 位。

~~~text
rename.c	95	95
rename.c	95	95
two-files/corners.c	8	8
two-files/posix.c	51	50
~~~

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没跑真实父子进程、强退、实际编辑器和其他卷。
在允许底座进程通信的 Mac、配好 rt 和两套 MinGW 的仓库根，先按上面的命令验定点碰撞，再按[原复测步骤](many-opens.md#沙盒外复测)
核对两种位数的 `save.exe --many`，最后一行检查整份跨进程存盘原卷。小题脚本的输出在它打印的 target-cx/small.* 目录。
`--many` 先打开 1200 个文件，验真实进程间的交接，不能保证撞满指定桶。强制同桶的 1217 项只用 Rust 测试验证。

~~~bash
set -eu
sed -n '/^~~~sh$/,/^~~~$/p' docs/research/open-bin.md | sed '1d;$d' | bash
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/many-opens.md | sed '1d;$d' | bash
bash night-tools/small.sh two-files/save.c
~~~
