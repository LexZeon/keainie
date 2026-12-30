# 映像还在用时保留原文件（B141⑦）

2026-12-28。[deleting.c](../../tools/nt-answers/deleting.c) 把自己复制到 a.txt，用 SEC_IMAGE 建文件映射，关掉文件句柄。
[Windows Server 2025 留存卷](../../tools/nt-answers/deleting.windows-2025.txt)第 12、13 行，无论有没有再映射视图，
DeleteFileW 都答 5，能查属性、能列到，原名上新建答 80。对照第 10、11 行，普通数据映射允许删除并重建，视图仍读到 original。
[上次复测](folder-dispose.md)差的就是这两行。

## 占用到什么时候

- 按[补丁 0032](../../base/wine-patches/0032-kernelbase-move-to-another-volume.patch)，DeleteFileW 在底座上经第 64 类照 POSIX 删。
  [第五十三批](../adr/0253-delete-edges-and-set-attributes-access.md)的 dispose2_posix_sec 等题只问过数据映射。
  原来底座对 POSIX 删除一律放行。映像摆进另一份共享内存，创建结束时原文件的映射记录也已经撤掉。
- 建成 SEC_IMAGE 后，按原文件的设备号和文件号在本进程计数。每个 section 记一次，视图也持有 section。
  最后一份放掉时销账。按微软 FILE_DISPOSITION_INFORMATION_EX 对不能删除的映射文件的说明，设删除时答 STATUS_CANNOT_DELETE，
  不挂待删标记。Win32 的错误号和文件去留有留存卷，直接调用 NT 接口的各组标志另列[补问](questions-for-windows.md#self-d-043b141)。
- 最近一份小映像可能留在 Images 里。若把占用挂在缓存上，程序放掉最后一个 section 后还会删不掉文件。
  现在不为占用保留额外文件描述符，不改变缓存、普通数据映射、跨进程共享表和截短检查。
- 只处理同进程的设删除。未处理跨进程、改名覆盖、打开时指定关时删和 SEC_IMAGE_NO_EXECUTE。
  未验证设删除和创建映像同时进行、Mac 端删掉原件后文件号复用、外接盘或真实安装更新。
  留存卷不能确定单独的 NT 状态码或其他标志的组合，未按底座自己的输出调整它们。

## 实测

初编 x86_64 base-host 为 0.02 秒。先加回归，aarch64 第一次设删除就失败，以下是修前断言和两种位数相同的原卷差异。

```text
  left: Ok(())
 right: Err(Status(3221225761))
映像只有 section：删 0，属性 2，列 2，建新的 0，再删 0，放掉以后 2，外面的文件夹 0
映射着的映像：删 0，属性 2，列 2，建新的 0，再删 0，放掉以后 2，外面的文件夹 0
```

修后两份各 18 行，去掉回车后与原卷逐字节相同。small.txt 两处下限随之从 16 提到 18。

```text
映像只有 section：删 5，属性 0，列 0，建新的 80，放掉以后 0，外面的文件夹 145
映射着的映像：删 5，属性 0，列 0，建新的 80，放掉以后 0，外面的文件夹 145
```

底座 cargo fmt --all --check 和两架构全目标 clippy -D warnings 通过。两边各 139 项通过，0 失败。
base-nt 的 file、image、section、space、share 合计 70，base-host 文件删除和页映射 16，
file_identity 5，images 1，symlinks 47。跳过单独计时和手动挂盘，筛掉跨进程删除。
入口测试仍有 NtCreateFile、NtOpenFile、NtQueryInformationFile、NtSetInformationFile 的 0x33 未实现提示。
images 用项目自己的小 DLL，核对只剩 section、两份共用、只剩视图、未撤的数据映射、缓存仍在和无效映像创建失败。
拒绝后重读原文件，核对内容和待删位。下面是 x86_64 的 images 输出和提高下限后用原输出复核的结果。

```text
test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.07s
deleting.txt 逐字节一致 18 下限 18
deleting-32.txt 逐字节一致 18 下限 18
```

[imagedel.c](../../tools/nt-answers/imagedel.c) 以 -Werror 编过，两份在底座退出 0，各 63 行，去掉回车后完全相同。
下列是只剩视图时的底座输出。删除失败，覆盖成功，关时删成功。这两种成功的情形未修，等真 Windows 对照。

```text
ImageDel/1000000_2_0	win=5 nt=55555555 io=55555555 held=0 src=2 after=0 cleanup=0
ImageDel/1000000_2_1	win=0 nt=55555555 io=55555555 held=0 src=2 after=0 cleanup=0
ImageDel/1000000_2_2	win=0 nt=55555555 io=55555555 held=2 src=2 after=2 cleanup=2
```

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没测跨进程。
清补题的两个家、另清 Rust 测试家和两份小题细账都被自动审批拒绝，原话 Rejected("approval request failed")，无具体原因。
未重试。target-cx 共 1858956 KiB，未再建新家跑相邻小题。先按夜报清本轮目录。

## 沙盒外复测

在有 rt、night-tools 和两套 MinGW 的工作树根执行。加跑跨进程的文件删除回归和相邻小题，这些没覆盖跨进程映像占用。
小题脚本会清它建的测试家，另留 target-cx/small.* 细账。真 Windows 命令见[题单](questions-for-windows.md#self-d-043b141)。

```sh
(
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
tmp=$(mktemp -d "$CARGO_TARGET_DIR/image-delete.XXXXXX")
trap 'rm -rf "${tmp:?}"' EXIT
export KEAINIE_HOME="$tmp/home" TMPDIR="$tmp" KEAINIE_BASE_TRASH_TEST="$tmp/trash"
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
(
set -e
cd base
cargo fmt --all --check
for arch in aarch64 x86_64; do
  target="$arch-apple-darwin"
  cargo clippy --offline -j 3 --all-targets --target "$target" -- -D warnings
  cargo test --offline -j 3 --target "$target" -p base-nt --lib -- file::tests section::tests image::tests space::tests share::tests --test-threads=1
  cargo test --offline -j 3 --target "$target" -p base-host --lib -- files::tests::deleting_ files::tests::dispose_ files::tests::delete_on_close_ files::tests::read_only_files files::tests::a_disposed_file files::tests::posix_belongs files::tests::two_names_made_one pages::tests::section_memory pages::tests::views_share --test-threads=1
  cargo test --offline -j 3 --target "$target" -p base-host --test images --test file_identity --test symlinks -- --skip a_deletion_set_by_another_process --test-threads=1
done
cargo test --offline -j 3 --target x86_64-apple-darwin -p base-host --test symlinks -- a_deletion_set_by_another_process --test-threads=1
)
for q in deleting.c two-files/posix.c two-files/corners.c rename.c; do
  bash night-tools/small.sh "$q"
done
set -eu
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
base="$CARGO_TARGET_DIR/bin/keainie-base"
work="$TMPDIR/imagedel"
mkdir "$work"
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/imagedel.c -lntdll -o "$work/$arch.exe"
  (
    export KEAINIE_HOME="$(mktemp -d "$work/home.XXXXXX")"
    cd "$KEAINIE_HOME"
    "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe" </dev/null > "$work/$arch.raw" 2> "$work/$arch.err"
    tr -d '\r' < "$work/$arch.raw" > "$work/$arch.txt"
    wc -l "$work/$arch.txt"
    test "$(grep -c '^ImageDel/' "$work/$arch.txt")" = 63
  )
done
diff -u "$work/x86_64.txt" "$work/i686.txt"
cat "$work/x86_64.txt"
)
```
