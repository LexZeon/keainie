# 小文件开读关少拿一次表锁（B173）

2026-12-28，基线 cffb37c8。依据微软 Using Share Access、NtCreateFile、真 Windows 的
[q_share.h](../../tools/nt-answers/q_share.h)、[ADR 0244](../adr/0244-shared-table-between-base-processes.md)
和 [0245](../adr/0245-share-modes.md)。另一个打开是否冲突，看两边要的权限和允许的共享方式。
最后一个句柄关了就让别人开。Mac 上同一个共享表文件的两次独立打开，按 fcntl 的 OFD 锁分别占槽。

## 为什么关文件也要拿锁

[上一轮](files.md)发现多线程开读关的中位数上涨。这次沿着 NtClose 查到，共享表上的读、写、删和
三种不许共享各有一项。清掉当前进程在这一项上的位只要一次原子操作。清完若没人占用，原先立即
拿一次表锁把空项改回没用过，进出各一次 fcntl。读一万个不同的文件，就多一万次上锁、解锁。

[shared.rs](../../base/crates/host/src/shared.rs) 仍然立即擦位。只空出一项时，用进程内已有的互斥锁记下位置，
下次拿到跨进程表锁先做 tidy。量的是关到下次开的整段，两头的时间都算。接连关闭、上次还有一项没清，
或一次关掉多个共享位并空出多项时，当场清理。没改盘上格式，也没改检查共享冲突、登记、复制句柄和删除的次序。

- 位置可立即复用。拿到锁重新看有没有人用。后面还接着别的项时不能把查找的路截断。
- 每个进程至多记一个位置。进程正常退出或中途结束，不需要靠这一个位置恢复权限。空项可供插入，
  后来进程占槽仍按原规矩扫表。散列冲突形成的空洞和进程异常退出留下的旧项不在这一个的上限内。
- 旧版连开关 3000 次后余 0 项，新版此时只余 1 个无主的空项，再拿一次表锁后余 0。
  换成新预期后旧版 `3 passed; 1 failed`，差的是清理时机。另测同一文件换槽独占写、文件映射复用空位、两条记录散列起点相同后先关前一条。

## 怎么量

沿用 [B173 原基准](files.md)，新增 `read` 组。x86_64 release 经 Rosetta 直接走 Calls::by_number，
按 1、4、8 线程顺序测，工作线程各有一个子目录，总共一万个文件，大小按 1～8 KiB 循环。
先建写关，再在相同文件上开读关五遍，每遍核对读到的长度，最后只开属性并关闭作对照。三种操作分别计时。
每次启动重新建文件，清理在计时外。未清系统缓存，没跑真实应用。基准、用的目录、编译选项都相同。
两版唯一的运行代码差别是 shared.rs。奇数对旧版先跑，偶数对新版先跑，不开采样和逐调用计时。
每遍按墙钟微秒除以一万，多线程代表吞吐。进程 Unix 调用数用 proc_pidinfo 前后差同样除以一万。
每次启动的开读关取五遍中位，再按版本跨次取中位，耗时和调用数分开取。第五对清理临时文件期间有一次目录大小查询。

| 线程 | 每项 | 前六对，微秒 | 后六对，微秒 | 十二对，微秒 | 新版较快的对数 | 十二对，Unix 次数 |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 开读关 | 21.27 → 22.23 | 24.65 → 22.63 | 22.39 → 22.55 | 7 | 8.001 → 6.000 |
| 4 | 开读关 | 11.05 → 10.97 | 11.81 → 11.36 | 11.21 → 11.12 | 6 | 9.780 → 8.122 |
| 8 | 开读关 | 12.04 → 11.28 | 13.47 → 11.64 | 12.13 → 11.38 | 9 | 11.915 → 9.902 |
| 1 | 建写关 | 69.99 → 69.99 | 76.71 → 72.26 | 75.08 → 70.70 | 8 | 13.003 → 11.003 |
| 4 | 建写关 | 26.02 → 34.21 | 35.39 → 31.79 | 31.48 → 34.21 | 5 | 13.799 → 12.495 |
| 8 | 建写关 | 40.06 → 39.44 | 41.33 → 39.13 | 40.14 → 39.44 | 7 | 14.362 → 12.797 |
| 1 | 只开属性再关 | 16.65 → 17.20 | 16.84 → 17.03 | 16.76 → 17.18 | 5 | 3.001 → 3.001 |
| 4 | 只开属性再关 | 8.02 → 8.54 | 8.50 → 9.25 | 8.02 → 8.79 | 2 | 3.598 → 3.711 |
| 8 | 只开属性再关 | 8.97 → 9.02 | 9.51 → 9.65 | 9.03 → 9.15 | 6 | 4.214 → 4.289 |

开读关各对中位，微秒。

| 对 | 1 线程 | 4 线程 | 8 线程 |
| ---: | ---: | ---: | ---: |
| 1 | 23.5779 → 21.9214 | 12.9656 → 9.5533 | 12.0144 → 10.0968 |
| 2 | 23.4537 → 19.1538 | 11.3299 → 11.0471 | 12.2498 → 11.3521 |
| 3 | 20.7148 → 21.4982 | 11.0828 → 11.5930 | 12.0694 → 11.2012 |
| 4 | 20.5379 → 22.5871 | 11.0133 → 8.1596 | 12.1896 → 9.7649 |
| 5 | 21.0920 → 22.6392 | 10.6672 → 11.1872 | 11.1079 → 11.4120 |
| 6 | 21.4541 → 22.5368 | 9.5064 → 10.8938 | 10.6035 → 11.4052 |
| 7 | 26.6059 → 23.7250 | 11.5283 → 12.8697 | 13.4942 → 9.8389 |
| 8 | 27.1070 → 20.6099 | 12.0862 → 10.2019 | 13.4409 → 11.5245 |
| 9 | 18.8940 → 25.8463 | 6.8193 → 11.4165 | 9.7933 → 12.3411 |
| 10 | 23.3163 → 22.5548 | 9.4922 → 11.3077 | 11.3473 → 11.2967 |
| 11 | 25.9822 → 22.6960 | 12.5159 → 8.8005 | 14.4610 → 11.7532 |
| 12 | 21.1700 → 20.4563 | 12.5236 → 11.6576 | 13.5872 → 13.3687 |

三档开读关各 12 对的 Unix 调用次数都下降。8 线程用时少 6.19%，12 对中有 9 对快。
单线程多 0.72%，4 线程少 0.80%，没有稳定提速。4 线程建写关中位多 8.68%，前后两批方向相反。
只开属性的对照也多 9.58%，它不登记共享位。不能排除调度和系统负载的影响，也不能排除建写关退步。
保留改动的依据是调用次数下降和 8 线程的结果。未证明上一轮波动的原因，仍要测真实安装、跨进程并发和 4 线程写入。

复现前后对照时，沿用同一份新版 tools/base-bench，分别用 cffb37c8 和新版的 shared.rs
在独立工作树编 nt，保存为 before、after，按上面的顺序各跑 12 次 `./before 0 read`、`./after 0 read`。
每次应有 21 行数据和 END，数据第六列是微秒，第七列是 Unix 次数。

## 验证范围

x86_64 初编 dev 19.66 秒。底座格式和两架构全目标
Clippy 禁警告通过。C 基准的 Mac、MinGW x86_64 和直接接 NT 三种编法都通过。计时只报后者。

| 通过项 | x86_64 | aarch64 |
|---|---:|---:|
| base-nt 的 file、share 单元测试 | 19 | 19 |
| base-host 的共享表、名字、文件及改名等单元测试 | 161 | 160 |
| file_identity | 5 | 5 |
| symlinks | 47 | 47 |

host 相差的一项是 x86_64 才有的 a_handed_over_handle_keeps_the_name。两边手动计时和挂盘各忽略一项。
跳过另起进程验符号链接删除、目录外路径、套接字、部分长时间争用、继承、废纸篓和共享盘等。
表测试里已有的子进程退出题通过。入口仍有 NtOpenFile、NtCreateFile、NtQueryInformationFile 和 NtSetInformationFile
的 0x33 未做用法提示。

第一次 x86_64 组测，files::tests::deleting_is_set_while_the_name_keeps_changing 在别的线程反复挪动名字时，
3000 对设删除、取消删除有 1 对返回了错误。该断言在关闭文件前，没改这条路径。原样单跑三次、整组重跑一次都过，
aarch64 也过。未确定首次失败原因，保留复测命令。终版 x86_64 输出节录如下。

```text
test shared::tests::share_cleanup_keeps_a_reused_entry ... ok
test shared::tests::share_cleanup_preserves_a_collision_until_both_close ... ok
test shared::tests::share_entries_are_tidied_on_the_next_table_lock ... ok
test result: ok. 161 passed; 0 failed; 1 ignored; 0 measured; 734 filtered out; finished in 13.68s
```

[普通文件和目录的真机答案](../../tools/nt-answers/windows/windows-2025.tsv)从 share_read_then_read 到
share_dir_sync_list 共 46 行。临时副本只去掉调用 xproc_one 的一行，编两种位数的探针跑 only Share。
原卷 MinGW 有别名等编译警告。按原顺序逐行与仓库内 Server 2022、2025 对照，结果如下。另附小题的得分和下限。

```text
45 x86_64.txt
x86_64 2022 ok
x86_64 2025 ok
45 i686.txt
i686 2022 ok
i686 2025 ok
deleting.c	16	16
deleting.c	16	16
rename.c	95	95
rename.c	95	95
two-files/corners.c	8	8
two-files/posix.c	51	51
```

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
没有跑跨 Windows 进程的交接、共享读和并发存盘。

## 沙盒外复测

在有 rt、night-tools 和两套 MinGW 的本工作树根运行。用原卷的 only Share，包含另一个进程只允许读的题。
同进程两次打开表不能替代这道题。另测并发存盘。小题的细账在脚本给出的 target-cx/small.*，核对后只清本次的目录。

```sh
(
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/share-close.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
for arch in x86_64 aarch64; do
  (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- shared::tests::share_ deleting_is_set_while --test-threads=1)
done
make -j 3 -f tools/base-bench/files.mk nt
(cd "$CARGO_TARGET_DIR/filebench" && ./nt 0 read)
bash night-tools/small.sh rename.c deleting.c two-files/posix.c two-files/corners.c
bash night-tools/small.sh two-files/save.c two-files/replace.c
for arch in x86_64 i686; do
  CC="$arch-w64-mingw32-gcc" bash tools/nt-answers/answers.sh build "$work/$arch.exe"
  (
    cd "$work"
    export KEAINIE_HOME="$(mktemp -d "$work/home.XXXXXX")"
    "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe" only Share </dev/null > "$arch.raw"
    tr -d '\r' < "$arch.raw" | grep '^Nt' > "$arch.txt"
  )
  answers=windows
  if test "$arch" = i686; then answers=windows32; fi
  for year in 2022 2025; do
    sed -n '/^NtCreateFile\/share_read_then_read[[:space:]]/,/^NtOpenFile\/share_dir_sync_list[[:space:]]/p' "tools/nt-answers/$answers/windows-$year.tsv" > "$work/expected"
    diff -u "$work/expected" "$work/$arch.txt"
  done
done
)
```
