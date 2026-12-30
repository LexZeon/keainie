/* SPDX-License-Identifier: MIT
 * CascadeWindows、TileWindows 把几扇子窗口摆在哪、多大：扇数、框的大小、固定大小的窗口、系统 DPI 下各问一遍。
 * 据微软 CascadeWindows、TileWindows 的说明，没写的问真机。链接 -lgdi32 -luser32。 */
#include <windows.h>
#include <stdio.h>

#define MOST 14
static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_GETMINMAXINFO) {
        MINMAXINFO *m = (MINMAXINFO *)lp;
        m->ptMinTrackSize.x = m->ptMinTrackSize.y = 1;
        m->ptMaxTrackSize.x = m->ptMaxTrackSize.y = 5000;
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

int main(void)
{
    static const RECT r[] = {{0, 0, 300, 200}, {10, 20, 310, 220}, {0, 0, 1000, 700}, {0, 0, 1024, 768}, {0, 0, 640, 480}, {-50, -60, 450, 340}, {0, 0, 200, 900}, {0, 0, 60, 60},
        {0, 0, 10, 900}, {0, 0, 330, 900}, {0, 0, 340, 900}, {0, 0, 280, 500}, {0, 0, 100, 700}, {0, 0, 40, 100}, {0, 0, 900, 10}, {300, 200, 0, 0}, {0, 0, 0, 900}, {5, 5, 5, 5}};
    WNDCLASSW wc = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"Cascade"};
    HWND top, w[MOST];
    RegisterClassW(&wc);
    top = CreateWindowW(L"Cascade", L"", WS_POPUP, 0, 0, 800, 600, NULL, NULL, wc.hInstance, NULL);
    printf("metrics\t%d %d %d %d %d\n", GetSystemMetrics(SM_CYCAPTION), GetSystemMetrics(SM_CYDLGFRAME), GetSystemMetrics(SM_CXSIZEFRAME), GetSystemMetrics(SM_CYSIZE), GetSystemMetrics(SM_CXPADDEDBORDER));
    for (int i = 0; i < MOST; ++i)
        w[i] = CreateWindowW(L"Cascade", L"", WS_CHILD | WS_VISIBLE | WS_CAPTION | (i % 5 == 3 ? 0 : WS_THICKFRAME), i, i, 90, 80, top, NULL, wc.hInstance, NULL);
    for (int k = 0; k <= (int)ARRAYSIZE(r); ++k)
        for (int n = 1; n <= MOST; n += n < 5 ? 1 : 3)
            for (int how = 0; how < 3; ++how) {
                const RECT *at = k < (int)ARRAYSIZE(r) ? &r[k] : NULL;
                for (int i = 0; i < MOST; ++i) SetWindowPos(w[i], NULL, i, i, 90, 80, SWP_NOZORDER);
                int done = how == 2 ? CascadeWindows(top, 0, at, n, w) : TileWindows(top, how ? MDITILE_HORIZONTAL : MDITILE_VERTICAL, at, n, w);
                printf("%s_%d_%d\t%d", how == 2 ? "cascade" : how ? "across" : "down", k, n, done);
                for (int i = 0; i < n; ++i) {
                    RECT q;
                    GetWindowRect(w[i], &q);
                    printf(" %ld,%ld,%ldx%ld", q.left, q.top, q.right - q.left, q.bottom - q.top);
                }
                printf("\n");
            }
    DestroyWindow(top);
    return 0;
}
