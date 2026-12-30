// SPDX-License-Identifier: MIT
// 微软 SetWindowPlacement、WINDOWPLACEMENT、MonitorFromRect。屏外的窗口会挪回，挪到哪、
// 只剩一条边和工具窗口怎样，等答案。每次新建隐藏窗口，全程 SW_HIDE。链接 user32。
#include <windows.h>
#include <stdio.h>

static int ask(DWORD ex, const char *name, int x, int y)
{
    HWND w = CreateWindowExW(ex, L"STATIC", L"", WS_OVERLAPPEDWINDOW,
                             60, 60, 320, 200, NULL, NULL, GetModuleHandleW(NULL), NULL);
    WINDOWPLACEMENT p = {0};
    RECT r = {0};
    p.length = sizeof p;
    if (!w) return 1;
    p.showCmd = SW_HIDE;
    p.ptMinPosition.x = p.ptMinPosition.y = -1;
    p.ptMaxPosition = p.ptMinPosition;
    SetRect(&p.rcNormalPosition, x, y, x + 320, y + 200);
    BOOL ok = SetWindowPlacement(w, &p);
    BOOL got = GetWindowRect(w, &r) && GetWindowPlacement(w, &p);
    printf("DailyPlace/%s_%s\tset=%d get=%d visible=%d rect=%ld,%ld,%ld,%ld normal=%ld,%ld,%ld,%ld\n",
           ex ? "tool" : "top", name, !!ok, !!got, !!IsWindowVisible(w),
           r.left, r.top, r.right, r.bottom, p.rcNormalPosition.left, p.rcNormalPosition.top,
           p.rcNormalPosition.right, p.rcNormalPosition.bottom);
    DestroyWindow(w);
    return !ok || !got;
}

int main(void)
{
    int x = GetSystemMetrics(SM_XVIRTUALSCREEN), y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    int right = x + GetSystemMetrics(SM_CXVIRTUALSCREEN), bottom = y + GetSystemMetrics(SM_CYVIRTUALSCREEN);
    RECT work = {0};
    if (!SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0)) return 1;
    printf("DailyPlace/desktop\t%d,%d,%d,%d work=%ld,%ld,%ld,%ld screens=%d\n",
           x, y, right, bottom, work.left, work.top, work.right, work.bottom, GetSystemMetrics(SM_CMONITORS));
    int error = 0;
    for (int i = 0; i < 2; ++i) {
        DWORD ex = i ? WS_EX_TOOLWINDOW : 0;
        error |= ask(ex, "inside", 50, 50);
        error |= ask(ex, "left", x - 600, 60);
        error |= ask(ex, "edge", right - 1, 60);
        error |= ask(ex, "right", right + 80, 60);
        error |= ask(ex, "above", 60, y - 400);
        error |= ask(ex, "corner", right + 80, bottom + 80);
    }
    return error;
}
