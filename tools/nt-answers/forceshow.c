// SPDX-License-Identifier: MIT
// 据微软 ShowWindow（SW_FORCEMINIMIZE）、SetWindowPos、SetWindowPlacement、SetWindowLongW：强制最小化以后、程序取消息以前，
// 又显示出来、藏起来、挪地方、换样式的，取消息时还最不最小化。旁边另有一扇看得见的。库：-luser32
#include <windows.h>
#include <stdio.h>

static HWND make(int x, int y)
{
    return CreateWindowExW(0, L"STATIC", L"w", WS_OVERLAPPEDWINDOW | WS_VISIBLE, x, y, 320, 240, NULL, NULL, NULL, NULL);
}

static void pump(void)
{
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}

int main(void)
{
    static const struct { const char *name; int show; UINT flags; } cases[] = {
        {"nothing", -1, 0}, {"hide", SW_HIDE, 0}, {"show", SW_SHOW, 0}, {"showna", SW_SHOWNA, 0},
        {"shownoactivate", SW_SHOWNOACTIVATE, 0}, {"restore", SW_RESTORE, 0}, {"normal", SW_SHOWNORMAL, 0},
        {"max", SW_SHOWMAXIMIZED, 0}, {"min", SW_SHOWMINNOACTIVE, 0}, {"place_show", -1, SWP_SHOWWINDOW},
        {"place_hide", -1, SWP_HIDEWINDOW}, {"place_move", -1, SWP_NOZORDER}, {"show_hide", -2, 0},
        {"placement", -3, 0}, {"style", -4, 0} };
    for (unsigned i = 0; i < sizeof(cases) / sizeof(*cases); i++) {
        HWND beside = make(200, 150), w = make(100, 100);
        pump();
        ShowWindow(w, SW_FORCEMINIMIZE);
        printf("FS/%s", cases[i].name);
        if (cases[i].show >= 0) ShowWindow(w, cases[i].show);
        if (cases[i].flags) SetWindowPos(w, NULL, 40, 45, 300, 200, cases[i].flags | SWP_NOACTIVATE);
        if (cases[i].show == -2) { ShowWindow(w, SW_SHOWNA); ShowWindow(w, SW_HIDE); }
        if (cases[i].show == -3) {
            WINDOWPLACEMENT p = { sizeof(p) };
            GetWindowPlacement(w, &p);
            p.showCmd = SW_SHOWNOACTIVATE;
            SetWindowPlacement(w, &p);
        }
        if (cases[i].show == -4) SetWindowLongW(w, GWL_STYLE, GetWindowLongW(w, GWL_STYLE) | WS_VISIBLE);
        printf(" now=%d%d%d", !!IsWindowVisible(w), !!IsIconic(w), !!IsZoomed(w));
        pump();
        printf(" then=%d%d%d\n", !!IsWindowVisible(w), !!IsIconic(w), !!IsZoomed(w));
        DestroyWindow(w);
        DestroyWindow(beside);
        pump();
    }
    return 0;
}
