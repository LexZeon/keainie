# GDI 查字形和列字符范围时的边界（B136）

据 OpenType [cmap](https://learn.microsoft.com/typography/opentype/spec/cmap)、[maxp](https://learn.microsoft.com/typography/opentype/spec/maxp)
和 [Window/memfont_glyph、glyph_indices_marked](../../tools/nt-answers/window/windows-2025.tsv)。
KQone 的空格、A、B 有字形，标记缺字时用 65535。[上轮](font-ranges.md)给列范围加了字形号检查。复查发现逐字查和排字没有同一道检查。

## 用仓库自己的字体复现

[宿主测试](../../base/crates/host/src/fonts/own.rs)在单独的测试进程里把系统字体名单置空，只装内存里的 KQone。
它有四个字形，0 号是缺字。把格式 4 里 A、B 段的 idDelta 从 −63 改成 −62，A 从 2 变成 3，B 从 3 变成 4。
776845491 上列范围已经只剩空格和 A，但逐字查 B 得到 `left: 4`，期望 `right: 0`。
[选字](../../base/crates/host/src/fonts.rs)还会把特定替身的字形号接在主字体后面编。要在接号之前检查各自的上限，否则主字体多报的号可能碰上别的字形。

[共用查表](../../base/crates/nt/src/font.rs)按 maxp.numGlyphs 核对，越界按缺字处理。
替身字宽、逐字查、排字和列范围都用 Face::glyph。排字仍可按原规则借字，列范围不借。
测试逐项核对范围字节、B 的字形号和排字结果，撤走再装原版，B 恢复为 3，三个字都在范围内。

## 两种子表

- 格式 12 原先根据整张 cmap 剩下的长度读，既会读到子表后面的数据，也会留下没读完的半张表。现在先按 length 取子表，再在 16 字节头之后数完整的 12 字节组。放不下 nGroups 就沿用原来的选表次序找下一张。
- 格式 4 先查 length、segCountX2 和四排数据是否装得下。idRangeOffset 指向半个 WORD 时，该段不取字形。其余段仍可用。按规范保留 idDelta 的 16 位回绕。

改前 x86_64 三项单测的实际输出节选如下。

~~~text
assertion `left == right` failed: length=0
  left: [2, 0, 7, 8]
 right: [0, 3, 0, 0]
assertion `left == right` failed: 第 1 个 WORD 改成 38
  left: [2, 3]
 right: [0, 0]
  left: [3, 4, 65535, 2]
 right: [3, 0, 0, 2]
~~~

第一题完整时优先选格式 12，能查到 A 和两个补充平面字符。另试 42 个错误长度、40 个截断位置和两个过大的组数。
有完整的格式 4 时能退回它查到 B，截断后没有完整子表时都查不到。
第二题另核对奇数段长和偏移。第三题用两种格式分别检查最后一个合法号、刚过界、65535 和后续合法号，核对范围中间的空缺。

## 正常字体对照

两种架构分别用临时程序读仓库的 `base/crates/host/src/fonts/` 两份字体和 `tools/nt-answers/hint/` 十份字体。
逐份导出 65536 个小端字形号和整份 GLYPHSET。另用 Python 取平台 3、编码 1 的格式 4 表，
按 startCode 到 endCode 顺序填数组。有偏移时从 idRangeOffset 那一格直接按字节找字形，零号不加 idDelta。
逐个对照字形号，另核表长、标志、字符总数、段数与展开后的所有码点。两架构输出相同，节选为文件名、字符数、段数。

~~~text
icons.ttf 1774 389
kqone.ttf 3 2
checked 786432 mapped 2308
~~~

这十二份字体都没有格式 12。格式 12 只核过上面的自造表。临时对照程序没进仓库。

## 复测

沙盒里只用工作目录里的资料。x86_64、aarch64 各跑 NT 字体 19 项和宿主 3 项，包括两项隔离子进程。
未运行会读 Mac 字体目录的测试、Windows 程序和实际软件。下面给沙盒外用，在仓库根跑，补上系统字体和 GDI 接口。
测试前给 target-cx 留足编译空间。两种 Windows 位数的[补题](../../tools/nt-answers/glyphs/cmaplimit.c)均通过 MinGW-w64 的 -Werror，只编未跑。
在真 Windows 上是否接受改过的字库、返回什么错误码留给[真机题](questions-for-windows.md#self-b-014b136)，没有据此改加载规则。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/cmap.XXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
cd base
for arch in x86_64 aarch64; do
    cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-nt --lib font::tests:: -- --test-threads=1
    cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --lib fonts:: -- --test-threads=1
    cargo test --offline -j 3 --target "$arch-apple-darwin" -p base-host --test gdi -- --test-threads=1
done
~~~
