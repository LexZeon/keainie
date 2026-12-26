// SPDX-License-Identifier: MIT
/* 自动换行挑哪里断。
   库：-lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND parent;
static HFONT font;
static void starts(const char *name, const WCHAR *t, int low, int high, int step)
{
    printf("%s", name);
    for (int w = low; w <= high; w += step) {
        RECT r = { 0, 0, w, 500 };
        HWND e = CreateWindowW(L"EDIT", L"", WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL, 0, 0, 800, 560, parent, 0, 0, 0);
        SendMessageW(e, WM_SETFONT, (WPARAM)font, 0);
        SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r);
        SetWindowTextW(e, t);
        int n = (int)SendMessageW(e, EM_GETLINECOUNT, 0, 0);
        printf(" ");
        for (int i = 1; i < n && i < 9; i++) printf("%s%d", i > 1 ? "," : "", (int)SendMessageW(e, EM_LINEINDEX, i, 0));
        if (n == 1) printf("-");
        DestroyWindow(e);
    }
    printf("\n"), fflush(stdout);
}
int main(void)
{
    static const WCHAR marks[] = L"!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~\x00a0\x00ad\x00b7\x00e9\x2010\x2011\x2013\x2014\x2018\x2019"
                                 L"\x201c\x201d\x2026\x2003\x200b\x3000";
    static const WCHAR wide[] = L"\x4e2d\x3042\xac00\xff21\x3001\x3002\x300c\x300d\xff08\xff09\xff0c\xff1f";
    char name[40];
    parent = CreateWindowW(L"#32770", L"wrap", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0);
    font = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    for (const WCHAR *c = marks; *c; c++) {
        WCHAR t[32];
        wsprintfW(t, L"aaaaa%cbbbbb", *c);
        sprintf(name, "mark_%04x", *c), starts(name, t, 36, 92, 8);
        wsprintfW(t, L"aa%c%cbbbbb", *c, *c);
        sprintf(name, "twice_%04x", *c), starts(name, t, 28, 60, 8);
        wsprintfW(t, L"aaa %cbbb", *c);
        sprintf(name, "blank_%04x", *c), starts(name, t, 36, 60, 8);
    }
    for (const WCHAR *c = wide; *c; c++) {
        WCHAR t[64];
        wsprintfW(t, L"aaa%cbbb", *c);
        sprintf(name, "wide_%04x", *c), starts(name, t, 28, 76, 8);
        wsprintfW(t, L"\x4e2d\x6587%c\x4e2d\x6587", *c);
        sprintf(name, "amid_%04x", *c), starts(name, t, 20, 90, 4);
    }
    starts("chinese", L"\x6211\x4eec\x5728\x8bb0\x4e8b\x672c\x91cc\x5199\x4e00\x6bb5\x5f88\x957f\x7684\x8bdd\xff0c\x4e0d\x6362\x884c\x3002"
                      L"\x770b\x5b83\x5728\x54ea\x91cc\x6298\x3002", 30, 200, 10);
    starts("mixed", L"\x6211\x7528 Windows \x5199 hello-world\x7684\x7a0b\x5e8f\x3002", 30, 200, 10);
    starts("emoji", L"\xd83d\xde00\xd83d\xde01\xd83d\xde02\xd83d\xde03\xd83d\xde04\xd83d\xde05", 10, 90, 5);
    starts("accent", L"e\x0301" L"e\x0301" L"e\x0301" L"e\x0301" L"e\x0301" L"e\x0301", 6, 54, 4);
    starts("narrower_than_one", L"WWW WWW", 1, 9, 2);
    starts("ends_blank", L"aaaa ", 16, 48, 8);
    starts("ends_blanks", L"aaaa   ", 16, 64, 8);
    starts("only_blanks", L"        ", 16, 64, 8);
    starts("lead_blanks", L"   aaaa bb", 16, 80, 8);
    starts("tab", L"aa\tbb\tcc", 16, 220, 12);
    starts("two_lines", L"aaaa \r\nbbbb  \r\n cc", 16, 64, 8);
    starts("lone_cr", L"aaaa\rbbbb\ncccc", 16, 80, 8);
    return 0;
}
