# GDI 查当前字体有哪些字（B136）

[GetFontUnicodeRanges](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-getfontunicoderanges)
先用空指针问要多少字节，再取当前设备上下文选中的字体的
[GLYPHSET](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-glyphset)。
每个 [WCRANGE](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-wcrange) 是第一个 WCHAR 和连续多少个字。
[真机旧卷](../../tools/nt-answers/window/windows-2025.tsv)中 Window/glyph_indices_marked 用 0xffff 标缺字，
Window/memfont_glyph 问 KQone 得到 2、3、65535，memfont_remove 撤掉字体后原来的句柄也换回 Arial。

## 哪些字算在内

- [选字体](../../base/crates/host/src/fonts.rs)时沿用 GetGlyphIndicesW 的字形号。表情替身自身配的西文算在内，排一行字时从别的字体临时借来的不算。取到的号要落在对应字体的 maxp 字形数以内。
- 据 OpenType [cmap](https://learn.microsoft.com/typography/opentype/spec/cmap)，[按码点查表](../../base/crates/nt/src/font.rs)才知道一段中间有没有缺字。格式 4 的 glyphIdArray 可以有 0，格式 12 的起始号加组内位移不能溢出或截成另一个字形。超过单个 WCHAR 的字符和代理区不进表。
- 开头四个 DWORD 依次是总字节数、标志、字符总数和段数。全部字形号都能放进一个字节时标 GS_8BIT_INDICES。多个字符共用一个字形也分开计数。第一次查遍代理区两边的 63488 个位置，结果随选中的字体一起缓存。另一个字号可能要重算。
- [系统调用](../../base/crates/host/src/calls/paint/bitmap/glyph.rs)沿用已有的两指针参数表。未识别的 DC、写不进去都答 0。点阵字体和带符号标记的字体仍答 0，低位别名和错误码等留给[真机补题](questions-for-windows.md#self-b-013b136)。

## 64 位、32 位在同一台 Mac 上的对照

[新题](../../tools/nt-answers/glyphs/ranges.c)给缓冲区两头放哨兵，再换一种初值读第二遍。检查两次的字节、范围顺序、总数，
把范围展开后和 GetGlyphIndicesW 每次查 512 个字的结果比。五份字体每种位数各查 327680 个位置，另核卸载后的表。
这一步只核对两个本地接口是否一致。KQone 的空格、A、B 还按仓库自制字体独立核对。
同一份题在 1060f45a8 两种位数都是 `outline=0/5 restored=0`，stderr 报「底座还没做这个系统调用：NtGdiGetFontUnicodeRanges（0x1202）」。
接入后两份 stdout 经 cmp 相同，节选如下。

~~~text
Ranges/arial	size=568 err=dead got=568 bytes=568 flags=0 chars=2792 runs=138 0020+95 00a0+720 0374+2 extra=0 missing=0
Ranges/song	size=940 err=dead got=940 bytes=940 flags=0 chars=31246 runs=231 0020+96 00a0+224 018f+1 extra=0 missing=0
Ranges/emoji	size=464 err=dead got=464 bytes=464 flags=0 chars=404 runs=112 0020+95 00a0+96 0131+1 extra=0 missing=0
Ranges/icons	size=1572 err=dead got=1572 bytes=1572 flags=0 chars=1774 runs=389 0020+1 00a0+1 e001+1 extra=0 missing=0
Ranges/tiny	size=24 err=dead got=24 bytes=24 flags=1 chars=3 runs=2 0020+1 0041+2 extra=0 missing=0
Ranges/held	size=568 err=dead got=568 bytes=568 flags=0 chars=2792 runs=138 0020+95 00a0+720 0374+2 extra=0 missing=0
outline=5/5 restored=1
~~~

[旧题](../../tools/nt-answers/w_glyph.h)两种位数的输出和改前逐字节相同，64 位 3328 字节，32 位 3330 字节。
对 Windows 2025 卷分别为 55/56、54/56。glyph_usp_string 的 width_same、same_pixels 两边都答 1，卷上是 0。
另有 32 位 glyph_otm_small 答 216，卷上是 8。没改这些差异。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只测同进程。没跑真 Windows 或实际软件。

## 仓库根复测

需要 rt、两套 MinGW-w64 和 timeout。先给 target-cx 留出编译空间，编完再留 240 MiB 给测试。下面只开内存 DC。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/ranges.XXXXXX")
trap 'rm -rf "$work"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME"
(cd base && cargo build --offline -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1660
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$so"
cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
export HOME="$KEAINIE_HOME" TMPDIR="$KEAINIE_HOME"
run_ranges() (
    cd "$KEAINIE_HOME"
    timeout --foreground 55 "$work/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$1"
)
echo '1 RCDATA "base/crates/host/src/fonts/kqone.ttf"' > "$work/font.rc"
cat > "$work/old.c" <<'C'
#include <windows.h>
#include <stdio.h>
#include "w_glyph.h"
int main(void) { probe_glyph(); return 0; }
C
for arch in x86_64 i686; do
    "$arch-w64-mingw32-windres" "$work/font.rc" -O coff -o "$work/font.o"
    "$arch-w64-mingw32-gcc" -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/glyphs/ranges.c "$work/font.o" -lgdi32 -o "$work/$arch.exe"
    run_ranges "$work/$arch.exe" > "$work/$arch.txt"
    cat "$work/$arch.txt"
    "$arch-w64-mingw32-gcc" -std=c11 -O2 -static -Itools/nt-answers "$work/old.c" -lgdi32 -o "$work/$arch-old.exe"
    run_ranges "$work/$arch-old.exe" > "$work/$arch.old"
    expected=55
    if test "$arch" = i686; then expected=54; fi
    awk -v expected="$expected" '
        {sub(/\r$/, "")}
        NR == FNR {ref[$0]=1; next}
        {n++; if ($0 in ref) right++; else print}
        END {print right "/" n; exit (right < expected || n != 56)}
    ' tools/nt-answers/window/windows-2025.tsv "$work/$arch.old"
done
cmp "$work/x86_64.txt" "$work/i686.txt"
~~~
