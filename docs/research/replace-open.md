# 存盘时换上开着的新稿（B141⑭）

2026-12-28。[上轮](replace-target.md)固定了换稿时机，测只读状态和文件号。这轮问另一件事。原稿和新稿都能写，
新稿已经有人开着，重查时能不能看到这次打开？原来的改名和硬链接各查一次共享，两边都有可能在后续改动中漏掉重查。

## 依据和范围

- 真 Windows Server 2025 [改名](../../tools/nt-answers/rename/windows-2025.tsv)的 open_1、open_3、open_no_delete_3
  和 [POSIX 题](../../tools/nt-answers/two-files/posix.windows-2025.txt)的 ren_1_open7、ren_3_open7、ren_3_open3。
- [硬链接](../../tools/nt-answers/windows/windows-2025.tsv)的 link2_ex_open_target_replace、link2_ex_open_target_posix
  和[共享方式](../adr/0245-share-modes.md)、[硬链接标志](../adr/0256-link-flags-and-names.md)。
  第 72 类目标只共享读写时，沿用已有单测 link_flags_replace_open_and_read_only_targets 的预期。
  仓库里这份真机卷问的是允许共享删除的打开。[补题](questions-for-windows.md#self-d-030b141)再问不允许时的返回值，未据底座的结果改变行为。
- 真机答案只说明目标已经打开时怎么办。换稿在 Mac 上发生，在单测里用同一线程排好次序，不推断 Windows 会让另一个程序在此时换稿。

## 固定次序

在 [files.rs](../../base/crates/host/src/files.rs) 的 rename_rechecks_open_draft 和 link_rechecks_open_draft 中，
tmp 是 ours，doc 和 bak 是同一份 old，new 是已经按本轮共享方式打开的 next。
第一次判断允许覆盖以后、[核对目标](../../base/crates/host/src/files/moves.rs)以前，把 new 移到 doc。
只做一次文件操作，不起别的线程。底座发现文件号变了，重来时必须查 next 的共享方式。

| 标志 | 新稿共享 | 两个入口的预期 | 关句柄以后 |
|---|---|---|---|
| 1 替换 | 读写删 | C0000022 | tmp、doc、bak 都在，doc 仍为 next |
| 3 替换加 POSIX | 读写 | C0000043 | 三个名字同上，硬链接的状态码另等真机 |
| 3 替换加 POSIX | 读写删 | 成功 | doc 为 ours，改名后 tmp 消失，硬链接后 tmp 和 doc 同号 |

六种情况都检查打开的句柄能读到 next，bak 留着 old，目录里没有多出的名字。还核对共享表里没有留下两份稿件的删除占用。
普通覆盖不能看见另一个硬链接名开着就拒绝，POSIX 替换则要按文件看能否取得删除权限。
因此在 Found::replacement 里保留两种查法。每次重试都按正在覆盖的目标查，取得的共享占用由调用者留到这一轮结束。
目标是源文件自己的名字时仍先走各自的分支。目录、挂盘和跨盘的判断沿用原顺序。

这次没有消除最终核对和 Mac 改名之间的空当，没复测并发覆盖率、跨进程、外接盘或真实编辑器。没有改动接口、补丁和发布包。

## 实测

从 8f95f47b 开始，x86_64 base-host 编译完成，用时 20.82 秒。先加换稿测试，aarch64 重构前 rechecks_ 是
`6 passed; 0 failed`，含原有四项只读测试。没有复现新故障。自动脚本把初版收进 41357b4c，随后调整格式和断言，
改用打开的 fd 的副本直接读旧稿，核对释放共享占用。以下为最后一版。

- base 格式通过。两架构全目标 clippy，均带 -D warnings。x86_64 输出 `target(s) in 16.84s`，aarch64 输出 `target(s) in 9.00s`。
- 两边单线程各跑 files 下 tests、moves、names、within 四组共 `121 passed; 0 failed`，file_identity `5 passed; 0 failed`，
  symlinks `43 passed; 0 failed`。过滤了另起进程、外部设备和路径、工作区交接、计时和部分长时间争用等。共享表模拟不算跨进程。
- 底座 rt 原卷成绩如下，三列是题、得分、下限。按行对比，改名两份 95 行全对。
  linkroot 各 140 行，Linkroot/itself_dot_dot 真机 00000000、底座 c0000033。posix 共 51 行，
  PX/folder_open3 真机 `32 there=0 again=183 inside=0 removed=0`、底座 `0 there=2 again=0 inside=0 removed=0`。
  两处差异与[上轮记录](replace-target.md)相同，本轮没在重构前跑这三卷。日志另报「底座还没做这个系统调用的这种用法：NtDeviceIoControlFile（0x7）」。

```text
linkroot.c	139	139
linkroot.c	139	139
rename.c	95	95
rename.c	95	95
two-files/posix.c	50	50
```

补题按第 65、72 类分别问，新稿 N，原目标 O，源名不在时记 -。两种位数都用 -Wall -Wextra -Werror 编过，退出 0，cmp 一致。
以下只记录底座输出，未跑真 Windows。

```text
OpenLink/65_1_3	c0000022 io=c0000022 src=N doc=O held=O after=O
OpenLink/65_1_7	c0000022 io=c0000022 src=N doc=O held=O after=O
OpenLink/65_3_3	c0000043 io=c0000043 src=N doc=O held=O after=O
OpenLink/65_3_7	00000000 io=00000000 src=- doc=N held=O after=N
OpenLink/72_1_3	c0000022 io=c0000022 src=N doc=O held=O after=O
OpenLink/72_1_7	c0000022 io=c0000022 src=N doc=O held=O after=O
OpenLink/72_3_3	c0000043 io=c0000043 src=N doc=O held=O after=O
OpenLink/72_3_7	00000000 io=00000000 src=N doc=N held=O after=N
```

## 沙盒外复测

沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。在备有 rt 和 night-tools 的仓库根目录运行。
下列命令先复测换稿和原卷，再跑跨进程的 save 和 replace，分数下限分别为 45 和 139。最后跑补题，和[真机题](questions-for-windows.md#self-d-030b141)同位数输出对照。
small.sh 会清自己的测试家，另留细账，看完按它打印的本轮路径清理。

```sh
(
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/openlink.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME"
for arch in x86_64 aarch64; do
  (cd base && cargo test --offline --locked -j 3 -p base-host --target "$arch-apple-darwin" --lib -- \
    rechecks_ a_posix_rename_replaces_what_is_open link_flags_replace_open_and_read_only_targets --test-threads=1)
done
bash night-tools/small.sh rename.c linkroot.c two-files/posix.c
bash night-tools/small.sh two-files/save.c two-files/replace.c
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/openlink.c -lntdll -o "$work/$arch.exe"
  (cd "$work" && "$CARGO_TARGET_DIR/bin/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe" </dev/null)
done
)
```
