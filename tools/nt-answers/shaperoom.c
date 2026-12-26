// SPDX-License-Identifier: MIT
/* 一个字拆成几个字形时放不放得下：ScriptShape 给的格子从正好等于字数起一格一格加，答什么、数组外面动没动（文档「ScriptShape」：
   放不下答 E_OUTOFMEMORY，加大再来）；再把 1 到 60 个、2000 个泰文 ำ 交给输入框、DrawText、TextOut、ScriptStringAnalyse，每加一个就核对堆
   库：-lusp10 -lgdi32 */
#include <windows.h>
#include <usp10.h>
#include <stdio.h>
static const char *const fonts[] = { "Tahoma", "Microsoft Sans Serif", "Segoe UI" };
static LONG WINAPI fell(EXCEPTION_POINTERS *x)
{
    if (x->ExceptionRecord->ExceptionCode < 0xc0000000) return EXCEPTION_CONTINUE_SEARCH;
    printf("crash %lx\n", x->ExceptionRecord->ExceptionCode); fflush(stdout); TerminateProcess(GetCurrentProcess(), 9); return 0;
}
static BOOL whole(void)
{
    HANDLE h[64]; DWORD n = GetProcessHeaps(64, h), i;
    for (i = 0; i < n && i < 64; i++) if (!HeapValidate(h[i], 0, NULL)) return FALSE;
    return TRUE;
}
static void rooms(HDC dc, const char *font)
{
    /* 泰文、老挝文的 ำ，僧伽罗、孟加拉、奥里亚、泰米尔、泰卢固、卡纳达、马拉雅拉姆拆成两三块的元音，附标叠着的希伯来、阿拉伯、叙利亚、它拿 */
    static const WCHAR *const texts[] = { L"\x0e01\x0e33", L"\x0e33", L"\x0e33\x0e33\x0e33\x0e33", L"\x0e19\x0e49\x0e33", L"\x0e01\x0e32", L"ab", L"\x0eb3\x0eb3\x0eb3",
        L"\x0dde", L"\x0d9a\x0ddd", L"\x0d9a\x0dda\x0d9a\x0ddc", L"\x0995\x09cb\x0995\x09cc", L"\x09cb\x09cb", L"\x0b15\x0b4b\x0b4c", L"\x0b95\x0bca\x0bcb\x0bcc", L"\x0c15\x0c48\x0c48",
        L"\x0c95\x0cca\x0ccb", L"\x0d15\x0d4a\x0d4b\x0d4c", L"\x05d0\x05b0\x05b0\x05b0\x05b0", L"\x0628\x064e\x064e\x064e\x064e", L"\x0712\x0730\x0730\x0730\x0730", L"\x0780\x07a6\x07a6\x07a6\x07a6" };
    int i, k, z, total = 0;
    for (i = 0; i < ARRAYSIZE(texts); i++)
    {
        int n = lstrlenW(texts[i]);
        for (k = n; k <= 3 * n + 2; k++)
        {
            SCRIPT_ITEM item[20]; SCRIPT_CACHE cache = NULL; WORD glyphs[64], clust[64]; SCRIPT_VISATTR attr[64]; int items, count = -1, outside = 0; HRESULT hr;
            memset(glyphs, 0xee, sizeof(glyphs)); memset(clust, 0xee, sizeof(clust)); memset(attr, 0xee, sizeof(attr));
            ScriptItemize(texts[i], n, 19, NULL, NULL, item, &items);
            hr = ScriptShape(dc, &cache, texts[i], n, k, &item[0].a, glyphs, clust, attr, &count);
            for (z = k; z < 64; z++) outside += glyphs[z] != 0xeeee || *(WORD *)&attr[z] != 0xeeee;
            for (z = n; z < 64; z++) outside += clust[z] != 0xeeee;
            printf("%s %04x x%d in %d: %lx %d, outside %d\n", font, texts[i][0], n, k, hr, hr ? 0 : count, outside);
            total += outside; ScriptFreeCache(&cache);
        }
    }
    printf("%s: outside %d\n", font, total);
}
static void use(HDC dc, HWND edit, int way, const WCHAR *t, int n)
{
    RECT r = { 0, 0, 500, 40 }; SIZE s; SCRIPT_STRING_ANALYSIS a;
    if (way <= 1) { SendMessageW(edit, WM_CHAR, t[n - 1], 1); UpdateWindow(edit); }
    if (way == 2) DrawTextW(dc, t, n, &r, 0);
    if (way == 3 && !ScriptStringAnalyse(dc, t, n, n * 3 / 2 + 16, -1, SSA_GLYPHS | SSA_FALLBACK, 0, NULL, NULL, NULL, NULL, NULL, &a)) ScriptStringFree(&a);
    if (way == 4) { SetWindowTextW(edit, t); UpdateWindow(edit); }
    if (way == 5) { GetTextExtentPoint32W(dc, t, n, &s); TextOutW(dc, 0, 0, t, n); }
}
/* 排得完整：连着的 ำ 每多一个，ScriptStringAnalyse 量出来的宽多一样多。格子给够三倍：真 Windows 照给的数排，
   给文档里建议的一倍半加 16 时，第 11 个起宽就变了，也答 S_OK；我们不看这个数，自己加大 */
static void even(HDC dc, const char *font, const WCHAR *t)
{
    int n, wide[61] = { 0 }, odd = 0;
    for (n = 1; n <= 60; n++)
    {
        SCRIPT_STRING_ANALYSIS a; const SIZE *size;
        if (ScriptStringAnalyse(dc, t, n, n * 3 + 16, -1, SSA_GLYPHS | SSA_FALLBACK, 0, NULL, NULL, NULL, NULL, NULL, &a)) { odd++; continue; }
        if ((size = ScriptString_pSize(a))) wide[n] = size->cx;
        ScriptStringFree(&a);
    }
    for (n = 5; n <= 60; n++) odd += wide[n] - wide[n - 1] != wide[4] - wide[3] || !wide[n];
    printf("%s, 60 in a row: %d of another width\n", font, odd);
}
int main(void)
{
    static const char *const ways[] = { "line typed", "multi typed", "DrawText", "ScriptStringAnalyse", "line set", "TextOut" };
    static WCHAR t[2001]; HWND parent; int f, w, n; setvbuf(stdout, NULL, _IONBF, 0); AddVectoredExceptionHandler(1, fell);
    parent = CreateWindowW(L"STATIC", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 600, 400, NULL, NULL, NULL, NULL);
    for (f = 0; f < ARRAYSIZE(fonts); f++)
    {
        HDC dc = CreateCompatibleDC(NULL); HFONT font = CreateFontA(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, fonts[f]); SelectObject(dc, font);
        for (n = 0; n < 2000; n++) t[n] = 0xe33;
        rooms(dc, fonts[f]); even(dc, fonts[f], t);
        for (w = 0; w < ARRAYSIZE(ways); w++)
        {
            HWND edit = CreateWindowW(L"EDIT", L"", WS_CHILD | WS_VISIBLE | (w == 1 ? ES_MULTILINE : ES_AUTOHSCROLL), 0, 0, 300, 60, parent, NULL, NULL, NULL); BOOL ok = TRUE;
            SendMessageW(edit, WM_SETFONT, (WPARAM)font, 0);
            t[2000] = 0; for (n = 1; n <= 60 && ok; n++) { t[n] = 0; use(dc, edit, w, t, n); t[n] = 0xe33; ok = whole(); }
            if (ok && w >= 2) { t[2000] = 0; use(dc, edit, w, t, 2000); ok = whole(); }
            printf("%s, %s: %s\n", fonts[f], ways[w], ok ? "heap whole" : "heap spoilt"); DestroyWindow(edit);
        }
        DeleteDC(dc); DeleteObject(font);
    }
    return 0;
}
