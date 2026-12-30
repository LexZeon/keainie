// SPDX-License-Identifier: MIT
/* Shape/mirror 和 edit/comboitem 未分开问的客户区坐标。只建本进程的窗口，
   不移动鼠标。请在一次性桌面用 100% 缩放，分别编 32、64 位。 */
#include <windows.h>
#include <stdio.h>

static HWND watched;

static LRESULT CALLBACK observe(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (w == watched && m == WM_WINDOWPOSCHANGED) {
        const WINDOWPOS *p = (const WINDOWPOS *)b;
        printf(" pos=%d,%d,%d,%d/%x", p->x, p->y, p->cx, p->cy, p->flags);
    }
    if (w == watched && m == WM_MOVE)
        printf(" move=%d,%d", (short)LOWORD(b), (short)HIWORD(b));
    return DefWindowProcW(w, m, a, b);
}

static void points(const char *name, HWND from, HWND to)
{
    for (UINT n = 1; n <= 3; ++n) {
        POINT p[] = {{3, 2}, {180, 9}, {-5, -6}};
        int delta = MapWindowPoints(from, to, p, n);
        printf("%s %u delta=%d,%d", name, n, (short)LOWORD(delta), (short)HIWORD(delta));
        for (UINT i = 0; i < n; ++i) printf(" %ld,%ld", p[i].x, p[i].y);
        puts("");
    }
}

static void report(HWND p, HWND c)
{
    RECT r;
    POINT z = {0, 0}, s = {549, 105};
    WINDOWPLACEMENT wp = {0};
    wp.length = sizeof wp;
    GetWindowRect(c, &r);
    GetWindowPlacement(c, &wp);
    ClientToScreen(c, &z);
    ScreenToClient(p, &s);
    printf(" child=%ld,%ld..%ld,%ld style=%lx zero=%ld,%ld back=%ld,%ld normal=%ld..%ld hits=",
           r.left, r.top, r.right, r.bottom, (unsigned long)GetWindowLongW(c, GWL_EXSTYLE),
           z.x, z.y, s.x, s.y, wp.rcNormalPosition.left, wp.rcNormalPosition.right);
    const int x[] = {0, 2, 3, 4, 179, 180, 181, 199};
    for (unsigned i = 0; i < sizeof x / sizeof x[0]; ++i) {
        POINT pt = {x[i], 6};
        HWND h = ChildWindowFromPoint(p, pt);
        putchar(h == c ? 'c' : h == p ? 'p' : h ? '?' : '-');
    }
    puts("");
}

static void layout(HWND w)
{
    HDC dc = GetDC(w), whole = GetWindowDC(w);
    POINT pt = {0, 0};
    RECT r = {0};
    LPtoDP(dc, &pt, 1);
    GetClipBox(dc, &r);
    printf("dc=%lx/%lx pixel=%ld,%ld clip=%ld,%ld..%ld,%ld\n",
           GetLayout(dc), GetLayout(whole), pt.x, pt.y, r.left, r.top, r.right, r.bottom);
    ReleaseDC(w, whole);
    ReleaseDC(w, dc);
}

int main(void)
{
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = observe;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"MirrorClient";
    if (!RegisterClassW(&wc)) return 1;
    const UINT keep = SWP_NOZORDER | SWP_NOACTIVATE;
    for (int i = 0; i < 2; ++i) {
        DWORD ex = WS_EX_LAYOUTRTL | (i ? WS_EX_NOINHERITLAYOUT : 0);
        HWND p = CreateWindowExW(ex, wc.lpszClassName, L"", WS_POPUP | WS_VISIBLE,
                                 350, 100, 200, 100, NULL, NULL, wc.hInstance, NULL);
        HWND q = CreateWindowExW(WS_EX_LAYOUTRTL, wc.lpszClassName, L"", WS_POPUP,
                                 100, 80, 200, 100, NULL, NULL, wc.hInstance, NULL);
        HWND c = CreateWindowW(wc.lpszClassName, L"", WS_CHILD | WS_VISIBLE,
                               3, 3, 177, 18, p, NULL, wc.hInstance, NULL);
        if (!p || !q || !c) return 2;
        printf("parent=%lx", ex);
        report(p, c);
        points("out", p, NULL);
        points("in", NULL, p);
        points("both", p, q);
        watched = c;
        printf("move");
        SetWindowPos(c, NULL, 7, 4, 60, 12, keep);
        report(p, c);
        printf("size");
        SetWindowPos(c, NULL, 0, 0, 40, 12, keep | SWP_NOMOVE);
        report(p, c);
        printf("grow");
        SetWindowPos(p, NULL, 0, 0, 240, 100, keep | SWP_NOMOVE);
        report(p, c);
        watched = NULL;
        DestroyWindow(c);
        layout(p);
        HRGN r = CreateRectRgn(0, 0, 60, 80);
        if (!SetWindowRgn(p, r, TRUE)) { DeleteObject(r); return 3; }
        layout(p);
        DestroyWindow(p);
        DestroyWindow(q);
    }
    return 0;
}
