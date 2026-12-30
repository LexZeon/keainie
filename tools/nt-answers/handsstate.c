// SPDX-License-Identifier: MIT
// 微软「ShowWindow」「WM_NCCALCSIZE」「EnableScrollBar」。真机 state_normal_11 和
// zm_forcemin 取样时刻不同。比较同线程立刻、取消息以后，分清旁边有无第二扇窗的影响。
// 另记带框子窗口重新算客户区的实参、禁用两端的原始 BOOL。链接 user32。
#include <windows.h>
#include <stdio.h>

static HWND main_window, other, child;
static int watching;
static void pump(void)
{
    MSG msg;
    DWORD start = GetTickCount();
    while (GetTickCount()-start < 100) {
        if (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        else Sleep(5);
    }
}

static void state(const char *when)
{
    HWND active = GetActiveWindow();
    printf(" %s=%d,%d,%d,%c,%d", when, IsWindowVisible(main_window), IsIconic(main_window),
           IsZoomed(main_window), !active ? '-' : active == main_window ? 'm' : active == other ? 'o' : '?',
           GetFocus() == main_window);
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (watching && (w == main_window || w == child)) {
        if (m == WM_NCCALCSIZE && wp) {
            NCCALCSIZE_PARAMS *p = (NCCALCSIZE_PARAMS *)lp;
            RECT r = p->rgrc[0];
            printf(" calc(%ld,%ld,%ld,%ld,%x)", r.left, r.top, r.right, r.bottom,
                   p->lppos ? p->lppos->flags : 0);
        } else if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) {
            printf(" %x(%x)", m, ((WINDOWPOS *)lp)->flags);
        } else if (m == WM_SIZE || m == WM_ACTIVATE || m == WM_SHOWWINDOW || m == WM_KILLFOCUS) {
            printf(" %x", m);
        }
    }
    return DefWindowProcW(w, m, wp, lp);
}

static HWND make(HWND parent, DWORD style)
{
    return CreateWindowW(L"KeainieHandsState", L"", style | WS_VISIBLE, 60,60,320,220,
                         parent,NULL,GetModuleHandleW(NULL),NULL);
}

int main(void)
{
    WNDCLASSW c = {0};
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"KeainieHandsState";
    c.lpfnWndProc = proc;
    if (!RegisterClassW(&c)) return 1;
    for (int i = 0; i < 8; ++i) {
        if (i == 4 && !(other = make(NULL, WS_OVERLAPPEDWINDOW))) return 2;
        main_window = make(NULL, WS_OVERLAPPEDWINDOW);
        if (!main_window) return 3;
        if (i & 1) ShowWindow(main_window, SW_MAXIMIZE);
        pump();
        printf("HandsState/%d\t", i);
        state("before");
        watching = 1;
        int ret = ShowWindow(main_window, i & 2 ? SW_MINIMIZE : SW_FORCEMINIMIZE);
        printf(" ret=%d", ret);
        state("now");
        pump();
        state("later");
        watching = 0;
        puts("");
        DestroyWindow(main_window);
    }
    main_window = NULL;
    for (int i = 0; i < 4; ++i) {
        child = make(other, WS_CHILD | (i & 1 ? WS_CAPTION : 0) | (i & 2 ? WS_THICKFRAME : 0));
        if (!child) return 4;
        printf("HandsState/child%d\t", i);
        watching = 1;
        ShowWindow(child, SW_MAXIMIZE);
        printf(" restore");
        ShowWindow(child, SW_RESTORE);
        printf(" min");
        ShowWindow(child, SW_SHOWMINIMIZED);
        watching = 0;
        puts("");
        DestroyWindow(child);
    }
    HWND bar = CreateWindowW(L"SCROLLBAR", L"", WS_CHILD | WS_VISIBLE, 0,0,160,17,other,NULL,c.hInstance,NULL);
    if (!bar) return 5;
    UINT steps[] = {ESB_DISABLE_BOTH, ESB_DISABLE_BOTH, ESB_ENABLE_BOTH, ESB_DISABLE_LEFT, ESB_DISABLE_BOTH, ESB_ENABLE_BOTH};
    for (unsigned i = 0; i < sizeof steps / sizeof steps[0]; ++i) {
        int ret = EnableScrollBar(bar, SB_CTL, steps[i]);
        printf("HandsState/arrows%u\t%u ret=%d enabled=%d\n", i, steps[i], ret, IsWindowEnabled(bar));
    }
    DestroyWindow(other);
    puts("END");
    return 0;
}
