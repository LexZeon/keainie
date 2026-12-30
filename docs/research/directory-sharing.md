# 打开目录时约定的共享方式（B141）

2026-12-28。依据 [q_share.h](../../tools/nt-answers/q_share.h) 的 NtOpenFile/share_dir_*。
真 Windows 的 [2022](../../tools/nt-answers/windows/windows-2022.tsv)、[2025](../../tools/nt-answers/windows/windows-2025.tsv)
和 [32 位两卷](../../tools/nt-answers/windows32/) 各 12 行相同。第二次打开遇到不合的共享方式答 C0000043，
第一次关了再试就能开。[posix.c](../../tools/nt-answers/two-files/posix.c) 的 [folder_open3](../../tools/nt-answers/two-files/posix.windows-2025.txt)
还问了删不掉时原名是否在，以及往里面建文件能不能成。

## 原来漏掉什么

[ADR 0245](../adr/0245-share-modes.md) 当时只问了普通文件。后来 [ADR 0249](../adr/0249-dispose-on-close.md)
修了目录清理，12 组能对上其中 7 组。剩下 5 组都是应该拒绝却拿到了句柄。只许读的时候又要添文件，
或已经拿到添文件的权限，第二次只许读，这两个方向都得查。

[files.rs](../../base/crates/host/src/files.rs) 里原有三处排除了目录。新建和打开已有目录现在都按实际打开的对象记账，
共享检查接受目录类型。沿用微软 NtCreateFile 的 ShareAccess 和 [Using Share Access 对应的检查](../../base/crates/nt/src/share.rs)，
FILE_LIST_DIRECTORY 和 FILE_ADD_FILE 的位分别对应读和写，DELETE 仍算删。只要同步的打开不占共享。
目录句柄的约定管的是这个目录，子文件有自己的记录。共享表和句柄生存期没有改。

[系统调用入口](../../base/crates/host/tests/symlinks.rs) 的 folder_sharing 三项，修前 x86_64 输出节录：

```text
两次权限和共享、实答、真机：[(1, 0, 1, 7, 0, c0000043), (1, 7, 1, 0, 0, c0000043), (1, 1, 2, 7, 0, c0000043), (2, 7, 1, 1, 0, c0000043), (1, 3, 10000, 7, 0, c0000043)]
test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 46 filtered out; finished in 0.06s
```

另外两项分别从新建目录和经符号链接打开目录起步。新建给的权限能挡住后来不许共享读的打开。
经链接打开再复制句柄，关掉原件，还不能按原路径拿到关时删除的句柄。里面仍能新建文件，最后关掉副本才允许删除目录。

## 复测

posix.c 64 位原先误删了仍在用的空目录。以下先列改前，再列改后。32 是共享冲突，183 表示原名还在。
改后和真机整卷逐行 diff 为空，small.txt 下限从 50 提到 51。对照组允许共享删除，仍能立即重建。

```text
PX/folder_open3 0 there=2 again=0 inside=0 removed=0
PX/folder_open3 32 there=0 again=183 inside=0 removed=0
PX/folder_open7 0 there=2 again=0 inside=0 removed=0
```

同轮小题输出（题名、得分、当时下限）：

```text
deleting.c	16	16
deleting.c	16	16
linkroot.c	139	139
linkroot.c	139	139
rename.c	95	95
rename.c	95	95
two-files/corners.c	8	8
two-files/posix.c	51	50
```

[probe.c](../../tools/nt-answers/probe.c) 新增 `only ShareMore`，单独跑原卷第二批共享题。32、64 位各 20 行加 END，
分别与同位数的 2022、2025 卷对照，20 行都相同，含目录 12 行。原有 `only Share` 含跨进程，留待外测。
[补题](questions-for-windows.md#self-d-031b141)两种位数均以 -Wall -Wextra -Werror 编过，底座各 58 行相同。
下面是底座的答卷末两行。原卷只问了开着的目标目录允许共享删除的情形。没单独为其他权限和覆盖组合另定规则。

```text
DirShare/rename_3	c0000043 io=c0000043 src=1 dst=1
DirShare/rename_7	00000000 io=00000000 src=0 dst=1
```

base 的 x86_64、aarch64 各通过 197 项。nt 的 share 和 file 共 19，host 的 files 下 tests、moves、names、within
和 shared 的 share_ 合计 126，file_identity 5，symlinks 47。跳过另起进程、挂盘、目录外路径、交接、废纸篓、套接字和手工计时。
同进程模拟的共享表没有覆盖跨进程继承、转交和满表。入口旧题有未实现用法提示。中途临时目录消失，重建后编译成功，
测试编译重放过 xcrun、cc 的 DARWIN_USER_TEMP_DIR 警告。原卷编译有已有头文件的别名、缩进和初始化警告。

## 沙盒外复验

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
在有 rt、night-tools 和两套 MinGW 的仓库根运行。这里多跑完整 Share 组，其中 other_process_share_read 问普通文件，
再测两个进程存盘。真 Windows 另按[题单](questions-for-windows.md#self-d-031b141)跑。小题脚本另留本次的细账目录，核对后清理。

```sh
(
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/dirshare.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME"
for arch in x86_64 aarch64; do
  (cd base && cargo test -j 3 --target "$arch-apple-darwin" -p base-host --test symlinks folder_sharing -- --test-threads=1)
done
bash night-tools/small.sh two-files/posix.c rename.c deleting.c linkroot.c two-files/corners.c
bash night-tools/small.sh two-files/save.c two-files/replace.c
for arch in x86_64 i686; do
  CC="$arch-w64-mingw32-gcc" bash tools/nt-answers/answers.sh build "$work/share-$arch.exe"
  "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/dirshare.c -lntdll -o "$work/dirshare-$arch.exe"
  (
    cd "$work"
    export KEAINIE_HOME="$(mktemp -d "$work/home.XXXXXX")"
    base="$CARGO_TARGET_DIR/bin/keainie-base"
    nt="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
    "$base" --ntdll-start "$nt" "$work/share-$arch.exe" only ShareMore </dev/null > local.raw
    tr -d '\r' < local.raw | grep '^Nt' > local.txt
    "$base" --ntdll-start "$nt" "$work/share-$arch.exe" only Share </dev/null > full.raw
    grep 'other_process_share_read' full.raw
    "$base" --ntdll-start "$nt" "$work/dirshare-$arch.exe" </dev/null
  )
  answers=windows
  if test "$arch" = i686; then answers=windows32; fi
  for year in 2022 2025; do
    grep -E '^Nt(OpenFile/share_|CreateFile/share_(all_delete_on_close|no_delete_on_close|.*sync))' "tools/nt-answers/$answers/windows-$year.tsv" > "$work/expected"
    diff -u "$work/expected" "$work/local.txt"
  done
done
)
```
