# 目录改名后，判空看原来打开的目录（B141）

2026-12-28。[第五十一批](../../tools/nt-answers/q_dispose.h)的 dispose_folder、dispose_folder_not_empty
在 Server 2022、2025 的两种位数都一样。空目录能设删除，非空答 C0000101。
[关时删](../../tools/nt-answers/two-files/corners.windows-2025.txt)还有两个对照。另留一个句柄，
带 FILE_DELETE_ON_CLOSE 的先关，关时非空，随后清空再关最后一个，目录还在。关时为空，等最后一个关才删。
[swap.c](../../tools/nt-answers/swap.c) 在目录对换时核对按句柄操作的对象。这次用 Mac 上的两次改名控制时机，
Windows 的依据是上面分开问过的答案，没在 Windows 上控制到同一个时刻。

## 哪一步看错

原来设删除先查名字，关时删先问 Mac 这时叫什么，两处都拿路径去读目录。名字刚换走时，读的就是顶上来的那一个。
测试打开 old 两次，判空前把 old 移到 moved，再把 new 移到 old。两者一个空、一个有 keep，内容是 KEEP。
核对两个目录的设备号和 inode、原文件内容、按名字重开和关最后一个句柄的结果。只有测试版在本线程做这两次改名。

| 原目录 | 入口 | 修前 aarch64 | 修后 |
|---|---|---|---|
| 空 | 设删除 | 误报 C0000101 | 成功，最后关闭后消失 |
| 有 keep | 设删除 | 误报成功 | C0000101，清空再关仍在 |
| 空 | 关时删 | 仍能打开，最后还在 | 待删 C0000056，最后关闭后消失 |
| 有 keep | 关时删 | 误报待删，清空再关后消失 | 可打开，清空再关仍在 |

修前最后一行中，移走 keep 是测试主动做的。没观察到非空目录里的文件被底座删掉。

## 改法

- 依照 Mac 的 openat、fdopendir 和 readdir，从原目录描述符另开一次点目录。与按大小写找名字共用读取和关闭，
  只略过点和双点。读不到时，显式设置返回错误，关闭时不新增删除标记。没有递归，也不靠路径猜内容。
- 显式设删除仍按路径查删除权限，查完核对是不是原目录，换人就用原来的重试流程重找。
  关时删、进程退出的收尾共用判空。保留原来的最后关闭时再核对名字和删除流程。
- 另测只供查找的目录、点开头的文件、断掉的符号链接、拿普通文件当目录打开出错、判空前后继续列举。
  没模拟读到半截磁盘报错。目录内容在判空后仍可能变化，权限检查和改名之间也没有互斥。
- [上轮](share-close.md)的普通文件来回改名测试仍跑 3000 对，失败时多报轮次和设、撤两次的状态。
  普通文件不经过目录判空，不能据此解释上轮的一次失败。

## 验证

修前只加测试和换名步骤，修后相同四种摆法。aarch64 输出节录如下。

```text
test result: FAILED. 0 passed; 4 failed; 0 ignored; 0 measured; 792 filtered out; finished in 0.01s
test files::tests::dispose_moved_empty_folder ... ok
test files::tests::dispose_moved_empty_folder_on_close ... ok
test files::tests::dispose_moved_full_folder ... ok
test files::tests::dispose_moved_full_folder_on_close ... ok
```

底座 x86_64 初编 17.94 秒。cargo fmt --all --check 和两种架构的全目标 clippy 禁警告均通过。
两边 base-nt 的 file、share、listing 各合计 35 项，base-host 的 files 下 tests、names、nolinks、within、moves、lent
各合计 139 项通过。普通文件反复改名的 3000 对两边都过，未复现上轮失败。
再设 KEAINIE_BASE_TEST_PLAIN=1，两边各过 6 项，含同样四种换名和原有的只读、目录待删测试。
跳过要手量时间、另起进程、访问目录外路径、套接字、废纸篓、共享文件夹及部分长时间争用的测试。

入口 file_identity、symlinks 两边各过 5、47 项。跳过另启进程的删除题和挂盘。仍有 NtCreateFile、NtOpenFile、
NtQueryInformationFile、NtSetInformationFile 的 0x33 未实现提示。MinGW 编原卷时仍有 q_infoset.h 严格别名等警告。

原卷 only Dispose 的 18 行按原序逐字节比对。小题三列是题名、对上的行数和下限。

```text
      18 x86_64.txt
x86_64 2022 ok
x86_64 2025 ok
      18 i686.txt
i686 2022 ok
i686 2025 ok
two-files/corners.c	8	8
deleting.c	16	16
deleting.c	16	16
two-files/posix.c	51	51
rename.c	95	95
rename.c	95	95
```

corners、posix 和两份 rename 逐字节相同。deleting 两份各 16/18，仍差 B141⑦ 的「映像只有 section」
和「映射着的映像」，真机删答 5，底座答 0。没改映像占用的处理。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
未验跨进程、真实安装或卸载、区分大小写的卷和外接盘。未在真 Windows 上重跑。

## 沙盒外复测

在有 rt、night-tools 和两套 MinGW 的工作树根执行。先跑两个架构的固定换名及文件改名测试，再跑原卷和小题。
最后的 swap 含另一个进程，xgone 另验传递后关闭。小题脚本的细账在它输出的 target-cx/small.*，核对后只清本次的目录。

```sh
(
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/folder-dispose.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
for arch in aarch64 x86_64; do
  (cd base && cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- dispose_moved_ checking_empty deleting_is_set_while --test-threads=1)
done
for question in two-files/corners.c deleting.c two-files/posix.c rename.c; do
  bash night-tools/small.sh "$question"
done
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
for arch in x86_64 i686; do
  CC="$arch-w64-mingw32-gcc" bash tools/nt-answers/answers.sh build "$work/$arch.exe" > "$work/$arch.build" 2>&1
  (
    cd "$work"
    export KEAINIE_HOME="$(mktemp -d "$work/home.XXXXXX")"
    "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe" only Dispose </dev/null > "$arch.raw" 2> "$arch.err"
    tr -d '\r' < "$arch.raw" | grep '^NtSetInformationFile/dispose_' > "$arch.txt"
    wc -l "$arch.txt"
  )
  answers=windows
  if test "$arch" = i686; then answers=windows32; fi
  for year in 2022 2025; do
    grep '^NtSetInformationFile/dispose_' "tools/nt-answers/$answers/windows-$year.tsv" > "$work/expected"
    diff -u "$work/expected" "$work/$arch.txt"
    echo "$arch $year ok"
  done
done
bash night-tools/small.sh swap.c
bash night-tools/small.sh chromium/xgone.c
)
```
