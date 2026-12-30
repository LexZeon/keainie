# 固定共享撤掉后再用同一个盘符（B142⑫、B164、B168、B204）

2026-12-28。[Server 2025 的 drives](../../tools/nt-answers/drives/windows-2025.tsv) 对 win_added_inside 答
`open=1 err=0 attributes=folder err=0`，对 win_removed_inside 答 `open=0 err=3 attributes=none err=3`。
按 [ADR 0320](../adr/0320-one-home-per-environment.md)，程序开着也要看到增撤。固定盘怎样记在 Mac 上由
[管理器](../../crates/keainie-core/src/share.rs)和 [ADR 0332](../adr/0332-mac-places.md) 定。

## 已经换了盘，旧稿怎么还拿得出来

复查 a6d3e8cc 的[撤盘刷新](drive-stamp.md)和 761465f8 的卷名。
以 S 盘为例，管理器先把选定目录的绝对路径写在 `.keainie-shares/S`，再建 `prefix/dosdevices/s:` 指向
`../../.keainie-shares/S`。撤销时次序相反。改给另一处，第一段文字仍然一样。
盘符表虽然已经重读，仍把新目录当成原目录被挪走后换上来的另一份，继续用旧路径。即使旧稿所在的盘已经撤掉，回收时仍能移走它。

[盘符表](../../base/crates/host/src/files.rs)现在用第二段的内容区分两次共享。
[登记核对](../../base/crates/host/src/files/places.rs)按 Apple realpath(3)、readlinkat(2)、fstatat(2) 处理。
环境路径可以带别名，登记目录本身不跟链接。要求标记与盘符相符、登记为绝对路径、实际位置与登记相同。
若原处留了链接，只在登记路径和目录号都与原来相同时承认。暂时看不见的目录等它回来，不再借用上次的目录。

有固定盘才检查登记目录的设备号、文件号和两种时间。即使只反查 Mac 路径且命中缓存，也按 ADR 0320 到期看盘。
普通查名最多可晚一秒。回收和交给 Mac 之前仍立即刷新。这些检查不撤销已打开的文件句柄。

## 隔离复现

[九项测试](../../base/crates/host/src/files/tests/fixed_share.rs)在临时目录照管理器次序建两段链接，用同一个盘符表贯穿换盘过程。
下表前三组的失败来自 aarch64 调试版。最先加入的六题在原版合跑答
`test result: FAILED. 1 passed; 5 failed; 1 ignored; 0 measured; 985 filtered out; finished in 0.02s`。忽略的是手量。

| 场景 | 当时的输出或观察 | 定稿断言 |
|---|---|---|
| 两处都有稿.pdf，旧版 | `(false, false, true, None)` | 交给 Mac 的资格检查和按名查找都指新稿，旧稿没有盘符，新稿反查为 `S:\稿.pdf`。中途列过盘和没列过都查 |
| 仅原处有.txt，旧版 | `(true, false, false)`，假废纸篓里有 3 字节 | 回收失败，旧稿仍在，新盘查不到 |
| 只撤登记再换目录，旧版 | `(true, Some("S:\\稿.pdf"), None)` | 缺登记时不列 S，回来时只认新处 |
| 新目录暂时挪走再放回，旧版 | `(false, true, None, None)` | 先不列、再列出，旧句柄无卷名，新句柄答「新处」 |
| 原处变链接，或新处换成指回旧稿的链接 | 原版第一种拒绝，第二种仍能打开。只认目录号的初改也误收 | 两种都拒绝，原件归位可再用 |
| 只反查名字，或挪走原处后重新共享原地址 | 第二版答 `6 passed; 2 failed; 1 ignored`，旧稿都仍有 S 盘名 | 把上次查盘时刻拨早一秒，先问旧稿就答没有。挪走原件留链接仍可读，原址另给新稿后旧稿不再有盘名 |
| 环境路径带别名 | 初改把外层别名也挡住了，原卷名组 `1 passed; 3 failed` | 环境可经别名给入，登记目录换成链接拒绝 |

本轮设 KEAINIE_BASE_TEST_LOCAL_VOLUME=1，卷能力只查测试文件。aarch64、x86_64 各过宿主 43 项，另从临时目录别名各过 5 项（与前组重叠）。
九项新增题用两个测试线程各跑十轮，失败 0/180。NT 的 DOS 名、文件、剪贴板和启动各 64 过。
宿主四项忽略中另跑了刷新手量，没跑两项旧计时和隔离面板题。NT 跳过 TIFF 手量。

## 代价

aarch64 调试版，同一份 refresh_cost 交替八对，奇数对先旧，偶数对先新。各量 9 组，每组 1000 次强制刷新，取组中位，再取八次中位。
盘符表不变，有 C 和 S 两盘。下表单位为纳秒。没有测应用启动或每次打开文件的耗时。

| S 盘 | 修前 | 修后 |
|---|---:|---:|
| 两段固定共享 | 2558 | 4494 |
| 直接链接 | 2544 | 2488.5 |

固定共享八对都慢，每次多约 1.94 微秒。一次刷新只多查一个登记目录。直接链接有快有慢。

## 沙盒外复测

在装有两个 Rust 目标的 Mac 仓库根运行。下段用正常卷探测，另跑拖入和面板替身。只在新临时目录放样本和假废纸篓。

~~~bash
set -eu
unset KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_BASE_PANEL_TEST
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/fixed-share.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/managed" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
export KEAINIE_BASE_HOME="$KEAINIE_HOME/base"
mkdir -p "$KEAINIE_BASE_HOME" "$work/trash" "$work/user" "$work/real"
ln -s real "$work/alias"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib --no-run) >"$work/build" 2>&1 || { cat "$work/build"; exit 1; }
    bin=$(sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))$/\1/p' "$work/build")
    test -x "$bin"
    HOME="$work/user" "$bin" --test-threads=1 files::tests::fixed_share:: files::places:: dosdevices:: files::tests::a_drive_ files::tests::drives_given_by \
        files::tests::windows_names_drop_the_drive files::tests::workspace_ files::tests::trash_revoked_drive files::tests::replaced_drives_with_same_mtime \
        files::tests::plain_drives files::tests::a_file_carried_off files::tests::a_folder_hung files::tests::the_drive_root files::tests::unix_file_names \
        calls::workspace:: calls::clipboard::paste:: calls::file_drop::paths:: calls::panels::
    HOME="$work/user" TMPDIR="$work/alias" "$bin" --test-threads=1 files::places:: fixed_share::environment_alias
    HOME="$work/user" "$bin" --ignored --nocapture --test-threads=1 fixed_share::refresh_cost
    HOME="$work/user" make -j 3 -f base/tests/panels.mk sequence BIN="$bin"
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- dos:: file::tests:: clipboard:: start:: --test-threads=1)
done
~~~

另在隔离测试环境用管理器实际执行 env unshare 后再 env share，把 S 从一处样本改给另一处。
用持续运行的 64、32 位程序重新按名字读有不同内容的同名文件，核对只有新稿，旧处独有文件查不到。
本轮没跑管理器与底座跨进程联测、真实外接盘或 Windows 程序。仅用替身测回收，没让 Mac 打开文档。
两次目录查询之间与最终查名后仍可能换件。时间精度低的卷上，同一目录的两种时间都不变仍可能漏报。
