// SPDX-License-Identifier: MIT
/* 每一对字之间能不能折：ScriptStringAnalyse(SSA_BREAK) 的 fSoftBreak；和拆开自己问 ScriptBreak
   库：-lusp10 -lgdi32 */
#include <windows.h>
#include <usp10.h>
#include <stdio.h>
static const WCHAR al[] = L"a0A\xe9 \t!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~\xa0\xad\xb7\xb0\xa3\xa2\xa5\xa7\xb1\xbf\xa1\xab\xbb\x2010\x2011\x2012\x2013\x2014\x2015\x2018\x2019\x201c\x201d\x201e\x2020\x2022\x2025\x2026\x2030\x2032\x2039\x203a\x20ac\x2116\x2122\x2190\x2212\x2500\x25a0\x25cb\x2605\x2460\x2003\x2009\x200b\x2028\x3000\x3001\x3002\x3003\x3005\x3008\x3009\x300a\x300b\x300c\x300d\x300e\x300f\x3010\x3011\x3012\x3014\x3015\x301c\x3041\x3042\x3063\x309b\x309d\x30a1\x30a2\x30fb\x30fc\x3105\x4e2d\x6587\xac00\x1100\x3131\xf900\xfe30\xfe50\xff01\xff04\xff05\xff08\xff09\xff0b\xff0c\xff0d\xff0e\xff0f\xff11\xff1a\xff1b\xff1f\xff20\xff21\xff3b\xff3d\xff5b\xff5d\xff5e\xff61\xff62\xff63\xff65\xff66\xff67\xff71\xff9e\xffe5\xffe1\x2103\x416\x3b1\x5d0\x5bf\x627\x661\xe01\xe40\x905\x301";
int main(void)
{
    HDC d = CreateCompatibleDC(0); int n = lstrlenW(al), i, j, way; HFONT f = CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"SimSun"); SelectObject(d, f);
    printf("al"); for (i = 0; i < n; i++) printf(" %x", al[i]); printf("\n");
    for (way = 1; way < 3; way++) for (i = 0; i < n; i += way == 1 ? 2 : 1) { /* 头一种慢，前一个字隔一个问一个 */
        char row[300]; for (j = 0; j < n; j++) {
            WCHAR t[4] = { 'a', al[i], al[j], 'a' }; char c = '?';
            if (way < 2) { SCRIPT_STRING_ANALYSIS s = 0; WCHAR u[2] = { al[i], al[j] }; if (!ScriptStringAnalyse(d, way ? t : u, way ? 4 : 2, 100, -1, SSA_GLYPHS | SSA_BREAK, 0, 0, 0, 0, 0, 0, &s)) { const SCRIPT_LOGATTR *l = ScriptString_pLogAttr(s); if (l) c = l[way ? 2 : 1].fSoftBreak ? '1' : '0'; ScriptStringFree(&s); } }
            else { SCRIPT_ITEM it[8]; int m = 0; SCRIPT_LOGATTR l[4]; WCHAR u[2] = { al[i], al[j] }; if (!ScriptItemize(u, 2, 7, 0, 0, it, &m) && !ScriptBreak(u, 2, &it[0].a, l)) c = l[1].fSoftBreak ? '1' : '0'; }
            row[j] = c; } row[n] = 0; printf("%d %x %s\n", way, al[i], row); }
    return 0;
}
