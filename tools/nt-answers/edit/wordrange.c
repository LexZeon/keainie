// SPDX-License-Identifier: MIT
/* 接 breakproc.c 的 insert。文档 EM_SETWORDBREAKPROC、EditWordBreakProcW。
 * 插字位置正好在换行处或相差一字时，从哪行问起，问到什么位置停？库 -lgdi32。 */
#include <windows.h>
#include <stdio.h>

static int recording;
static int CALLBACK words(LPWSTR text, int at, int n, int action)
{
    int from = at;
    if (action == WB_ISDELIMITER) from = at >= 0 && at < n && text[at] == L' ';
    else if (action == WB_LEFT) {
        while (from > 0 && from <= n && text[from - 1] != L' ') --from;
    } else if (action == WB_RIGHT) {
        while (from >= 0 && from < n && text[from] != L' ') ++from;
        while (from >= 0 && from < n && text[from] == L' ') ++from;
    }
    if (recording) printf(" %d:%d/%d=%d", action, at, n, from);
    return from;
}

int main(void)
{
    HWND p = CreateWindowW(L"Static", L"", WS_POPUP, 0, 0, 800, 600, NULL, NULL, NULL, NULL);
    HFONT f = CreateFontW(-13, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0,
                          NONANTIALIASED_QUALITY, 0, L"Courier New");
    if (!p || !f) return 1;
    for (int width = 40; width <= 88; width += 24)
    for (int at = 4; at <= 11; ++at) {
        RECT r = {0, 0, width, 300};
        HWND e = CreateWindowW(L"Edit", L"", WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL,
                               0, 0, 700, 500, p, NULL, NULL, NULL);
        if (!e) return 2;
        SendMessageW(e, WM_SETFONT, (WPARAM)f, 0);
        SendMessageW(e, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, 0);
        SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r);
        SendMessageW(e, EM_SETWORDBREAKPROC, 0, (LPARAM)words);
        SetWindowTextW(e, L"aaaa bbb cccccccccccccc dd ee");
        SendMessageW(e, EM_SETSEL, at, at);
        printf("WordRange/%d_%d", width, at);
        recording = 1;
        SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"x");
        recording = 0;
        int n = (int)SendMessageW(e, EM_GETLINECOUNT, 0, 0);
        printf(" lines");
        for (int i = 0; i < n; ++i) printf(" %ld", (long)SendMessageW(e, EM_LINEINDEX, i, 0));
        puts("");
        DestroyWindow(e);
    }
    DeleteObject(f);
    DestroyWindow(p);
    return 0;
}
