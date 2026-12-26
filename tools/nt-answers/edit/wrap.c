// SPDX-License-Identifier: MIT
/* 自动换行折在哪：一段很长的字折出来几行、每行从哪起；改一处以后重折得对不对。
   库：-lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

static WCHAR text[60000];
static int len;
static unsigned seed;
static unsigned rnd(void) { return seed = seed * 1103515245u + 12345u, (seed >> 16) & 0x7fff; }
static void add(int c) { text[len++] = (WCHAR)c; text[len] = 0; }
static void words(int total, int low, int high, int from, int kinds)
{
    int end = len + total;
    while (len < end) {
        int n = low + rnd() % (high - low + 1);
        while (n-- && len < end) add(from + rnd() % kinds);
        if (len < end) add(' ');
    }
}
static void make(int which)
{
    len = 0, text[0] = 0, seed = 7 + which;
    switch (which) {
    case 0: words(3000, 1, 9, 'a', 26); break;                              /* 平常的字 */
    case 1: words(1500, 2, 7, 'i', 1), words(1500, 2, 7, 'W', 1); break;    /* 先窄后宽 */
    case 2: words(1500, 2, 7, 'W', 1), words(1500, 2, 7, 'i', 1); break;    /* 先宽后窄 */
    case 3: for (int i = 0; i < 3000; i++) add('a' + rnd() % 26); break;    /* 一个空格都没有 */
    case 4: words(200, 3, 6, 'a', 26); for (int i = 0; i < 400; i++) add(' '); words(400, 3, 6, 'a', 26); break;
    case 5: for (int i = 0; i < 300; i++) { words(4, 2, 4, 'a', 26), add('\t'); } break;
    case 6: for (int i = 0; i < 20; i++) { words(300, 1, 9, 'a', 26), add('\r'), add('\n'); } break;
    case 7: words(100, 3, 6, 'a', 26); for (int i = 0; i < 500; i++) add('x'); add(' '); words(300, 3, 6, 'a', 26); break;
    case 8: for (int i = 0; i < 600; i++) { words(3, 1, 3, 'a', 26), add('-'); } break;
    }
}
static void lines(const char *name, HWND e)
{
    int n = (int)SendMessageW(e, EM_GETLINECOUNT, 0, 0), i;
    unsigned h = 0;
    for (i = 0; i < n; i++) h = h * 31 + (unsigned)SendMessageW(e, EM_LINEINDEX, i, 0);
    printf("%s lines=%d hash=%08x starts", name, n, h);
    for (i = 1; i < n && i < 9; i++) printf(" %d", (int)SendMessageW(e, EM_LINEINDEX, i, 0));
    printf(" last %d len %d\n", (int)SendMessageW(e, EM_LINEINDEX, n - 1, 0),
           (int)SendMessageW(e, EM_LINELENGTH, SendMessageW(e, EM_LINEINDEX, n / 2, 0), 0));
    fflush(stdout);
}
int main(void)
{
    static const struct { const char *name; const WCHAR *face; int height, width; } fonts[] = {
        { "courier", L"Courier New", -13, 400 }, { "courier_narrow", L"Courier New", -13, 60 }, { "arial", L"Arial", -16, 500 },
    };
    HWND p = CreateWindowW(L"#32770", L"wrap", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0);
    for (int f = 0; f < 3; f++) {
        HFONT font = CreateFontW(fonts[f].height, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, fonts[f].face);
        for (int t = 0; t < 9; t++) {
            char name[64];
            RECT r = { 0, 0, fonts[f].width, 500 };
            HWND e = CreateWindowW(L"EDIT", L"", WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL, 0, 0, 800, 560, p, 0, 0, 0);
            SendMessageW(e, WM_SETFONT, (WPARAM)font, 0);
            SendMessageW(e, EM_SETLIMITTEXT, 0, 0);
            SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r);
            make(t);
            SetWindowTextW(e, text);
            sprintf(name, "%s_%d", fonts[f].name, t), lines(name, e);
            SendMessageW(e, EM_SETSEL, 40, 40), SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"hello wide world ");
            sprintf(name, "%s_%d_insert", fonts[f].name, t), lines(name, e);
            SendMessageW(e, EM_SETSEL, len / 2, len / 2 + 90), SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"");
            sprintf(name, "%s_%d_cut", fonts[f].name, t), lines(name, e);
            SendMessageW(e, EM_SETSEL, 200, 201), SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"QQ");
            sprintf(name, "%s_%d_put", fonts[f].name, t), lines(name, e);
            DestroyWindow(e);
        }
        DeleteObject(font);
    }
    /* 写字的地方窄得放不下几个字，字后头又跟着不占地方的记号 */
    {
        static const WCHAR *marks[] = { L"e\x301" L"e\x301" L"e\x301" L"e\x301", L"\x5d1\x5b0\x5d1\x5b0\x5d1\x5b0\x5d1\x5b0", L"a\x301\x323" L"b\x301\x323" L"c" };
        HFONT font = CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
        for (int t = 0; t < 3; t++) for (int w = 8; w <= 32; w += 4) {
            char name[64];
            RECT r = { 0, 0, w, 500 };
            HWND e = CreateWindowW(L"EDIT", L"", WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL, 0, 0, 800, 560, p, 0, 0, 0);
            SendMessageW(e, WM_SETFONT, (WPARAM)font, 0);
            SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r);
            SetWindowTextW(e, marks[t]);
            sprintf(name, "marks_%d_%d", t, w), lines(name, e);
            DestroyWindow(e);
        }
        DeleteObject(font);
    }
    return 0;
}
