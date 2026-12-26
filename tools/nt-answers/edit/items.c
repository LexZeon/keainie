// SPDX-License-Identifier: MIT
/* ScriptItemize 把控制符和它后面的空格分成几段；ScriptStringAnalyse 带 SSA_TAB、不给制表位时制表符多宽。
   库：-lusp10 -lgdi32 */
#include <windows.h>
#include <usp10.h>
#include <stdio.h>
int main(void)
{
    static const WCHAR *s[] = { L"a\n b", L"a\n  b", L"\n b", L"\n ", L"a\t b", L"a\r b", L"a\n 5", L"a\n \x5d0", L" \n b", L"\n \n b", L"a\n\t b", L"\n (b", L"\n \x4e2d", L"\x5d0\n b", L"a\n .", L"\x01 b", L" a", L"a b", L"5 b", L"\n\xa0" L"b", L"\n  ", L"\n \x05d0 a" };
    int k, i, st; HDC d = CreateCompatibleDC(0); SelectObject(d, CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New"));
    for (st = 0; st < 2; st++) for (k = 0; k < 22; k++) { SCRIPT_ITEM it[12]; int n = 0, len = lstrlenW(s[k]), dx[12]; SCRIPT_CONTROL c = { 0 }; SCRIPT_STATE t = { 0 }; SCRIPT_STRING_ANALYSIS a = 0; const SCRIPT_PROPERTIES **pp; int np;
        ScriptGetProperties(&pp, &np); ScriptItemize(s[k], len, 10, st ? &c : 0, st ? &t : 0, it, &n); printf("%d %d:", st, k);
        for (i = 0; i < n; i++) printf(" %d(l%x n%d c%d x%d)", it[i].iCharPos, (int)pp[it[i].a.eScript]->langid, (int)pp[it[i].a.eScript]->fNumeric, (int)pp[it[i].a.eScript]->fControl, (int)pp[it[i].a.eScript]->fComplex);
        ScriptStringAnalyse(d, s[k], len, 100, -1, SSA_LINK|SSA_FALLBACK|SSA_GLYPHS|SSA_TAB, -1, NULL, NULL, NULL, NULL, NULL, &a); ScriptStringGetLogicalWidths(a, dx); printf(" w"); for (i = 0; i < len; i++) printf(" %d", dx[i]); ScriptStringFree(&a); printf("\n"); }
    return 0;
}
