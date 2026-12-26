// SPDX-License-Identifier: MIT
/* ScriptBreak 说哪些字前后能折（文档「SCRIPT_LOGATTR」的 fSoftBreak、fWhiteSpace）。aa 夹一个字接 bb；中字夹一个字接中字。
   库：-lusp10 -lgdi32 */
#include <windows.h>
#include <usp10.h>
#include <stdio.h>
static void ask(const char *name, const WCHAR *t)
{
    SCRIPT_ITEM items[40];
    SCRIPT_LOGATTR a[64] = { { 0 } };
    int n = 0, len = lstrlenW(t);
    HRESULT hr = ScriptItemize(t, len, 39, NULL, NULL, items, &n);
    printf("%s %lx ", name, hr);
    for (int i = 0; i < n; i++)
        ScriptBreak(t + items[i].iCharPos, items[i + 1].iCharPos - items[i].iCharPos, &items[i].a, a + items[i].iCharPos);
    for (int i = 0; i < len; i++) printf("%c%s", a[i].fSoftBreak ? 'B' : a[i].fWhiteSpace ? 'w' : '.', a[i].fSoftBreak && a[i].fWhiteSpace ? "w" : "");
    printf("\n"), fflush(stdout);
}
int main(void)
{
    char name[40];
    WCHAR t[64];
    for (int c = 0x21; c < 0x7f; c++) {
        if (c == '1') c = ':';
        if (c == 'B') c = '[';
        if (c == 'b') c = '{';
        wsprintfW(t, L"aa%cbb %cb", c, c), sprintf(name, "a_%02x", c), ask(name, t);
        wsprintfW(t, L"11%c22 %c2", c, c), sprintf(name, "d_%02x", c), ask(name, t);
        wsprintfW(t, L"\x4e2d%c\x6587", c), sprintf(name, "z_%02x", c), ask(name, t);
    }
    static const WCHAR more[] = L"\x9\xa0\xad\xb7\xe9\x2003\x200b\x2010\x2011\x2013\x2014\x2018\x2019\x201c\x201d\x2026\x3000\x4e2d\x3042\x30fc\x3063\xac00\xff21"
                                L"\x3001\x3002\x300a\x300b\x300c\x300d\xff01\xff08\xff09\xff0c\xff1a\xff1b\xff1f\x00b0\x20ac\xffe5\xa3";
    for (const WCHAR *c = more; *c; c++) {
        wsprintfW(t, L"aa%cbb", *c), sprintf(name, "a_%04x", *c), ask(name, t);
        wsprintfW(t, L"\x4e2d\x6587%c\x4e2d\x6587", *c), sprintf(name, "z_%04x", *c), ask(name, t);
    }
    ask("blanks", L"  aa   bb\t\tcc");
    ask("emoji", L"\xd83d\xde00\xd83d\xde01" L"a\xd83d\xde02");
    return 0;
}
