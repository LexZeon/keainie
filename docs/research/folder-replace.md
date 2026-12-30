# 目录覆盖时换了源、目标或父目录（B141）

2026-12-28。真 Windows Server 2025 的[改名卷](../../tools/nt-answers/rename/windows-2025.tsv)和
[32 位卷](../../tools/nt-answers/small32/rename.windows-2025.txt)里，第 65 类标志 3 覆盖空目录成功。
目标打开并允许共享删除也成功（folder_over_open_folder_3），非空目录答 C0000101。
[目录双开](directory-sharing.md)的 share_dir_rw_delete 表明，只共享读写时再要求删除会冲突。
[swap.c 的答案](../../tools/nt-answers/swap/windows-2025.tsv)和 [ADR 0375](../adr/0375-rename-parent.md)
要求按句柄改名时跟着原目录走。

这次复查 a510843b 和 ae928380 之后的目录覆盖。固定的是 Mac 这一边更换目录的时机。
先后两次打开和覆盖不是同一道题。目标不许共享删除时，第 65 类的具体状态和 IO_STATUS_BLOCK
仍等已有的 [dirshare.c 补题](questions-for-windows.md#self-d-031b141)，这次没改错误码。

## 修前发生了什么

aarch64，在原目录覆盖分支调用已有的测试插入点，未改判断。三例的原输出节录如下。

```text
folder_replace_rechecks_source
  left: (Some(()), (false, true, true))
 right: (None, (true, false, true))
folder_replace_rechecks_parent
  left: Ok(Some((16777229, 279386600)))
 right: Ok(Some((16777229, 279386598)))
folder_replace_rechecks_target
  left: (Ok(()), (false, true, false))
 right: (Err(Status(3221225539)), (true, false, true))
test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 788 filtered out; finished in 0.01s
```

- 源目录改叫 aside，原位置放入带 keep 的新目录。底层答完成，keep 从原位置跑到了目标里，原句柄指向的目录还在 aside。
  现在底层交回重试，keep 留在原处。此例只问底层是否动了手。
- 目标上层目录的句柄还在，旧路径下又有同名子目录。查共享时用了旧路径上的文件号，和要替换的相差两个号。
  现在文件号固定时直接用刚才查到的设备号、文件号。改名和硬链接共用这处检查。
- 在第一次允许覆盖以后，拿已经打开的空目录换掉目标。原先即使只共享读写也把它盖掉了。
  现在和事先换好再改名的结果一致。共享 3 时保住源里的 ours 和新目标的文件号，共享 7 时照常替换，ours 随源移动。

[files.rs](../../base/crates/host/src/files.rs) 现在把查过的目标传到 [moves.rs](../../base/crates/host/src/files/moves.rs)。
目录覆盖前用 Live::same 查源，再用已有的 Target::replace 在原父目录里查目标。
对不上交回原循环，释放这轮删除占用，最多重认 16 次。目录不走克隆文件留副本的分支。非空仍交 Mac 拒绝。

最后一次检查和改名之间仍能换人，未解决 B141⑭ 的并发存盘。文件号不固定的盘仍按原来的路径和账本查共享。
没试外接盘、真实软件和跨进程，也没改无目标的新名、只改大小写或目录盖普通文件的分支。

## 多花了多少

aarch64 未优化测试版，临时计时函数放在 files.rs 的 tests 里，修前带同样的插入点。单线程每次建好两个空目录，
用 opened 打开源，用 Found::at 找目标。只计 rename 调用（replace 和 posix 都开），每组 300 次取平均，单位微秒。
每对调换先后，失败 0/20 组。中位 156.66 → 158.09 微秒，十对中六对慢。未量应用整体耗时。

| 组 | 修前 | 修后 |
|---|---:|---:|
| 1 | 174.277 | 161.784 |
| 2 | 157.624 | 155.724 |
| 3 | 155.373 | 168.341 |
| 4 | 165.255 | 171.107 |
| 5 | 161.877 | 171.802 |
| 6 | 161.611 | 160.462 |
| 7 | 155.691 | 145.829 |
| 8 | 144.337 | 148.536 |
| 9 | 141.487 | 145.898 |
| 10 | 141.838 | 150.805 |

## 验证范围

x86_64 基线编译 20.84 秒。base 的 cargo fmt --all --check 和两种架构的全目标 Clippy 禁警告通过。
两边分别跑 base-nt 的 file、share 和 base-host 的 files 下 tests、moves、names、within 及 shared 的 share_。
前一组各 19 项，后一组各 128 项。x86_64 输出节录如下。

```text
test files::moves::tests::folder_replace_rechecks_source ... ok
test files::tests::folder_replace_rechecks_parent ... ok
test files::tests::folder_replace_rechecks_target ... ok
test files::tests::time_read_opens ... ignored, 手量打开已有文件的时间
test result: ok. 128 passed; 0 failed; 1 ignored; 0 measured; 765 filtered out; finished in 12.33s
```

不跑另启进程、挂盘、设备和目录外路径、长时间争用、交接、套接字和废纸篓等项。共享表模拟不算跨进程实测。

入口测试 file_identity 各 5 项、symlinks 各 47 项通过。后者跳过跨进程删除和挂盘，旧题有 NtCreateFile、NtOpenFile、
NtQueryInformationFile、NtSetInformationFile 的 0x33 未实现用法提示。工作中 target-cx 数次消失，重建后续跑了中断的测试。

小题得分和下限如下。逐行对照，改名和后两题无差异，含两种位数的 folder_over_open_folder_3。
linkroot 两份共用的差异仍是 Linkroot/itself_dot_dot，真机 00000000，底座 c0000033，和[上轮记录](replace-open.md)一致。
另见 NtDeviceIoControlFile（0x7）未实现提示。

```text
linkroot.c	139	139
linkroot.c	139	139
rename.c	95	95
rename.c	95	95
two-files/corners.c	8	8
two-files/posix.c	51	51
```

## 沙盒外复测

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。
在有 rt 和 night-tools 的仓库根运行，另跑跨进程 save、replace，分别对照 45 和 139 行。
小题脚本的细账另存 target-cx/small.*，核对后只清理本次的目录。真 Windows 另按[题单](questions-for-windows.md#self-d-031b141)复测。

```sh
(
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/folder-replace.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME"
for arch in aarch64 x86_64; do
  (cd base && cargo test -j 3 --target "$arch-apple-darwin" -p base-host --lib folder_replace_rechecks -- --test-threads=1)
done
bash night-tools/small.sh rename.c linkroot.c two-files/posix.c two-files/corners.c
bash night-tools/small.sh two-files/save.c two-files/replace.c
)
```
