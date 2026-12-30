/* SPDX-License-Identifier: MIT
 * LCMapStringEx 的 LCMAP_TITLECASE：哪里算一个词的开头，开头变成什么，后面的变不变。
 * 据微软「LCMapStringEx」（Windows 7 起有，只说「把每个词的头一个字母变大写」），别的问真机。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static void plain(const WCHAR *s, int n)
{
    for (int i = 0; i < n; ++i)
        if (s[i] >= 0x20 && s[i] < 0x7f && s[i] != '\\') printf("%c", s[i]);
        else printf("\\%04x", s[i]);
}

static void one(const WCHAR *locale, DWORD flags, const WCHAR *s, int len)
{
    WCHAR b[128];
    int n = len < 0 ? (int)wcslen(s) : len;
    memset(b, 0, sizeof b);
    printf("%ls %lx ", locale, flags);
    plain(s, n);
    SetLastError(0);
    int need = LCMapStringEx(locale, flags, s, n, NULL, 0, NULL, NULL, 0);
    int r = LCMapStringEx(locale, flags, s, n, b, 128, NULL, NULL, 0);
    printf("\t%d %d %lu ", need, r, GetLastError());
    plain(b, r > 0 ? r : 0);
    printf("\n");
}

int main(void)
{
    static const WCHAR *const text[] = {
        L"hello world", L"HELLO WORLD", L"hELLO wORLD", L"a", L"A", L"", L" x", L"  two  spaces", L"don't stop", L"o'neil", L"rock\x2019n\x2019roll", L"well-known", L"under_score",
        L"a.b.c", L"1st 2nd", L"123abc", L"abc123def", L"x86-64 cpu", L"a/b\\c", L"(paren) [box] {brace}", L"\"quote\" 'single'", L"tab\tnew\nline", L"semi;colon:comma,x", L"a+b=c", L"$usd #tag @at %pct &and *star",
        L"no\x00a0" L"break", L"ideo\x3000space", L"zero\x200bwidth", L"zwj\x200d" L"x", L"soft\x00adhyphen", L"\x00e9t\x00e9 \x00c9T\x00c9", L"\x00df \x00dfs", L"\x01c4 \x01c5 \x01c6 \x01c6x", L"\x01f1\x01f2\x01f3",
        L"\x03c3\x03bf\x03c6\x03cc\x03c2 \x03a3\x039f\x03a6\x038c\x03a3", L"\x043f\x0440\x0438\x0432\x0435\x0442 \x041c\x0418\x0420", L"i\x0131\x0130I i\x0131 \x0130I \x0131", L"\x4e2d\x6587" L"abc", L"abc\x4e2d\x6587" L"def",
        L"\xff41\xff42 \xff21\xff22", L"e\x0301t\x0301 E\x0301", L"a\x0301" L"bc", L"\xd801\xdc28\xd801\xdc29 \xd801\xdc00\xd801\xdc01", L"\xd83d\xde00smile", L"\x24d0\x24d1 \x24b6\x24b7", L"\x2170\x2171 \x2160\x2161", L"\x05d0" L"abc", L"\x0e01" L"abc",
        L"\x0149" L"a", L"\xfb01x", L"\x10d0\x10d1", L"\x1c90\x1c91", L"mixed CASE iPhone", L"USA", L"nato and NATO", L"\x00aa\x00ba" L"a", L"a\x00b7" L"b", L"x\x02bcy", L"\x3042" L"abc", L"\xac00" L"abc", L"_a", L"-a", L"'a", L"1a",
    };
    /* 整个词都是大写的不动，那「整个」怎么算 */
    static const WCHAR *const words[] = {
        L"McDonald", L"ABCdef", L"abcDEF", L"A1B", L"A1b", L"1AB", L"1ABc", L"O'NEIL", L"O'neil", L"USA's", L"USA\x2019S", L"AB\x4e2d", L"AB\x4e2d" L"c", L"\x4e2d" L"AB", L"\x4e2d" L"Ab", L"\x4e2d" L"aB",
        L"\x3042" L"XY", L"A\x0301" L"B", L"A\x0301" L"b", L"E\x0301T\x00c9", L"AB\x00df", L"AB\x01c5", L"A\x01c5", L"\x01c4X", L"\x01c4x", L"\x01c5X", L"\x01c5x", L"xX", L"Xx", L"XX", L"X\x00aaY", L"X\x02b0Y", L"XY\xd83d\xde00z",
        L"xY\xd83d\xde00Z", L"a\xd801\xdc00" L"b", L"A\xd801\xdc00", L"A\xd801\xdc28", L"\xd801\xdc00" L"b", L"\xd801\xdc28" L"b", L"\xd801\xdc28" L"B", L"ab\xd800" L"C", L"AB_CD", L"AB_cd", L"aB_CD", L"\x2160\x2170", L"\x2160\x2161" L"a", L"\x24b6\x24d0",
        L"I\x0130", L"I\x0131", L"\x0130I", L"\x0130i", L"\x03a3\x03a3", L"\x03a3\x03c3", L"\x03c3\x03a3", L"\x03b1\x03a3", L"AB\xac00", L"ab\xac00" L"C", L"\x1f88" L"A", L"\x1f80" L"a", L"\x1f80", L"\x1f88", L"\x1f88\x1f89", L"\x1f88" L"a",
    };
    static const WCHAR *const where[] = {L"en-US", L"tr-TR", L"nl-NL"};
    static const DWORD more[] = {LCMAP_LINGUISTIC_CASING, LCMAP_FULLWIDTH, LCMAP_HALFWIDTH, LCMAP_KATAKANA, LCMAP_HIRAGANA, LCMAP_SIMPLIFIED_CHINESE, LCMAP_TRADITIONAL_CHINESE, NORM_IGNORENONSPACE, NORM_IGNORESYMBOLS, LCMAP_SORTKEY,
        LCMAP_BYTEREV};
    for (int i = 0; i < (int)ARRAYSIZE(text); ++i) one(L"en-US", LCMAP_TITLECASE, text[i], -1);
    for (int i = 0; i < (int)ARRAYSIZE(words); ++i) one(L"en-US", LCMAP_TITLECASE, words[i], -1);
    for (int i = 1; i < (int)ARRAYSIZE(where); ++i)
        for (int j = 0; j < 2; ++j) one(where[i], LCMAP_TITLECASE | (j ? LCMAP_LINGUISTIC_CASING : 0), L"ijs i\x0131\x0130I iI IJ", -1);
    for (int i = 0; i < (int)ARRAYSIZE(more); ++i) one(L"en-US", LCMAP_TITLECASE | more[i], L"hello WORLD", -1);
    /* 每个标点后面是不是新的词 */
    for (int c = 0x20; c < 0x180; ++c) {
        WCHAR s[8] = {'a', (WCHAR)c, 'b'}, b[8] = {0};
        LCMapStringEx(L"en-US", LCMAP_TITLECASE, s, 3, b, 8, NULL, NULL, 0);
        printf("after_%x\t%04x %04x\n", c, b[1], b[2]);
    }
    /* 单独一个字变成什么 */
    unsigned changed = 0, hash = 2166136261u;
    for (int c = 1; c < 0xd800; ++c) {
        WCHAR s = (WCHAR)c, t = 0, u = 0;
        LCMapStringEx(L"en-US", LCMAP_TITLECASE, &s, 1, &t, 1, NULL, NULL, 0);
        LCMapStringEx(L"en-US", LCMAP_UPPERCASE, &s, 1, &u, 1, NULL, NULL, 0);
        if (t != u) printf("alone_%x\t%04x upper %04x\n", c, t, u);
        changed += t != s;
        hash = (hash ^ t) * 16777619u;
    }
    printf("alone\t%u %08x\n", changed, hash);
    /* 每个字后面是不是新的词：一段一段记 */
    int start = 1, last = -1;
    for (int c = 1; c <= 0xd800; ++c) {
        WCHAR s[3] = {'a', (WCHAR)c, 'b'}, b[8] = {0};
        int is = -2;
        if (c < 0xd800) LCMapStringEx(L"en-US", LCMAP_TITLECASE, s, 3, b, 8, NULL, NULL, 0), is = b[2] == 'B';
        if (is != last) {
            if (last == 1) printf("break_%x_%x\t1\n", start, c - 1);
            start = c, last = is;
        }
    }
    /* 每个字自己算不算词里头的：放在头一个，后面那个还变不变大写 */
    start = 1, last = -1;
    for (int c = 1; c <= 0xd800; ++c) {
        WCHAR s[2] = {(WCHAR)c, 'b'}, b[4] = {0};
        int is = -2;
        if (c < 0xd800) LCMapStringEx(L"en-US", LCMAP_TITLECASE, s, 2, b, 4, NULL, NULL, 0), is = b[1] == 'b';
        if (is != last) {
            if (last == 1) printf("letter_%x_%x\t1\n", start, c - 1);
            start = c, last = is;
        }
    }
    /* 源和目的是同一块、地方不够 */
    WCHAR b[16] = L"hello world";
    SetLastError(0);
    int r = LCMapStringEx(L"en-US", LCMAP_TITLECASE, b, 11, b, 16, NULL, NULL, 0);
    printf("same\t%d %lu ", r, GetLastError());
    plain(b, 11);
    SetLastError(0);
    r = LCMapStringEx(L"en-US", LCMAP_TITLECASE, L"hello", 5, b, 3, NULL, NULL, 0);
    printf("\nshort\t%d %lu\n", r, GetLastError());
    return 0;
}
