/* SPDX-License-Identifier: MIT
 * 窗口过程在 WM_GETMINMAXINFO 里说最小可以很小时，各种样式的窗口最小到多大。
 * 据微软 MINMAXINFO、WM_GETMINMAXINFO、SetWindowPos 的说明，没写的问真机。链接 -lgdi32 -luser32。 */
#include <windows.h>
#include <stdio.h>

static POINT least, most;
static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_GETMINMAXINFO) {
        MINMAXINFO *m = (MINMAXINFO *)lp;
        m->ptMinTrackSize = least;
        m->ptMaxTrackSize = most;
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

int main(void)
{
    static const struct { DWORD style, ex; } s[] = {
        {WS_OVERLAPPEDWINDOW, 0}, {WS_CAPTION, 0}, {WS_CAPTION | WS_THICKFRAME, 0}, {WS_CAPTION | WS_SYSMENU, 0}, {WS_POPUP, 0},
        {WS_POPUP | WS_THICKFRAME, 0}, {WS_POPUP | WS_CAPTION, 0}, {WS_POPUP | WS_CAPTION | WS_THICKFRAME, 0}, {WS_POPUP | WS_BORDER, 0},
        {WS_POPUP | WS_CAPTION | WS_THICKFRAME, WS_EX_TOOLWINDOW}, {WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME, 0},
        {WS_CHILD, 0}, {WS_CHILD | WS_THICKFRAME, 0}, {WS_CHILD | WS_CAPTION, 0}, {WS_CHILD | WS_CAPTION | WS_THICKFRAME, 0},
        {WS_CHILD | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX, 0}, {WS_CHILD | WS_CAPTION | WS_THICKFRAME, WS_EX_CLIENTEDGE},
        {WS_CHILD | WS_CAPTION | WS_THICKFRAME, WS_EX_TOOLWINDOW}, {WS_CHILD | WS_THICKFRAME | WS_VSCROLL | WS_HSCROLL, 0}, {WS_POPUP | WS_DLGFRAME, 0},
        {WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX, 0}, {WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MAXIMIZEBOX, 0},
        {WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX, 0}, {WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, 0},
        {WS_CAPTION | WS_THICKFRAME | WS_SYSMENU, WS_EX_TOOLWINDOW}, {WS_CAPTION | WS_SYSMENU, WS_EX_TOOLWINDOW},
        {WS_CAPTION | WS_THICKFRAME | WS_SYSMENU, WS_EX_CONTEXTHELP}, {WS_OVERLAPPED, 0}, {WS_OVERLAPPED | WS_SYSMENU, 0},
        {WS_CAPTION | WS_THICKFRAME | WS_SYSMENU, WS_EX_DLGMODALFRAME}, {WS_POPUP | WS_THICKFRAME, WS_EX_CLIENTEDGE}};
    static const POINT l[] = {{1, 1}, {0, 0}, {-30, -30}, {40, 30}, {90, 70}};
    WNDCLASSW wc = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"Least"};
    RegisterClassW(&wc);
    HWND top = CreateWindowW(L"Least", L"", WS_POPUP, 0, 0, 800, 600, NULL, NULL, wc.hInstance, NULL);
    for (int i = 0; i < (int)ARRAYSIZE(s); ++i)
        for (int j = 0; j < (int)ARRAYSIZE(l); ++j) {
            RECT r;
            least = l[j];
            most = (POINT){3000, 3000};
            HWND w = CreateWindowExW(s[i].ex, L"Least", L"", s[i].style, 0, 0, 5, 6, s[i].style & WS_CHILD ? top : NULL, NULL, wc.hInstance, NULL);
            GetWindowRect(w, &r);
            printf("least_%d_%d\tmade %ldx%ld", i, j, r.right - r.left, r.bottom - r.top);
            SetWindowPos(w, NULL, 0, 0, 300, 200, SWP_NOZORDER | SWP_NOACTIVATE);
            SetWindowPos(w, NULL, 0, 0, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE);
            GetWindowRect(w, &r);
            printf(" set %ldx%ld", r.right - r.left, r.bottom - r.top);
            most = (POINT){20, 25};
            SetWindowPos(w, NULL, 0, 0, 300, 200, SWP_NOZORDER | SWP_NOACTIVATE);
            GetWindowRect(w, &r);
            printf(" most %ldx%ld\n", r.right - r.left, r.bottom - r.top);
            DestroyWindow(w);
        }
    DestroyWindow(top);
    return 0;
}
