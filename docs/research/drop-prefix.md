# 首次共享时只检查盘内的 Windows 名字（B162、B171）

2026-12-28。[Server 2025 的 dragreal](../../tools/nt-answers/dragreal/windows-2025.tsv) 在 Enter 和 Drop 都能拿到文件表，
[drives](../../tools/nt-answers/drives/windows-2025.tsv) 的 win_added_inside 能打开新盘内的目录。
微软《DROPFILES》和《Naming Files, Paths, and Namespaces》规定接收程序拿到的路径和合法名字。
Mac 目录怎样分盘按 [ADR 0327](../adr/0327-file-drop.md)、[0340](../adr/0340-daily-names.md)、[0350](../adr/0350-file-panels.md)。

## 为什么同一份稿子有时打不开

[第四遍](daily.md#第四遍)已允许已有盘符之前的问号。首次共享还会把整个 Mac 路径当成 Z 盘内的名字检查。
例如选 `打开?/稿.txt`，程序只会收到 `S:\稿.txt`，旧实现却先被问号挡住。选文件夹时面板还会单查一次目录末段，即使它会成为盘根。

[分盘](../../base/crates/host/src/calls/file_drop/paths.rs)保留完整路径的 UTF-8 和反斜杠检查。新共享还拒绝低于空格的控制字符。
尖括号、双引号、竖线、星号、冒号和问号只在实际 Windows 路径中检查。
[面板](../../base/crates/host/src/calls/panels.rs)对文件名仍先查，所选目录交给同一套分盘规则。
已有盘内的非法路径仍整批拒绝，不为它新开盘。粘贴不建盘，启动参数的转换没改。

## 无窗口复现

aarch64 改前，首次拖入和面板打开均失败。拒绝非法名字的对照通过。下列为当时的输出节选。

~~~text
Error: "首次拖入没分盘"
  left: (2, 1)
 right: (3, 1)
test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 979 filtered out; finished in 0.05s
~~~

- [隔离拖入](../../base/crates/host/src/calls/file_drop/paths/nested.rs)先选子目录里的图，再选上级的说明，再选同一张图。合成一个盘会露出子目录的问号。悬停时没有链接，放下后只见两个链接。文件表往返和重开都得到 `Y:\图😀.png`、`X:\说明.txt`、`Y:\图😀.png`。
- 盘内非法标点、设备名、尾点、尾空格和反斜杠混入时整批拒绝。主目录、管理目录内的文件夹也不能新共享。已有 S 盘时，盘内目录名含问号仍不交。
- 面板替身从 15 步扩至 21 步。打开和另存的坏文件名各取消一次，无新增盘符。打开答 `S:\稿.txt`，另存答 `R:\新稿.txt`，磁盘上未创建新稿。选 `素材*` 和重选均答 `Q:\`，只建一盘。
- 本轮单测设 KEAINIE_BASE_TEST_LOCAL_VOLUME=1。下列依次是 aarch64、x86_64 的宿主结果。五项跳过中四项为手动计时，隔离盘符变动另跑通过。两架构的 NT 剪贴板和启动各 43 过，跳过一次手量 TIFF。两线程重复两道新增拖入题和面板序列，各架构五轮都过。

~~~text
test result: ok. 81 passed; 0 failed; 5 ignored; 0 measured; 896 filtered out; finished in 0.56s
test result: ok. 82 passed; 0 failed; 5 ignored; 0 measured; 1006 filtered out; finished in 0.71s
~~~

## 沙盒外复测

在有 rt、两个 Rust 目标和两套 MinGW 的 Mac 仓库根运行。沿用[拖放台子](../../tools/nt-answers/drop-stage.py)和[面板题](../../base/tests/panels-pe.py)，临时副本只换探针位置和 Mac 目录名。
两份 C 题在两种位数都已编过，临时副本过了 py_compile。完整启动会扫描工作目录外的字体，本轮未运行 PE。
期望两次 `drop-stage OK 0069`，两种位数的面板题都通过，Windows 端仍看到 `X:\third.txt` 和 `Y:\a.txt`。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_BASE_PANEL_TEST
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/drop-prefix.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/managed" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/trash" "$work/bin" "$work/user"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib --no-run) >"$work/build" 2>&1 || { cat "$work/build"; exit 1; }
    bin=$(sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))$/\1/p' "$work/build")
    test -x "$bin"
    HOME="$work/user" KEAINIE_BASE_HOME="$KEAINIE_HOME/base" "$bin" --test-threads=1 calls::file_drop:: calls::panels:: calls::clipboard:: cocoa::panels:: dosdevices:: files::places::drive_links_stay_in_the_open_directory
    HOME="$work/user" make -j 3 -f base/tests/panels.mk sequence BIN="$bin"
    (cd base && cargo test --locked --offline -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- clipboard:: start:: --test-threads=1)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O1 -Wall -Werror -static tools/nt-answers/drop-stage.c -o "$work/$arch.exe" -lole32 -luuid -lshell32
    "$arch-w64-mingw32-gcc" -O1 -Wall -Werror tools/nt-answers/filepanels.c -o "$work/panels-$arch.exe" -lcomdlg32 -lshell32 -lole32 -luuid
done
sed 's|user / "more"|user / "more?"|' tools/nt-answers/drop-stage.py > "$work/drop.py"
sed -e 's|root / "outside"|root / "outside?"|' -e 's|target / f"panels-|Path(__file__).parent / f"panels-|' base/tests/panels-pe.py > "$work/panel.py"
grep -F 'user / "more?"' "$work/drop.py"
grep -F 'root / "outside?"' "$work/panel.py"
for arch in x86_64 i686; do
    python3 -I "$work/drop.py" "$work/bin/keainie-base" "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe"
done
python3 -I "$work/panel.py"
~~~

另在隔离桌面用自造样本，从访达拖入 `打开?/稿.txt`，再用面板重选。核对同一个盘符和文件内容。
用另一个新目录 `素材*` 选文件夹，检查只共享该目录。另存时先取消，再确认，检查取消不分盘、确认只补一次后缀。
未验真实面板、跨进程和外接卷。最后核对后仍可能换件，多盘写入中途失败时已建共享仍保留。
