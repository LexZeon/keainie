# 同批拖入的项目和素材共用一个盘（B162、B171）

2026-12-28。[Server 2025 的 dragreal](../../tools/nt-answers/dragreal/windows-2025.tsv) 在 Enter 和 Drop 都答 files=2。
[drives](../../tools/nt-answers/drives/windows-2025.tsv) 加盘后能马上看到盘符。微软《DROPFILES》规定了路径表，
《Naming Files, Paths, and Namespaces》和《SHGetPathFromIDListW》说明名字限制和 MAX_PATH。
怎样把 Mac 目录分给 Windows 程序由底座决定，依据 [ADR 0327](../adr/0327-file-drop.md)、[0340](../adr/0340-daily-names.md) 和 [0350](../adr/0350-file-panels.md)。

## 复现和结果

[宿主题](../../base/crates/host/src/calls/file_drop/paths/nested.rs)用隔离的主目录和空盘符表。aarch64 改前首次跑三项，另有一项内盘被占的对照通过。

~~~text
底座：没有空盘符，没接收拖放
Error: "二十一项没拿到文件表"
  left: ["Y:\\b", "X:\\c", "W:\\a", "Y:\\b"]
 right: ["Y:\\图\\b", "X:\\c", "Y:\\a", "Y:\\图\\b"]
test result: FAILED. 1 passed; 2 failed
~~~

| 选择顺序 | 原来 | 现在 |
|---|---|---|
| 20 个不同子目录各一张图，最后再选项目目录 | Y 到 G 用尽，整批拒收 | 21 项共用 Y，悬停时零个链接，松手后一个，再取不增盘 |
| 资料/图/b、资料库/c、资料/a、资料/图/b | 三个盘 | 两个盘。资料库单独用 X，另三项都用 Y，重选的 b 仍有两份 |
| 先选项目，提交前另一方把子目录挂在 S | 中止 | 仍中止，不建 Y。重新选用 Y 和 S |

[分盘](../../base/crates/host/src/calls/file_drop/paths.rs)先顺查已经有盘的名字。其余文件按所在目录归组，选目录就用目录本身。按路径段从外到内看，只有本批已要给的目录才能作盘根。
一个组在最深的候选盘下都能用，就并入该盘。再按各盘最早被用到的位置分字母，逐项填回原位。既不把相邻目录提到公共上级，也不回收旧盘。

- 20 个平级目录仍失败，19 个能排下。目录名是设备名、合并后路径长达 260 个 UTF-16 单元时沿用独立盘，259 个单元能合并。没有给普通打开文件的接口加长度限制。
- 每项保留原件和原目录记录。回调期间换掉子目录，再把原文件硬链接进去，整批拒收。新盘建好仍逐名顺查。准备后中途新增的内盘也在建盘前核对。
- [面板替身](../../base/crates/host/src/calls/panels.rs)在原 14 步里加了一步，先选子目录再选项目，收到 `T:\子目录`、`T:\`，只增加一个链接。传统 GetOpenFileName 的同目录多选规则不变。

## 两种位数

[无窗口台子](../../tools/nt-answers/drop-stage.py)把三个文件交给[同一个接收窗口](../../tools/nt-answers/drop-stage.c)。
先前已建 Y，W 是探针所在目录。后两项是另一处的子目录文件和上级文件。接收者用 DragQueryFileW 读名字，用 CreateFileW 试打开。64 位、32 位各一次，退出时均只见 W、X、Y。

~~~text
enter 333 165 keys=1 effect=7->1 files=3 [Y:\一 1.txt] open=1 [X:\子目录\图 1.txt] open=0 [X:\third.txt] open=0
over 333 165 keys=1 effect=7->1
drop 333 165 keys=0 effect=1->1 files=3 [Y:\一 1.txt] open=1 [X:\子目录\图 1.txt] open=1 [X:\third.txt] open=1
drop-stage OK 0069
~~~

宿主拖放、面板、剪贴板和盘符定向测试 aarch64 75、x86_64 76 过。各另跑了隔离盘符题和面板序列，后者是重复验证。
NT 剪贴板和启动各架构 43 过。未跑手动计时。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验到同进程。

## 沙盒外复测

在有 rt、两个 Rust 目标和 MinGW 的 Mac 仓库根运行。核对两次 OK、上述三条路径和传句柄提示是否消失。这段只模拟投递，不能代替真实访达或跨进程抢盘。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_BATCH KEAINIE_BASE_HOME
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/nested.XXXXXX")
trap 'rm -r -- "${work:?}"' EXIT
export KEAINIE_HOME="$work/managed" TMPDIR="$work" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/trash" "$work/home"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib --no-run) >"$work/build" 2>&1 || { cat "$work/build"; exit 1; }
    bin=$(sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))$/\1/p' "$work/build")
    test -x "$bin"
    HOME="$work/home" KEAINIE_BASE_HOME="$KEAINIE_HOME/base" "$bin" 'calls::file_drop::paths::nested::' --test-threads=1
    HOME="$work/home" make -j 3 -f base/tests/panels.mk sequence BIN="$bin"
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O1 -Wall -Werror -static tools/nt-answers/drop-stage.c -o "$work/$arch.exe" -lole32 -luuid -lshell32
done
for arch in x86_64 i686; do
    python3 -I tools/nt-answers/drop-stage.py "$work/bin/keainie-base" "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$arch.exe"
done
~~~

另在隔离的桌面环境里按[访达手测](drop.md#沙盒外手测)拖入自造项目和多层素材，交换选择次序。在另一进程把子目录先挂成盘，再松手，应拒收且不增加共享。
真面板、外接盘、云端文件未验。最后核对之后仍可能换件，多盘中途写失败时已经建成的共享仍保留，见[建盘前复查](drive-changes.md)。
