// SPDX-License-Identifier: MIT
/* Mac 上没有的 Windows 字体（Segoe UI、Consolas、微软雅黑……），拿别的字体顶着时行高、字宽要照它们的；Tahoma 是 Mac 上有、只是老一版。
   base/crates/nt/src/standin.tsv 从这一份的答案生成（standin.py）。
   M 每 em 2048 像素时的度量，H 是 hhea 的（GetOutlineTextMetrics），W 每个字多宽（- 是没有这个字），V 4 到 160 像素各多高，S 小字号每个字多宽
   库：-lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static const struct { const char *name; int weight, italic; } font[] = { {"Segoe UI",400,0},{"Segoe UI",700,0},{"Segoe UI",400,1},{"Segoe UI",700,1},{"Consolas",400,0},{"Consolas",700,0},{"Lucida Console",400,0},
 {"Microsoft YaHei",400,0},{"Microsoft YaHei",700,0},{"Microsoft YaHei UI",400,0},{"Microsoft YaHei UI",700,0},{"SimSun",400,0},{"NSimSun",400,0},{"MS Gothic",400,0},{"MS UI Gothic",400,0},{"MS PGothic",400,0},{"Yu Gothic",400,0},{"Malgun Gothic",400,0},
 {"Gulim",400,0},{"MingLiU",400,0},{"PMingLiU",400,0},{"Segoe UI Symbol",400,0},{"Tahoma",400,0},{"Tahoma",700,0},
 {"Yu Gothic UI",400,0},{"Yu Gothic UI",700,0},{"Microsoft JhengHei",400,0},{"Microsoft JhengHei",700,0},{"Microsoft JhengHei UI",400,0},{"Microsoft JhengHei UI",700,0} };
static const int range[][2] = { {0x20,0x7e},{0xa0,0x17f},{0x192,0x192},{0x2c6,0x2dd},{0x370,0x3ff},{0x400,0x45f},{0x490,0x491},{0x2010,0x2026},{0x2030,0x2030},{0x2039,0x203a},{0x2044,0x2044},{0x20ac,0x20ac},{0x2116,0x2116},{0x2122,0x2122},{0x2190,0x2195},{0x2212,0x2212} };
static char key[80];
static HFONT pick(HDC dc, int k, int size) { HFONT f = CreateFontA(-size, 0, 0, 0, font[k].weight, font[k].italic, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, font[k].name); SelectObject(dc, f); return f; }
int main(void)
{
    static char room[4096]; OUTLINETEXTMETRICW *o = (void *)room; HDC dc = CreateCompatibleDC(0); TEXTMETRICW t; HFONT f; char got[64]; int k, r, i, h;
    for (k = 0; k < sizeof font / sizeof font[0]; k++) {
        f = pick(dc, k, 2048); GetTextFaceA(dc, 64, got); sprintf(key, "%s|%d|%d", font[k].name, font[k].weight, font[k].italic);
        if (strcmp(got, font[k].name)) { printf("%s none\n", key); DeleteObject(f); continue; }
        GetTextMetricsW(dc, &t); GetOutlineTextMetricsW(dc, sizeof room, o);
        printf("M %s %d %d %d %d %d %d %d %d %d\n", key, (int)t.tmAscent, (int)t.tmDescent, (int)t.tmAveCharWidth, (int)t.tmMaxCharWidth, t.tmPitchAndFamily, t.tmFirstChar, t.tmLastChar, t.tmDefaultChar, t.tmBreakChar);
        printf("H %s %d %d %u\n", key, o->otmMacAscent, o->otmMacDescent, o->otmMacLineGap);
        for (r = 0; r < sizeof range / sizeof range[0]; r++) {
            WCHAR c[300]; WORD g[300]; INT w[300]; int n = range[r][1] - range[r][0] + 1;
            for (i = 0; i < n; i++) c[i] = range[r][0] + i;
            GetGlyphIndicesW(dc, c, n, g, GGI_MARK_NONEXISTING_GLYPHS); GetCharWidthI(dc, 0, n, g, w);
            printf("W %s %x", key, range[r][0]); for (i = 0; i < n; i++) if (g[i] == 0xffff) printf(" -"); else printf(" %d", w[i]); printf("\n");
        }
        DeleteObject(f);
        for (h = 4; h <= 160; h++) { f = pick(dc, k, h); GetTextMetricsW(dc, &t); if (h % 16 == 4) printf("%sV %s %d", h > 4 ? "\n" : "", key, h); printf(" %d/%d", (int)t.tmAscent, (int)t.tmDescent); DeleteObject(f); }
        printf("\n");
        for (h = 8; h <= 24; h++) { INT w[95]; f = pick(dc, k, h); GetCharWidth32W(dc, 32, 126, w); printf("S %s %d", key, h); for (i = 0; i < 95; i++) printf(" %d", w[i]); printf("\n"); DeleteObject(f); }
        fflush(stdout);
    }
    return 0;
}
