# GDI 第一次列字体字符范围的耗时（B136）

据微软 [GetFontUnicodeRanges](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-getfontunicoderanges)、
[GLYPHSET](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-glyphset) 和
[OpenType cmap](https://learn.microsoft.com/typography/opentype/spec/cmap)，一个连续范围里每个字符都得有字形。
[原实现](font-ranges.md)第一次查询逐一查代理区以外的 63488 个位置，连空白处也要二分找段。
同一个选字结果已经有缓存，再问大小或取表不会重算。换字体、字号或增删内存字体后可能要重新建表。

## 只走字符表里的段

[普通字体](../../base/crates/nt/src/font.rs)按格式 4 的段或格式 12 的组从头走。两段相接且都有字就并起来。
段内逐个解字形号，和查单个字符共用 idRangeOffset、idDelta、组内加法和 [maxp 的上限检查](cmap-limit.md)。
跳过缺字和代理区，先把格式 12 的上界截到 U+FFFF，末尾另收一次。没有增加缓存。

乱序、重叠、起点超过终点的表仍按逐字查的结果列。符号表可能有低位别名，也走原路。
[宿主](../../base/crates/host/src/fonts.rs)碰到自带另一份字体的替身仍逐字问 glyph_of，照旧把接在主字体后面的字形号算进去。
这轮没有改点阵和符号字体的系统调用返回值，也没有推断 Windows 是否接受坏表。

## 发布版实测

[计时例](../../base/crates/nt/examples/range_cost.rs)在同一台 Mac 上跑。每次从已解析的 Face 建一份新表，计入分配和释放。
不含选字、读字体文件、系统调用、复制到 Windows 程序和缓存命中。改前用 b25597956 的
`let f = black_box(face); font::glyph_set(|c| f.glyph(c))`，改后用 `black_box(face).glyph_set()`。
先逐字核对，再把每批次数加倍到约 2 毫秒以上，另计 15 批。下表是每批平均纳秒数的中位数。

| 字体 | 字符数 / 连续段数 | aarch64 改前 | 改后 | x86_64 改前 | 改后 |
|---|---:|---:|---:|---:|---:|
| KQone | 3 / 2 | 234507.8 | 57.5 | 292286.5 | 82.1 |
| Keainie Icons | 1774 / 389 | 505447.8 | 5199.9 | 713968.8 | 6035.2 |
| 自造格式 12 | 32768 / 512 | 778302.0 | 71951.8 | 970947.8 | 80537.8 |

前两份是仓库里的格式 4 字体。末行每组 64 个字符，组间空 32 个位置。x86_64 图标字体首批原样输出如下，第二列是次数。

~~~text
icons 4 712948.0
icons 512 6073.0
~~~

## 仓库内核对

把每个范围展开，和逐字查的有效字符依次核对，再查总字节数、标志、字符数和段数。13 张测试表含不同字形数上限、
数组中的空位、奇偏移、加法回绕、U+0000、U+FFFF、跨代理区、补充平面长组、符号别名和乱序表。
[宿主隔离测试](../../base/crates/host/src/fonts/own.rs)只装 KQone 和图标字体，用后者单补 U+E001，
整张表只有空格、A、B 和这个图标。另核对改动字形号再卸载、装回原字体后的缺字。

另在 target-cx 建临时 Rust 程序，取 b25597956 的 Cmap 和 glyph_set，按原 maxp 上限过滤。
每张表先比整份 GLYPHSET，再比 65536 个位置的字形号。样本为仓库的 12 份字体、图标表单字节取反的 128 份和 128 张自造格式 12 表。
图标表从第 12 字节起，偏移按 2819 递增，在剩余长度内回绕。自造表每张 256 组，每组间隔 272 个位置，改变组长、起点、字形号和上限，
每 11 组有一组从接近 u32 上限的字形号开始。两架构输出相同，临时程序里旧表的 of_symbol 未用，未提交临时程序。

~~~text
tables=268 lookups=17563648 mismatch=0
~~~

## 仓库根复测

本轮只用仓库里的字体。未量替身路径、真实应用或完整系统调用。以下前半复测建表，后半在沙盒外补读系统字体和运行两种 Windows 位数的离屏题。
请给 target-cx 留足编译空间，后两份脚本分别来自[字符表边界](cmap-limit.md)和[字符范围](font-ranges.md)。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
(
    work=$(mktemp -d "$CARGO_TARGET_DIR/cost.XXXXXX")
    trap 'rm -rf "$work"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work"
    mkdir "$KEAINIE_HOME"
    cd base
    for arch in aarch64 x86_64; do
        cargo run --offline --release -j 3 --target "$arch-apple-darwin" -p base-nt --example range_cost
    done
)
for note in cmap-limit font-ranges; do
    sed -n '/^~~~bash$/,/^~~~$/p' "docs/research/$note.md" | sed '1d;$d' | bash
done
~~~
