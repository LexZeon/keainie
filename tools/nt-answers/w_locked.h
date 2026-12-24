/* SPDX-License-Identifier: MIT */
/* 窗口题：锁住不画、画的时候扣掉还要画的那块（文档「LockWindowUpdate」「ExcludeUpdateRgn」）。一个顶层窗口（没有 WS_CLIPCHILDREN）、
 * 里面两个子窗口、第一个里面还有一个；记哪个窗口收到哪些消息：n 是 WM_NCPAINT，e 是 WM_ERASEBKGND，p 是 WM_PAINT，s 是 WM_SYNCPAINT。
 * window.c 引进来。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND lk_top, lk_a, lk_b, lk_in;
static char lk_log[2000];
static int lk_used, lk_keep;

static const char *lk_who(HWND w) { return w == lk_top ? "t" : w == lk_a ? "a" : w == lk_b ? "b" : w == lk_in ? "i" : "?"; }

static LRESULT CALLBACK lk_proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    const char *k = m == WM_NCPAINT ? "n" : m == WM_ERASEBKGND ? "e" : m == WM_PAINT ? "p" : m == WM_SYNCPAINT ? "s" : NULL;
    if (k && lk_used < 1900) lk_used += sprintf(lk_log + lk_used, " %s%s", lk_who(w), k);
    if (m == WM_NCPAINT && lk_used < 1900 && a != 1) {
        RECT r = {0, 0, 0, 0};
        int kind = GetRgnBox((HRGN)a, &r), x;
        RECT win;
        GetWindowRect(w, &win);
        x = lk_used;
        lk_used = x + sprintf(lk_log + x, "(%d:%d,%d,%d,%d)", kind, (int)(r.left - win.left), (int)(r.top - win.top), (int)(r.right - win.left), (int)(r.bottom - win.top));
    }
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        if (lk_keep) {
            HDC dc = BeginPaint(w, &ps);
            (void)dc;
            lk_used += sprintf(lk_log + lk_used, "(%d:%d,%d,%d,%d)", ps.fErase, (int)ps.rcPaint.left, (int)ps.rcPaint.top, (int)ps.rcPaint.right, (int)ps.rcPaint.bottom);
        } else BeginPaint(w, &ps);
        EndPaint(w, &ps);
        return 0;
    }
    return DefWindowProcW(w, m, a, b);
}

static void lk_pump(void)
{
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}

static void lk_begin(void) { lk_used = 0; lk_log[0] = 0; }

static void probe_locked(void)
{
    static const WCHAR name[] = L"KeainieLocked";
    WNDCLASSW wc;
    RECT r;
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = lk_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = name;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    lk_top = CreateWindowExW(0, name, L"t", WS_OVERLAPPEDWINDOW, 100, 100, 340, 260, NULL, NULL, wc.hInstance, NULL);
    lk_a = CreateWindowExW(0, name, L"a", WS_CHILD | WS_VISIBLE | WS_BORDER, 10, 10, 100, 80, lk_top, NULL, wc.hInstance, NULL);
    lk_b = CreateWindowExW(0, name, L"b", WS_CHILD | WS_VISIBLE, 130, 10, 60, 40, lk_top, NULL, wc.hInstance, NULL);
    lk_in = CreateWindowExW(0, name, L"i", WS_CHILD | WS_VISIBLE | WS_BORDER, 10, 10, 40, 30, lk_a, NULL, wc.hInstance, NULL);
    ShowWindow(lk_top, SW_SHOWNOACTIVATE);
    lk_pump();
    /* 画的时候扣掉还要画的那块 */
    {
        HDC dc;
        int kind;
        lk_pump();
        lk_keep = 0;
        InvalidateRect(lk_top, &(RECT){200, 100, 260, 160}, FALSE);
        dc = GetDC(lk_top);
        SetLastError(0xdead);
        kind = ExcludeUpdateRgn(dc, lk_top);
        printf("Window/lk_exclude\tkind=%d,%lu", kind, GetLastError());
        kind = GetClipBox(dc, &r);
        printf(" box=%d:%ld,%ld,%ld,%ld in=%d,%d", kind, r.left, r.top, r.right, r.bottom, PtVisible(dc, 230, 130), PtVisible(dc, 190, 130));
        ReleaseDC(lk_top, dc);
        ValidateRect(lk_top, NULL);
        dc = GetDC(lk_top);
        kind = ExcludeUpdateRgn(dc, lk_top);
        printf(" none=%d", kind);
        SetLastError(0xdead);
        kind = ExcludeUpdateRgn(dc, (HWND)0x1234);
        printf(" bad=%d,%lu\n", kind, GetLastError());
        ReleaseDC(lk_top, dc);
    }

    /* 锁住不画：画在被锁的窗口上看不见，解开以后画过的地方要重画 */
    {
        HDC dc;
        HBRUSH br = CreateSolidBrush(RGB(10, 200, 30));
        lk_pump();
        lk_keep = 1;
        LockWindowUpdate(lk_top);
        dc = GetDC(lk_top);
        SetRect(&r, 200, 100, 240, 140);
        FillRect(dc, &r, br);
        printf("Window/lk_lock\tpx=%06lx box=%d", (unsigned long)GetPixel(dc, 210, 110), GetClipBox(dc, &r));
        ReleaseDC(lk_top, dc);
        dc = GetDCEx(lk_top, NULL, DCX_CACHE | DCX_LOCKWINDOWUPDATE);
        printf(" with=%d", GetClipBox(dc, &r));
        ReleaseDC(lk_top, dc);
        lk_begin();
        RedrawWindow(lk_top, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW);
        printf(" redraw:%s", lk_log);
        lk_begin();
        LockWindowUpdate(NULL);
        printf(" unlock:%s", lk_log);
        lk_begin();
        lk_pump();
        printf(" later:%s\n", lk_log);
        DeleteObject(br);
    }
    DestroyWindow(lk_top);
    lk_pump();
    UnregisterClassW(name, wc.hInstance);
}
