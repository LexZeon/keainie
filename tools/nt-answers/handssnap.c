// SPDX-License-Identifier: MIT
// 微软「Snap your windows」「WINDOWPLACEMENT」「WM_MOVING」「WM_VSCROLL」「SCROLLINFO」。
// 只在隔离桌面用 --interactive 手动操作。记录自己的窗口，不合成系统快捷键、不改贴靠设置。链接 user32。
#include <windows.h>
#include <stdio.h>
#include <string.h>

static unsigned seq;
static HWND bar;
static DWORD start;
static int scrolling;

static void rect(const RECT *r)
{
    printf("%ld,%ld,%ld,%ld", r->left, r->top, r->right, r->bottom);
}

static void look(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    RECT r = {0};
    WINDOWPLACEMENT p = {0};
    POINT pt = {0};
    p.length = sizeof p;
    if (!GetWindowRect(w, &r) || !GetWindowPlacement(w, &p)) return;
    printf("HandsSnap/%u\t%04x:%x show=%u flags=%x max=%d min=%d rect=", ++seq, m, (unsigned)wp,
           p.showCmd, p.flags, IsZoomed(w), IsIconic(w));
    rect(&r);
    printf(" normal=");
    rect(&p.rcNormalPosition);
    if (m == WM_MOVING || m == WM_SIZING) {
        printf(" asked=");
        rect((const RECT *)lp);
    }
    if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) {
        const WINDOWPOS *pos = (const WINDOWPOS *)lp;
        printf(" pos=%d,%d,%d,%d,%x", pos->x, pos->y, pos->cx, pos->cy, pos->flags);
    }
    if (GetCursorPos(&pt)) printf(" relative=%ld,%ld", pt.x-r.left, pt.y-r.top);
    puts("");
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    switch (m) {
    case WM_KEYDOWN:
        if (wp == VK_F2) ShowWindow(w, SW_MAXIMIZE);
        if (wp == VK_F3) ShowWindow(w, SW_RESTORE);
        if (wp == VK_ESCAPE) { DestroyWindow(w); return 0; }
        if (wp == VK_SPACE || wp == VK_F2 || wp == VK_F3) look(w, m, wp, lp);
        break;
    case WM_NCLBUTTONDOWN: case WM_NCLBUTTONDBLCLK: case WM_SYSCOMMAND:
    case WM_ENTERSIZEMOVE: case WM_EXITSIZEMOVE: case WM_MOVING: case WM_SIZING:
    case WM_WINDOWPOSCHANGING: case WM_WINDOWPOSCHANGED: case WM_MOVE: case WM_SIZE:
        look(w, m, wp, lp);
        break;
    case WM_VSCROLL:
        if (bar && (HWND)lp == bar) {
            SCROLLINFO si = {0};
            DWORD now = GetTickCount();
            if (!scrolling) start = now;
            scrolling = LOWORD(wp) != SB_ENDSCROLL;
            si.cbSize = sizeof si;
            si.fMask = SIF_ALL;
            if (!GetScrollInfo(bar, SB_CTL, &si)) return 0;
            printf("HandsBar/%u\tms=%lu code=%u high=%u pos=%d track=%d capture=%d\n",
                   ++seq, now-start, LOWORD(wp), HIWORD(wp), si.nPos, si.nTrackPos, GetCapture() == bar);
            if (LOWORD(wp) == SB_THUMBTRACK) SetScrollPos(bar, SB_CTL, si.nTrackPos, TRUE);
            return 0;
        }
        break;
    case WM_DESTROY: PostQuitMessage(0); return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

int main(int argc, char **argv)
{
    if (argc != 2 || strcmp(argv[1], "--interactive")) return 2;
    WNDCLASSW c = {0};
    MSG msg;
    MONITORINFO info = {0};
    setbuf(stdout, NULL);
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    c.lpfnWndProc = proc;
    c.lpszClassName = L"KeainieHandsSnap";
    c.hInstance = GetModuleHandleW(NULL);
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    c.hCursor = LoadCursorW(NULL, MAKEINTRESOURCEW(32512));
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowW(c.lpszClassName, L"HandsSnap", WS_OVERLAPPEDWINDOW, 100,100,540,380,
                           NULL,NULL,c.hInstance,NULL);
    if (!w) return 1;
    info.cbSize = sizeof info;
    if (!GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &info)) return 1;
    printf("HandsSnap/screen\tdpi=%u monitor=", GetDpiForWindow(w));
    rect(&info.rcMonitor);
    printf(" work=");
    rect(&info.rcWork);
    puts("");
    bar = CreateWindowW(L"SCROLLBAR", L"", WS_CHILD | WS_VISIBLE | SBS_VERT,
                        20,15,20,260,w,(HMENU)1,c.hInstance,NULL);
    if (!bar) return 1;
    SCROLLINFO si = {sizeof si, SIF_RANGE | SIF_PAGE | SIF_POS, 0, 200000, 20000, 80000, 0};
    SetScrollInfo(bar, SB_CTL, &si, TRUE);
    ShowWindow(w, SW_SHOWNORMAL);
    int result;
    while ((result = GetMessageW(&msg, NULL, 0, 0)) > 0) DispatchMessageW(&msg);
    puts("END");
    return result < 0;
}
