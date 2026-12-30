// SPDX-License-Identifier: MIT
// 据 ShowWindow、WM_NCCALCSIZE、EnableScrollBar。顶层强制最小化另见 forcemin，
// 这里只问子窗的四种边框和滚动条的六次状态变化。
#define main all_states
#include "../handsstate.c"
#undef main

int main(void)
{
    WNDCLASSW c = {0};
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"KeainieHandsState";
    c.lpfnWndProc = proc;
    if (!RegisterClassW(&c)) return 1;
    other = make(NULL, WS_OVERLAPPEDWINDOW);
    if (!other) return 2;
    for (int i = 0; i < 4; ++i) {
        child = make(other, WS_CHILD | (i & 1 ? WS_CAPTION : 0) | (i & 2 ? WS_THICKFRAME : 0));
        if (!child) return 3;
        printf("Frame/%d max", i);
        watching = 1;
        ShowWindow(child, SW_MAXIMIZE);
        printf(" restore");
        ShowWindow(child, SW_RESTORE);
        printf(" min");
        ShowWindow(child, SW_SHOWMINIMIZED);
        watching = 0;
        puts("");
        DestroyWindow(child);
        child = NULL;
    }
    HWND bar = CreateWindowW(L"SCROLLBAR", L"", WS_CHILD | WS_VISIBLE, 0,0,160,17,other,NULL,c.hInstance,NULL);
    if (!bar) return 4;
    const UINT steps[] = {ESB_DISABLE_BOTH, ESB_DISABLE_BOTH, ESB_ENABLE_BOTH,
                          ESB_DISABLE_LEFT, ESB_DISABLE_BOTH, ESB_ENABLE_BOTH};
    for (unsigned i = 0; i < sizeof steps / sizeof *steps; ++i) {
        int ret = EnableScrollBar(bar, SB_CTL, steps[i]);
        printf("Arrows/%u flags=%u ret=%d enabled=%d\n", i, steps[i], ret, IsWindowEnabled(bar));
    }
    DestroyWindow(other);
    return 0;
}
