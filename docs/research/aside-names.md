# 列目录时误把用户文件当成旧稿（B141⑭）

2026-12-28。Server 2025 的 [NtQueryDirectoryFile/c63_exact、c63_chain](../../tools/nt-answers/windows/windows-2025.tsv)
按原名交回 A1.txt、B1.txt、B2.txt，[Window/watch_delete](../../tools/nt-answers/window/windows-2025.tsv) 答 `ok=1 2:b.txt`。
临时名是底座自己定的。哪些名字可以当作中断操作的残留，照 [unused_beside](../../base/crates/host/src/files/moves.rs) 实际写法核对。

## 只列一次就改了名

建四份用户文件，正文各写自己的名字。另放一份应恢复的旧稿、一份本进程正在用的临时文件。
用本测试进程号和早于它启动的时刻模拟进程号重用。[目录题](../../base/crates/host/src/files/tests/aside_names.rs)
直接调用宿主的 entries。修前 aarch64 列一次 `*.TMP` 答 `left: []`。看盘上文件，四份正文都还在，但名字变了。

| 修前正文，也是最初的名字 | 列完落到 | 旧判断漏查的地方 |
|---|---|---|
| `.keainie-074172-ab-1-甲.txt.tmp` | 甲.txt | 进程号补了零 |
| `.keainie-74172-0ab-2-乙.txt.tmp` | 乙.txt | 十六进制时间补了零 |
| `.keainie-74172-ab-03-丙.txt.tmp` | 丙.txt | 计数补了零 |
| `.keainie-74172-ab-18446744073709551616-丁.txt.tmp` | 丁.txt | 比 u64 上限大一 |

[通知题](../../base/crates/host/src/watch/streams.rs)给 plain 四条删除记录，计数分别写 0 和 00，各带一条对应的伴随记录。
修前 `left: []`、`right: [2, 4]`，用户的两条也被吞了。首轮四题 `1 passed; 3 failed`，数字表里 20 个名字误认了 10 个。

## 识别和恢复

- 按 getpid(2) 和 Rust 的 Display、LowerHex，进程号为正，三段数不补零，十六进制只收小写，计数要能读成 u64。
  保留时间和计数为 0 的情况。空名、点、双点都不会由 Path::file_name 写作原名。
- [列目录](../../base/crates/host/src/files.rs)把同一次解析结果交给恢复步骤。监看沿用同一个判断。
  `._` 伴随项只认操作的进程号和时间，不用正件的原名恢复。文件名生成方式和盘上格式没变。
- 修后两次列 `*.TMP` 都只交回四个原名，正文逐一相等。`*.TXT` 只交回旧稿.txt，原件的文件号和内容不变。进行中的临时文件还在。
  另补一题，按 Apple renameatx_np(2) 的 RENAME_EXCL 核对原名被占时保留两份，没有原名和只有伴随项时也留在原地。

完全符合生成格式的用户文件仍可能被误认。这个判断不能证明文件归属。只查 `*.TXT` 时，先筛掉的临时名仍不会触发恢复。
没有改变最后核对和改名之间的时序。未测真实断电、真实 FSEvents、外接卷或 Windows 应用。

## 复测

沙盒内用 `KEAINIE_BASE_TEST_LOCAL_VOLUME=1` 只查测试文件所在卷，跳过会另起进程的 what_a_dead_process_left_aside_goes_back。
aarch64、x86_64 各宿主 `94 passed; 0 failed`，NT `48 passed; 0 failed; 2 ignored`（两项发布版手工计时）。
沙盒外在 Mac 仓库根运行以下命令，恢复正常卷探测并带上另起进程的原题。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_TEST_NAMES_AT KEAINIE_TEST_OTHER_VOLUME KEAINIE_BASE_TEST_LOCAL_VOLUME
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/aside-names.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
cd base
for arch in aarch64 x86_64; do
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- files::tests::aside_names:: watch::streams::aside_names_keep_user_events \
        files::tests::listing_ files::tests::a_folder_knows_when_an_exact_name_is_surely_missing \
        files::tests::rename_rechecks_ files::tests::link_rechecks_ files::tests::folder_replace_ \
        files::moves:: files::nolinks:: files::names:: files::within:: --test-threads=1
    cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- listing::tests:: file::tests:: share::tests:: --test-threads=1
done
~~~
