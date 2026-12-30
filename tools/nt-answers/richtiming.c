// SPDX-License-Identifier: MIT
/* 接 richsmall.c。按 WM_WINDOWPOSCHANGED、WM_SIZE 和 WM_STYLECHANGED，
 * 记竖条出现的次序，分开 MoveWindow 当场和后来派发的消息。库 -luser32。 */
#include <windows.h>
#include <stdio.h>

static WNDPROC before;
static int depth, watching;

static LRESULT CALLBACK trace(HWND h, UINT m, WPARAM w, LPARAM l)
{
    LRESULT result;
    const char *name = NULL;
    if (!watching) return CallWindowProcW(before, h, m, w, l);
    switch (m) {
    case WM_WINDOWPOSCHANGING: name = "pos"; break;
    case WM_WINDOWPOSCHANGED: name = "moved"; break;
    case WM_NCCALCSIZE: name = "calc"; break;
    case WM_SIZE: name = "size"; break;
    case WM_STYLECHANGING: name = "style"; break;
    case WM_STYLECHANGED: name = "styled"; break;
    case WM_PAINT: name = "paint"; break;
    }
    if (!name) return CallWindowProcW(before, h, m, w, l);
    printf(" %d%s%d", depth++, name, !!(GetWindowLongW(h, GWL_STYLE) & WS_VSCROLL));
    if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED)
        printf("/%x", ((WINDOWPOS *)l)->flags);
    result = CallWindowProcW(before, h, m, w, l);
    printf(" %d/%s%d", --depth, name, !!(GetWindowLongW(h, GWL_STYLE) & WS_VSCROLL));
    return result;
}

int main(void)
{
    static const int widths[] = {18, 200, 18, 1, 200}, heights[] = {0, 0, 1, 40, 40};
    HINSTANCE app = GetModuleHandleW(NULL);
    HWND top = CreateWindowW(L"Static", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 10, 10, 500, 400, NULL, NULL, app, NULL);
    if (!top) return 1;
    for (int v = 0; v < 2; ++v) {
        if (!LoadLibraryW(v ? L"msftedit.dll" : L"riched20.dll")) return 2;
        for (int i = 0; i < 5; ++i)
        for (int edge = 0; edge < 2; ++edge) {
            MSG m;
            int count = 0;
            HWND h = CreateWindowExW(edge ? WS_EX_CLIENTEDGE : 0, v ? L"RichEdit50W" : L"RichEdit20W", L"",
                                     WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL,
                                     0, 0, 300, 200, top, NULL, app, NULL);
            if (!h) return 3;
            SetWindowTextW(h, L"one two three four five six\r\nseven\r\neight nine ten eleven\r\ntwelve\r\nthirteen fourteen\r\nfifteen");
            before = (WNDPROC)SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)trace);
            if (!before) return 4;
            printf("RichOrder/%d_%d_%d", v ? 50 : 20, i, edge);
            watching = 1;
            MoveWindow(h, 0, 0, widths[i], heights[i], TRUE);
            printf(" |");
            while (count < 100 && PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
                printf(" +%x", m.message);
                DispatchMessageW(&m);
                ++count;
            }
            watching = 0;
            printf(" end%d\n", count);
            SetWindowLongPtrW(h, GWLP_WNDPROC, (LONG_PTR)before);
            DestroyWindow(h);
        }
    }
    DestroyWindow(top);
    return 0;
}
