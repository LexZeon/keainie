// SPDX-License-Identifier: MIT
/* 接 shaperoom 的希伯来文、阿拉伯文叠标和泰文、老挝文的拆字。
 * 微软 ScriptShape、SCRIPT_VISATTR、GetGlyphIndicesW。先查各字有没有字形，
 * 再从正好够原字数起找第一次成功的容量，打印实际字形、簇号、附标和停点。
 * 库 -lgdi32 -lusp10。只用内存 DC。 */
#include <windows.h>
#include <usp10.h>
#include <stdio.h>

static void ask(HDC dc, const WCHAR *text)
{
    SCRIPT_ITEM items[16];
    int n = lstrlenW(text), count, i, j;
    WORD cmap[16];
    HRESULT hr;
    printf("text");
    for (i = 0; i < n; ++i) printf(" %04x", text[i]);
    if (GetGlyphIndicesW(dc, text, n, cmap, GGI_MARK_NONEXISTING_GLYPHS) == GDI_ERROR)
    {
        puts(" cmap failed");
        return;
    }
    printf(" cmap");
    for (i = 0; i < n; ++i) printf(" %04x", cmap[i]);
    hr = ScriptItemize(text, n, 15, NULL, NULL, items, &count);
    if (FAILED(hr)) { printf(" itemize=%lx\n", hr); return; }
    for (i = 0; i < count; ++i)
    {
        int start = items[i].iCharPos, len = items[i+1].iCharPos - start, cap;
        for (cap = len; cap <= 48; ++cap)
        {
            SCRIPT_ANALYSIS sa = items[i].a;
            SCRIPT_CACHE cache = NULL;
            SCRIPT_VISATTR attr[48] = {0};
            SCRIPT_LOGATTR log[16] = {0};
            WORD glyphs[48] = {0}, clusters[16] = {0};
            int got = 0;
            hr = ScriptShape(dc, &cache, text + start, len, cap, &sa, glyphs, clusters, attr, &got);
            ScriptFreeCache(&cache);
            if (hr == E_OUTOFMEMORY && cap < 48) continue;
            printf(" | %d+%d cap%d hr=%lx", start, len, cap, hr);
            if (hr != S_OK || got < 0 || got > cap) break;
            for (j = 0; j < got; ++j)
                printf(" %04x%s%s%s", glyphs[j], attr[j].fClusterStart ? "c" : "-",
                       attr[j].fDiacritic ? "d" : "-", attr[j].fZeroWidth ? "z" : "-");
            printf(" cl");
            for (j = 0; j < len; ++j) printf(" %u", clusters[j]);
            if (ScriptBreak(text + start, len, &sa, log) == S_OK)
            {
                printf(" stops ");
                for (j = 0; j < len; ++j) printf("%d", log[j].fCharStop);
            }
            break;
        }
    }
    putchar('\n');
}

int main(void)
{
    static const char *const fonts[] = {"Tahoma", "Microsoft Sans Serif", "Segoe UI", "Arial"};
    static const WCHAR pairs[][2] = {{0x5d0,0x5b0}, {0x5d0,0x5b4}, {0x628,0x64e},
        {0x628,0x651}, {0xe01,0xe33}, {0xe01,0xe34}, {0xe81,0xeb3}, {0x780,0x7a6}, {0xd9a,0xddd}};
    HDC dc = CreateCompatibleDC(NULL);
    unsigned f, k;
    if (!dc) return 1;
    for (f = 0; f < ARRAYSIZE(fonts); ++f)
    {
        HFONT font = CreateFontA(-20, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, fonts[f]);
        HGDIOBJ old;
        char name[128];
        if (!font || !(old = SelectObject(dc, font))) return 1;
        if (!GetTextFaceA(dc, sizeof(name), name)) return 1;
        printf("font %s -> %s\n", fonts[f], name);
        ask(dc, L"\x25cc");
        ask(dc, L"\x0e4d\x0e32");
        ask(dc, L"\x0ecd\x0eb2");
        ask(dc, L"\x05d0\x05b0\x05b4\x05b0");
        ask(dc, L"\x0628\x064e\x0651\x064e");
        for (k = 0; k < ARRAYSIZE(pairs); ++k)
        {
            WCHAR text[8] = {pairs[k][0]};
            int m;
            for (m = 1; m <= 6; ++m)
            {
                text[m] = pairs[k][1];
                ask(dc, text);
                ask(dc, text + 1);
            }
        }
        SelectObject(dc, old);
        DeleteObject(font);
    }
    DeleteDC(dc);
    return 0;
}
