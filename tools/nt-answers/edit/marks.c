// SPDX-License-Identifier: MIT
/* 几个字连成一个图形（字母加重音、希伯来字母加点）时，ScriptStringGetLogicalWidths 把宽怎么分给每个字；光标的位置、从位置找字
   库：-lgdi32 -lusp10 */
#include <windows.h>
#include <usp10.h>
#include <stdio.h>
int main(void)
{
    static const WCHAR *text[] = { L"e\x301" L"e\x301" L"e\x301", L"\x5d1\x5b0\x5d1\x5b0\x5d1\x5b0", L"a\x301\x323" L"b\x301\x323" L"c", L"\x5d1\x5b0\x5bc\x5d1\x5b0\x5bc\x5d1", L"\x628\x64e\x628\x64e\x20\x628\x64e", L"m\x301\x302\x303\x304m", L"ab\x5d1\x5b0\x5d1" L"cd" };
    static const int sizes[] = { -11, -13, -16, -17, -21, -40, -41, -42, -43 };
    int s, t, i, c; HDC dc = CreateCompatibleDC(0);
    for (s = 0; s < 9; s++) {
        HFONT f = CreateFontW(sizes[s], 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial"); SelectObject(dc, f);
        for (t = 0; t < 7; t++) {
            int n = lstrlenW(text[t]), dx[40] = { 0 }, x, trail; SCRIPT_STRING_ANALYSIS a = 0;
            HRESULT hr = ScriptStringAnalyse(dc, text[t], n, n * 2 + 16, -1, SSA_GLYPHS | SSA_BREAK | SSA_FALLBACK | SSA_LINK, 0, 0, 0, 0, 0, 0, &a);
            printf("%d text%d hr %lx", sizes[s], t, hr); if (hr) { printf("\n"); continue; }
            ScriptStringGetLogicalWidths(a, dx); printf(" cx %ld widths", ScriptString_pSize(a)->cx); for (i = 0; i < n; i++) printf(" %d", dx[i]);
            printf(" stops"); for (i = 0; i < n; i++) printf(" %d", ScriptString_pLogAttr(a)[i].fCharStop);
            printf(" x"); for (i = 0; i < n; i++) { x = -1; ScriptStringCPtoX(a, i, FALSE, &x); printf(" %d", x); x = -1; ScriptStringCPtoX(a, i, TRUE, &x); printf("/%d", x); }
            printf("\n");
            if (s < 6) { printf("%d text%d at", sizes[s], t); for (i = -2; i < ScriptString_pSize(a)->cx + 3; i++) { c = trail = -9; ScriptStringXtoCP(a, i, &c, &trail); printf(" %d.%d", c, trail); } printf("\n"); }
            ScriptStringFree(&a);
        }
        DeleteObject(f);
    }
    return 0;
}
