# 改到新名字时查不清目标（B141⑭，2026-12-28）

[原题](../../tools/nt-answers/q_fileinfo.h)把 w.txt 改到已有的 r1.txt，没有给替换标志。
Server 2022、2025 的 [64 位](../../tools/nt-answers/windows/windows-2025.tsv)和 [32 位](../../tools/nt-answers/windows32/windows-2025.tsv)四份卷子这两行相同。

~~~text
NtSetInformationFile/rename_simple_name	00000000 info=0 old=0 new=1
NtSetInformationFile/rename_exists	C0000035 info=a5a5 old=1 text=xyz
~~~

[列目录](../../tools/nt-answers/windows/windows-2025.tsv)的 NtQueryDirectoryFile/c63_exact 返回原名和文件号。
底座自己在列目录时[放回中断操作的旧稿](aside-names.md)。这里也只能改到空名。
能否认定名字空着，依据 Apple fstatat(2)、renameatx_np(2)。真机卷没问过 Mac 查名报错时的 Windows 错误码。

## 一次列目录把现稿换成旧稿

基线 e9b5ba42f。复查 [self-d-075 的占位链接](holding-prefix.md)和 [self-d-081 的连续换稿](replace-retry.md)。
还有一条路不经过这两步。盘不支持独占改名，文件又建不了占位链接，或者要改名的是目录时，
[hold_and_move](../../base/crates/host/src/files/moves.rs)先查目标，再做普通改名。原来只在查到目标时停下，查名失败就继续。
若只有这一次查名出错，下一次改名却成功，Mac 会换掉现有文件或空目录。

[回归题](../../base/crates/host/src/files/moves/unheld_tests.rs)只在测试线程跳过独占改名和占位，让下一次查目标返回指定错误。
临时目录里的文件、目录、改名和读回都是真的。aarch64 保留旧判断，第一次查名给 EIO，依次是文件、目录和列目录题的输出。

~~~text
  left: (Ok(()), None, Some("新稿"))
 right: (Err(Some(5)), Some("新稿"), Some("原稿"))
  left: (Ok(()), None, Some("新稿"))
 right: (Err(Some(5)), Some("新稿"), None)
  left: (Ok([]), "旧稿")
 right: (Ok([".keainie-3520-ab-1-doc.tmp"]), "现稿")
test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 1095 filtered out; finished in 0.01s
~~~

前两题依次看返回值、源和目标的正文。目录看里面的 note。第三题用本进程号和早于本进程的时刻模拟旧稿无人接手。
仅列一次 `*.TMP`，临时名消失，doc 的正文从「现稿」变成「旧稿」。

## 改后

沿用放回原处时的 vacant。查到目标答 EEXIST，只有 ENOENT 才继续，其余错误原样交回上层。
原来用 RENAME_EXCL 的卷、已占住名字时检查链接原文、明确允许替换的判断都没改。

- 文件和目录各用整条路径、开着的父目录跑。EIO、EACCES、ELOOP 都保留原错误、两头的文件号和内容。恢复后同名仍拒绝，另存原件后重试成功。
- 列目录先遇 EIO，第二次能看清原名已有人用，两次都列出临时名。把现稿另存后再列，旧稿才放回 doc。核对两份文件号和正文。
- 宿主还测改名重试、已有占位、临时名恢复、跨卷失败替身和续装留底。NT 测文件、共享和列目录。只问临时文件所在卷，略过另起进程和手动计时题。依次为 aarch64、x86_64。

~~~text
test result: ok. 119 passed; 0 failed; 0 ignored; 0 measured; 979 filtered out; finished in 1.85s
test result: ok. 49 passed; 0 failed; 3 ignored; 0 measured; 1108 filtered out; finished in 0.38s
test result: ok. 119 passed; 0 failed; 0 ignored; 0 measured; 1090 filtered out; finished in 2.61s
test result: ok. 49 passed; 0 failed; 3 ignored; 0 measured; 1108 filtered out; finished in 0.61s
~~~

这一轮没有模拟「查到空名以后、改名以前」的换稿，B141⑭ 的并发空当仍在。也没在真故障盘上制造读错、断电或测量出现频率。

## 沙盒外复测

在有两套 MinGW、timeout、rt 和 night-tools 的 Mac 验收副本根目录、空的 target-cx 下跑。用默认卷探测，补另起进程的恢复题。
手动题用 hdiutil 创建和挂载临时 FAT32、exFAT 映像，验两卷正常改名和重名，不会主动制造 I/O 故障。
如果映像没卸掉，保留工作目录，等确认卸载后再清理。小题对照 small.txt，两种位数 rename.c 各 95 行，linkroot.c 各至少 139 行。脚本另印细账位置。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OTHER_VOLUME
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/unheld.XXXXXX")
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp" KEAINIE_BASE_TRASH_TEST="$work/trash"
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir "$KEAINIE_HOME" "$TMPDIR" "$KEAINIE_BASE_TRASH_TEST"
trap 'if compgen -G "$TMPDIR/keainie-volume-*/mnt" >/dev/null; then echo "请核对挂载点，保留 $work"; else rm -r -- "${work:?}"; fi' EXIT
(
    cd base
    for arch in aarch64 x86_64; do
        cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
            files::moves:: files::tests::aside_names:: files::tests::a_new_name_is_held_before_moving \
            files::tests::replace_retry:: reboot::tests::aside_ --test-threads=1
    done
    cargo test --locked --offline -j 3 --target x86_64-apple-darwin -p base-host --test symlinks -- \
        --ignored --exact on_a_disk_without_lasting_file_numbers --test-threads=1
)
bash night-tools/small.sh rename.c linkroot.c
~~~
