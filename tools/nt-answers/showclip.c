/* SPDX-License-Identifier: MIT
 * 接 movepaint.c 的 fresh_clip_none、MoveKidClip/fresh_plain_none。文档
 * ShowWindow、WM_NCPAINT、WM_ERASEBKGND、BeginPaint。父窗欠画多少时孩子会
 * 当场擦背景？回调里藏起孩子后还擦不擦？在一次性桌面跑。库 -luser32。 */
#include <windows.h>
#include <stdio.h>

static HWND parent, child, inner;
static int record, hide;

static LRESULT CALLBACK proc(HWND h, UINT msg, WPARAM w, LPARAM l)
{
    if (record) {
        char id = h == parent ? 'P' : h == child ? 'C' : 'G';
        if (msg == WM_NCPAINT) printf(" %c.nc%s", id, w == 1 ? "*" : "");
        if (msg == WM_ERASEBKGND) {
            printf(" %c.erase", id);
            if (h == parent && hide) {
                hide = 0;
                ShowWindow(child, SW_HIDE);
            }
        }
        if (msg == WM_PAINT) printf(" %c.paint", id);
        if (msg == WM_WINDOWPOSCHANGED) printf(" %c.changed", id);
    }
    return DefWindowProcW(h, msg, w, l);
}

static void pump(void)
{
    MSG msg;
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
}

static int one(DWORD clip, DWORD below, DWORD siblings, int mode)
{
    HINSTANCE instance = GetModuleHandleW(NULL);
    RECT part = {0, 0, 20, 20};
    const WCHAR *name = L"ShowClip";
    parent = CreateWindowW(name, L"", WS_POPUP | clip, 80, 80, 320, 220, NULL, NULL, instance, NULL);
    if (!parent) return 1;
    if (mode >= 2) {
        ShowWindow(parent, SW_SHOWNA);
        if (mode >= 3) pump();
        if (mode == 4 || mode == 5) InvalidateRect(parent, mode == 4 ? &part : NULL, FALSE);
    }
    child = CreateWindowW(name, L"", WS_CHILD | WS_DLGFRAME | siblings | below | (mode < 2 ? WS_VISIBLE : 0),
                          60, 50, 200, 140, parent, NULL, instance, NULL);
    if (!child) return 2;
    inner = CreateWindowW(name, L"", WS_CHILD | WS_VISIBLE | WS_BORDER, 10, 10, 60, 40, child, NULL, instance, NULL);
    if (!inner) return 3;
    printf("ShowClip/%d%d%d_%d", !!clip, !!below, !!siblings, mode);
    record = 1;
    hide = mode == 1;
    ShowWindow(mode < 2 ? parent : child, SW_SHOWNA);
    printf(" | visible=%d owed=%d%d%d |", !!IsWindowVisible(child), !!GetUpdateRect(parent, NULL, FALSE),
           !!GetUpdateRect(child, NULL, FALSE), !!GetUpdateRect(inner, NULL, FALSE));
    pump();
    record = 0;
    puts("");
    DestroyWindow(parent);
    pump();
    return 0;
}

int main(void)
{
    WNDCLASSW c = {0};
    c.lpfnWndProc = proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    c.lpszClassName = L"ShowClip";
    if (!RegisterClassW(&c)) return 4;
    for (int i = 0; i < 8; ++i)
        for (int mode = 0; mode < 6; ++mode) {
            int result = one(i & 4 ? WS_CLIPCHILDREN : 0, i & 2 ? WS_CLIPCHILDREN : 0,
                             i & 1 ? WS_CLIPSIBLINGS : 0, mode);
            if (result) return result;
        }
    return 0;
}
