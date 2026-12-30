/* SPDX-License-Identifier: MIT
 * 坐标、大小给到 32 位的边上时，窗口、客户区、换算、裁剪区、滚动条各怎么答。
 * 据微软 CreateWindowEx、MoveWindow、SetWindowPlacement、MapWindowPoints、OffsetRgn、ScrollWindowEx 等的说明，没写的问真机。
 * 只用自己建的窗口，都不显示。链接 -lgdi32 -luser32。 */
#include <windows.h>
#include <limits.h>
#include <stdio.h>

static const int E[] = {INT_MIN, INT_MIN + 1, -32769, -1, 32768, 0x7fffffe, 0x8000000, INT_MAX - 1, INT_MAX};
#define N ((int)ARRAYSIZE(E))
static int edit;
static RECT given;

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_GETMINMAXINFO) { /* 默认的看屏幕多大 */
        ((MINMAXINFO *)lp)->ptMaxTrackSize = (POINT){1300, 900};
        return 0;
    }
    if (msg == WM_NCCALCSIZE && edit) {
        *(RECT *)lp = given;
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static HWND make(DWORD style, DWORD ex, int x, int y, int cx, int cy, HWND parent)
{
    return CreateWindowExW(ex, L"FarPos", L"", style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
}

static void put(const char *name, const RECT *r)
{
    printf(" %s=%ld,%ld,%ld,%ld", name, r->left, r->top, r->right, r->bottom);
}

static void told(HWND w)
{
    RECT r = {9, 9, 9, 9}, c = {9, 9, 9, 9};
    POINT p = {0, 0};
    GetWindowRect(w, &r);
    GetClientRect(w, &c);
    ClientToScreen(w, &p);
    put("w", &r);
    put("c", &c);
    printf(" o=%ld,%ld\n", p.x, p.y);
}

static void windows(void)
{
    static const struct { const char *name; DWORD style, ex; } K[] = {
        {"popup", WS_POPUP, 0},
        {"edge", WS_POPUP | WS_BORDER | WS_VSCROLL | WS_HSCROLL, WS_EX_CLIENTEDGE},
        {"over", WS_OVERLAPPEDWINDOW, 0},
        {"child", WS_CHILD, 0},
        {"childedge", WS_CHILD | WS_BORDER | WS_VSCROLL, WS_EX_CLIENTEDGE},
    };
    HWND top = make(WS_POPUP, 0, 100, 60, 400, 300, NULL);
    for (int k = 0; k < (int)ARRAYSIZE(K); ++k)
        for (int i = 0; i < N; ++i) {
            HWND parent = K[k].style & WS_CHILD ? top : NULL, w;
            /* 重叠窗口的 CW_USEDEFAULT、0x8000 摆在哪看前面开过几扇，不问 */
            if (K[k].style != WS_OVERLAPPEDWINDOW || (i != 0 && i != 4)) {
                w = make(K[k].style, K[k].ex, E[i], 40, 200, 100, parent);
                printf("make_%s_x%d\t%d", K[k].name, i, !!w);
                if (w) told(w); else printf(" %lu\n", GetLastError());
                if (w) DestroyWindow(w);
                w = make(K[k].style, K[k].ex, 30, 40, E[i], E[N - 1 - i], parent);
                printf("make_%s_s%d\t%d", K[k].name, i, !!w);
                if (w) told(w); else printf(" %lu\n", GetLastError());
                if (w) DestroyWindow(w);
            }
            w = make(K[k].style, K[k].ex, 30, 40, 200, 100, parent);
            printf("move_%s_x%d\t%d", K[k].name, i, MoveWindow(w, E[i], 50, 210, 110, FALSE));
            told(w);
            printf("move_%s_s%d\t%d", K[k].name, i, SetWindowPos(w, NULL, 0, 0, E[i], E[N - 1 - i], SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE));
            told(w);
            WINDOWPLACEMENT p = {sizeof p};
            GetWindowPlacement(w, &p);
            SetRect(&p.rcNormalPosition, E[i], 20, 300, E[N - 1 - i]);
            p.showCmd = SW_HIDE;
            printf("place_%s_%d\t%d", K[k].name, i, SetWindowPlacement(w, &p));
            GetWindowPlacement(w, &p);
            put("n", &p.rcNormalPosition);
            told(w);
            DestroyWindow(w);
        }
    /* 父窗口自己就在边上 */
    HWND far_top = make(WS_POPUP, 0, 0, 0, 400, 300, NULL);
    for (int i = 0; i < N; ++i) {
        SetWindowPos(far_top, NULL, E[i], E[i], 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        HWND w = make(WS_CHILD, 0, E[i], E[N - 1 - i], 50, 40, far_top);
        printf("nest_%d\t%d", i, !!w);
        told(w);
        SetWindowPos(far_top, NULL, 10, 10, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        printf("nestback_%d\t", i);
        told(w);
        DestroyWindow(w);
    }
    DestroyWindow(far_top);
    for (int i = 0; i < N; ++i) {
        HWND w = make(WS_POPUP, 0, 30, 40, 200, 100, NULL);
        SetRect(&given, E[i], E[N - 1 - i], E[N - 1 - i], E[i]);
        edit = 1;
        SetWindowPos(w, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        printf("calc_%d\t", i);
        told(w);
        edit = 0;
        DestroyWindow(w);
    }
    DestroyWindow(top);
}

static void points(void)
{
    HWND a = make(WS_POPUP, 0, 100, 60, 400, 300, NULL), b = make(WS_POPUP, 0, -70, -50, 40, 30, NULL);
    for (int i = 0; i < N; ++i) {
        POINT p = {E[i], E[N - 1 - i]}, q = p, s = p;
        BOOL x = ClientToScreen(a, &p), y = ScreenToClient(a, &q);
        printf("point_%d\t%d %ld,%ld %d %ld,%ld", i, x, p.x, p.y, y, q.x, q.y);
        q = s;
        int m = MapWindowPoints(a, b, &q, 1);
        printf(" map %08x %ld,%ld", m, q.x, q.y);
        q = s;
        m = MapWindowPoints(b, a, &q, 1);
        printf(" %08x %ld,%ld\n", m, q.x, q.y);
        RECT r = {E[i], 5, 50, E[N - 1 - i]};
        AdjustWindowRectEx(&r, WS_OVERLAPPEDWINDOW, FALSE, WS_EX_CLIENTEDGE);
        printf("adjust_%d\t", i);
        put("r", &r);
        printf("\nfind_%d\t child=%d from=%d monitor=%d,%d\n", i, ChildWindowFromPointEx(a, s, 0) == a,
               WindowFromPoint(s) != NULL, MonitorFromPoint(s, MONITOR_DEFAULTTONULL) != NULL,
               MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) != NULL);
        for (int j = 0; j < 2; ++j) {
            RECT u = {E[i], 3, j ? 50 : E[N - 1 - i], 40}, g = {9, 9, 9, 9};
            ShowWindow(a, SW_SHOWNA);
            ValidateRect(a, NULL);
            BOOL did = InvalidateRect(a, &u, FALSE);
            BOOL got = GetUpdateRect(a, &g, FALSE);
            printf("dirty_%d_%d\t%d %d", i, j, did, got);
            put("u", &g);
            ValidateRect(a, NULL);
            SetRect(&g, 9, 9, 9, 9);
            int kind = ScrollWindowEx(a, j ? E[i] : 0, j ? 0 : E[i], NULL, NULL, NULL, &g, SW_INVALIDATE);
            printf(" scroll %d", kind);
            put("u", &g);
            printf("\n");
        }
        ShowWindow(a, SW_HIDE);
    }
    DestroyWindow(a);
    DestroyWindow(b);
}

static void region(const char *name, int i, int kind, HRGN h)
{
    RECT r = {9, 9, 9, 9};
    int box = h ? GetRgnBox(h, &r) : -1;
    printf("%s_%d\t%d %d", name, i, kind, box);
    put("r", &r);
    printf("\n");
}

static void regions(void)
{
    for (int i = 0; i < N; ++i) {
        SetLastError(0);
        HRGN h = CreateRectRgn(E[i], 1, E[N - 1 - i], 9);
        region("rgn_make", i, (int)GetLastError(), h);
        if (h) DeleteObject(h);
        h = CreateRectRgn(-20, -10, 30, 40);
        region("rgn_offset", i, OffsetRgn(h, E[i], 0), h);
        SetRectRgn(h, -20, -10, 30, 40);
        region("rgn_offset2", i, OffsetRgn(h, E[i], E[N - 1 - i]), h);
        SetRectRgn(h, E[i], 5, 7, E[N - 1 - i]);
        region("rgn_set", i, 0, h);
        SetRectRgn(h, -20, -10, 30, 40);
        HRGN o = CreateRectRgn(E[i], 0, 5, 5);
        if (o) {
            region("rgn_or", i, CombineRgn(h, h, o, RGN_OR), h);
            printf("rgn_in_%d\t%d\n", i, PtInRegion(o, E[i], 1));
            DeleteObject(o);
        }
        DeleteObject(h);
        HDC dc = CreateCompatibleDC(NULL);
        HBITMAP bits = CreateBitmap(50, 40, 1, 1, NULL);
        SelectObject(dc, bits);
        RECT r = {9, 9, 9, 9};
        int kind = IntersectClipRect(dc, E[i], 2, 20, E[N - 1 - i]);
        int box = GetClipBox(dc, &r);
        printf("clip_%d\t%d %d", i, kind, box);
        put("r", &r);
        SelectClipRgn(dc, NULL);
        kind = ExcludeClipRect(dc, E[i], 2, 20, 30);
        box = GetClipBox(dc, &r);
        printf(" out %d %d", kind, box);
        put("r", &r);
        h = CreateRectRgn(3, 4, 30, 30);
        SelectClipRgn(dc, h);
        DeleteObject(h);
        kind = OffsetClipRgn(dc, E[i], 0);
        box = GetClipBox(dc, &r);
        printf(" by %d %d", kind, box);
        put("r", &r);
        SelectClipRgn(dc, NULL);
        POINT was;
        SetViewportOrgEx(dc, E[i], 0, &was);
        box = GetClipBox(dc, &r);
        POINT p = {7, 7}, q = {7, 7};
        BOOL x = LPtoDP(dc, &p, 1), y = DPtoLP(dc, &q, 1);
        printf(" org %d", box);
        put("r", &r);
        printf(" %d %ld,%ld %d %ld,%ld\n", x, p.x, p.y, y, q.x, q.y);
        DeleteDC(dc);
        DeleteObject(bits);
    }
}

static void bars(void)
{
    HWND w = make(WS_POPUP | WS_VSCROLL, 0, 20, 30, 200, 200, NULL);
    for (int i = 0; i < N; ++i)
        for (int j = 0; j < N; ++j) {
            SCROLLINFO s = {sizeof s, SIF_ALL, E[i], E[N - 1 - i], (UINT)E[j], E[j], 0}, g = {sizeof g, SIF_ALL};
            int now = SetScrollInfo(w, SB_VERT, &s, FALSE);
            BOOL ok = GetScrollInfo(w, SB_VERT, &g);
            SCROLLBARINFO b = {sizeof b};
            BOOL info = GetScrollBarInfo(w, OBJID_VSCROLL, &b);
            printf("bar_%d_%d\t%d %d %d..%d %u %d %d thumb %d %d,%d\n", i, j, now, ok, g.nMin, g.nMax, g.nPage, g.nPos,
                   g.nTrackPos, info, b.xyThumbTop, b.xyThumbBottom);
        }
    DestroyWindow(w);
}

int main(void)
{
    WNDCLASSW wc = {0};
    if (!SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 1;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"FarPos";
    wc.lpfnWndProc = proc;
    if (!RegisterClassW(&wc)) return 1;
    windows();
    points();
    SetLastError(0);
    regions();
    bars();
    return 0;
}
