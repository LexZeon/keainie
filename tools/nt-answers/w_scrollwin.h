/* SPDX-License-Identifier: MIT
 * 滚一块画面的细处（v5-94；文档「ScrollWindowEx」「ScrollDC」「ScrollWindow」，w_more.h 的 mo_scroll* 问过大概）：不给裁剪矩形时画不画到
 * 外面去，盖着子窗口的怎么算，子窗口哪几个跟着挪，等着画的地方怎么挪，插入符跟不跟着走，看不见的窗口。
 * 客户区画成一格一格不同的颜色，滚完说每一格里是原来哪一格的。window.c 在 main 前包含这个文件，调 probe_scrollwin()。 */

#define SW_CELL 20
#define SW_COLS 10
#define SW_ROWS 7
static HWND sx_top, sx_kid, sx_kid2;
static int sx_on;
static char sx_log[300];

static LRESULT CALLBACK sx_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    size_t n = strlen(sx_log);
    if (sx_on && n + 40 < sizeof sx_log && m != WM_GETICON && m != WM_NCHITTEST && m != WM_SETCURSOR && m != WM_MOUSEMOVE && m < 0xC000)
        snprintf(sx_log + n, sizeof sx_log - n, " %s:%x", w == sx_top ? "t" : w == sx_kid ? "k" : "l", m);
    if (m == WM_ERASEBKGND) return 1;
    return DefWindowProcW(w, m, wp, lp);
}

static void sx_paint(void)
{
    HDC dc = GetDCEx(sx_top, NULL, DCX_CACHE);
    int x, y;
    for (y = 0; y < SW_ROWS; y++) for (x = 0; x < SW_COLS; x++) {
        RECT r = {x * SW_CELL, y * SW_CELL, x * SW_CELL + SW_CELL, y * SW_CELL + SW_CELL};
        HBRUSH b = CreateSolidBrush(RGB(x * 20 + 10, y * 30 + 10, 77));
        FillRect(dc, &r, b); DeleteObject(b);
    }
    ReleaseDC(sx_top, dc);
    if (IsWindowVisible(sx_kid)) { RECT r; HBRUSH b = CreateSolidBrush(RGB(255, 0, 255)); dc = GetDC(sx_kid); GetClientRect(sx_kid, &r); FillRect(dc, &r, b); DeleteObject(b); ReleaseDC(sx_kid, dc); ValidateRect(sx_kid, NULL); }
    if (IsWindowVisible(sx_kid2)) { RECT r; HBRUSH b = CreateSolidBrush(RGB(0, 255, 255)); dc = GetDC(sx_kid2); GetClientRect(sx_kid2, &r); FillRect(dc, &r, b); DeleteObject(b); ReleaseDC(sx_kid2, dc); ValidateRect(sx_kid2, NULL); }
    ValidateRect(sx_top, NULL);
}

/* 每一格中间那点是原来哪一格的（列、行各一个字）；没变的写 -- */
static void sx_shot(void)
{
    HDC dc = GetDCEx(sx_top, NULL, DCX_CACHE);
    int x, y;
    for (y = 0; y < SW_ROWS; y++) {
        putchar(y ? '/' : ' ');
        for (x = 0; x < SW_COLS; x++) {
            COLORREF c = GetPixel(dc, x * SW_CELL + 10, y * SW_CELL + 10);
            int fx = (GetRValue(c) - 10) / 20, fy = (GetGValue(c) - 10) / 30;
            if (GetBValue(c) != 77) printf(c == RGB(255, 0, 255) ? "k" : c == RGB(0, 255, 255) ? "l" : "?");
            else if (fx == x && fy == y) printf("-");
            else printf("%d%d", fx, fy);
        }
    }
    ReleaseDC(sx_top, dc);
}

static void sx_rgn(const char *name, HRGN g)
{
    struct { RGNDATAHEADER h; RECT r[24]; } d;
    DWORD i;
    printf(" %s=", name);
    if (!GetRegionData(g, sizeof d, (RGNDATA *)&d)) { printf("?"); return; }
    if (!d.h.nCount) printf("-");
    for (i = 0; i < d.h.nCount; i++) printf("%s%ld,%ld,%ld,%ld", i ? ";" : "", (long)d.r[i].left, (long)d.r[i].top, (long)d.r[i].right, (long)d.r[i].bottom);
}

static void sx_do(const char *name, int dx, int dy, const RECT *part, const RECT *clip, UINT flags)
{
    HRGN g = CreateRectRgn(0, 0, 0, 0), u = CreateRectRgn(0, 0, 0, 0);
    int a;
    sx_log[0] = 0; sx_on = 1;
    a = ScrollWindowEx(sx_top, dx, dy, part, clip, g, NULL, flags);
    sx_on = 0;
    printf("Window/sx_%s\t%d", name, a);
    sx_rgn("rgn", g);
    a = GetUpdateRgn(sx_top, u, FALSE);
    printf(" upd=%d", a);
    sx_rgn("", u);
    if (IsWindowVisible(sx_kid)) { RECT r; a = GetUpdateRgn(sx_kid, u, FALSE); printf(" kid=%d", a); sx_rgn("", u); GetWindowRect(sx_kid, &r); MapWindowPoints(NULL, sx_top, (POINT *)&r, 2); printf(" at=%ld,%ld", (long)r.left, (long)r.top); }
    if (IsWindowVisible(sx_kid2)) { RECT r; a = GetUpdateRgn(sx_kid2, u, FALSE); printf(" kid2=%d", a); sx_rgn("", u); GetWindowRect(sx_kid2, &r); MapWindowPoints(NULL, sx_top, (POINT *)&r, 2); printf(" at=%ld,%ld", (long)r.left, (long)r.top); }
    sx_shot();
    printf(" msgs:%s\n", sx_log[0] ? sx_log : " -");
    DeleteObject(g); DeleteObject(u);
}

static void sx_fresh(void)
{
    SetWindowPos(sx_kid, NULL, 60, 40, 40, 40, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS);
    SetWindowPos(sx_kid2, NULL, 140, 60, 40, 40, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS);
    sx_paint();
}

static void probe_scrollwin(void)
{
    WNDCLASSEXW wc;
    HINSTANCE inst = GetModuleHandleW(NULL);
    RECT part = {40, 20, 120, 100}, clip = {60, 40, 140, 120}, away = {140, 0, 200, 40}, inv = {60, 40, 80, 60}, out = {160, 100, 180, 120}, edge = {100, 80, 140, 110}, r;
    POINT p;
    MSG m;

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = sx_proc; wc.hInstance = inst; wc.lpszClassName = L"KeainieScrollWin"; wc.hbrBackground = GetStockObject(WHITE_BRUSH);
    RegisterClassExW(&wc);
    sx_top = CreateWindowExW(0, wc.lpszClassName, L"", WS_POPUP, 300, 200, SW_COLS * SW_CELL, SW_ROWS * SW_CELL, NULL, NULL, inst, NULL);
    sx_kid = CreateWindowExW(0, wc.lpszClassName, L"", WS_CHILD, 60, 40, 40, 40, sx_top, NULL, inst, NULL);
    sx_kid2 = CreateWindowExW(0, wc.lpszClassName, L"", WS_CHILD, 140, 60, 40, 40, sx_top, NULL, inst, NULL);
    ShowWindow(sx_top, SW_SHOW);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);

    /* 不给裁剪的：画不画到那块外面去 */
    sx_fresh(); sx_do("noclip", 40, 20, &part, NULL, SW_INVALIDATE);
    sx_fresh(); sx_do("noclip_back", -40, -20, &part, NULL, SW_INVALIDATE);
    sx_fresh(); sx_do("noclip_far", 100, 0, &part, NULL, SW_INVALIDATE);
    sx_fresh(); sx_do("clip", 40, 20, &part, &clip, SW_INVALIDATE);
    sx_fresh(); sx_do("clip_away", 40, 20, &part, &away, SW_INVALIDATE);
    sx_fresh(); sx_do("clip_only", 0, 20, NULL, &clip, SW_INVALIDATE);
    sx_fresh(); sx_do("all", 0, -20, NULL, NULL, SW_INVALIDATE);
    sx_fresh(); sx_do("all_far", 0, 500, NULL, NULL, SW_INVALIDATE);
    SetRect(&r, -40, -40, 400, 60);
    sx_fresh(); sx_do("big", 20, 0, &r, NULL, SW_INVALIDATE);
    SetRect(&r, 80, 80, 40, 40);
    sx_fresh(); sx_do("inside_out", 20, 0, &r, NULL, SW_INVALIDATE);
    sx_fresh(); sx_do("nothing", 0, 0, NULL, NULL, SW_INVALIDATE);
    sx_fresh(); sx_do("noflag", 40, 20, &part, NULL, 0);
    /* 等着画的地方 */
    sx_fresh(); InvalidateRect(sx_top, &inv, FALSE); sx_do("pending", 40, 0, &part, NULL, SW_INVALIDATE);
    sx_fresh(); InvalidateRect(sx_top, &inv, FALSE); sx_do("pending_noflag", 40, 0, &part, NULL, 0);
    sx_fresh(); InvalidateRect(sx_top, &out, FALSE); sx_do("pending_out", 40, 0, &part, NULL, SW_INVALIDATE);
    sx_fresh(); InvalidateRect(sx_top, &edge, FALSE); sx_do("pending_edge", 0, 20, &part, NULL, SW_INVALIDATE);
    sx_fresh(); InvalidateRect(sx_top, &inv, FALSE); sx_do("pending_clip", 40, 20, &part, &clip, SW_INVALIDATE);
    sx_fresh(); InvalidateRect(sx_top, NULL, FALSE); sx_do("pending_all", 0, 20, NULL, NULL, SW_INVALIDATE);
    sx_fresh(); sx_do("erase", 40, 0, &part, NULL, SW_INVALIDATE | SW_ERASE);
    sx_fresh(); sx_do("erase_alone", 40, 0, &part, NULL, SW_ERASE);

    /* 有子窗口 */
    ShowWindow(sx_kid, SW_SHOWNA); ShowWindow(sx_kid2, SW_SHOWNA);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    sx_fresh(); sx_do("kid", 0, 20, NULL, NULL, SW_INVALIDATE);
    SetWindowLongW(sx_top, GWL_STYLE, GetWindowLongW(sx_top, GWL_STYLE) | WS_CLIPCHILDREN);
    sx_fresh(); sx_do("kid_clipped", 0, 20, NULL, NULL, SW_INVALIDATE);
    sx_fresh(); sx_do("kid_clipped_part", 20, 0, &part, NULL, SW_INVALIDATE);
    sx_fresh(); sx_do("kids", 0, 20, NULL, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sx_fresh(); InvalidateRect(sx_kid, NULL, FALSE); sx_do("kids_pending", 0, 20, NULL, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sx_fresh(); sx_do("kids_part", 0, 20, &part, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    SetRect(&r, 0, 0, 200, 60);
    sx_fresh(); sx_do("kids_cut", 0, 20, &r, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    SetRect(&r, 0, 0, 200, 61);
    sx_fresh(); sx_do("kids_touch", 0, 20, &r, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sx_fresh(); sx_do("kids_clip", 0, 20, NULL, &clip, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sx_fresh(); sx_do("kids_noflag", 0, 20, NULL, NULL, SW_SCROLLCHILDREN);
    SetWindowLongW(sx_top, GWL_STYLE, GetWindowLongW(sx_top, GWL_STYLE) & ~WS_CLIPCHILDREN);
    sx_fresh(); sx_do("kids_plain", 0, 20, NULL, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    ShowWindow(sx_kid2, SW_HIDE);
    sx_fresh(); sx_do("kids_hidden", 0, 20, NULL, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    GetWindowRect(sx_kid2, &r); MapWindowPoints(NULL, sx_top, (POINT *)&r, 2);
    printf("Window/sx_hidden_kid\t%ld,%ld\n", (long)r.left, (long)r.top);
    ShowWindow(sx_kid, SW_HIDE);

    /* 插入符 */
    CreateCaret(sx_top, NULL, 2, 10); SetCaretPos(50, 30); ShowCaret(sx_top);
    sx_fresh(); ScrollWindowEx(sx_top, 0, 20, &part, NULL, NULL, NULL, SW_INVALIDATE); GetCaretPos(&p); printf("Window/sx_caret\tin=%ld,%ld", (long)p.x, (long)p.y);
    SetCaretPos(10, 30); sx_fresh(); ScrollWindowEx(sx_top, 0, 20, &part, NULL, NULL, NULL, SW_INVALIDATE); GetCaretPos(&p); printf(" out=%ld,%ld", (long)p.x, (long)p.y);
    SetCaretPos(50, 30); sx_fresh(); ScrollWindowEx(sx_top, 0, 20, NULL, NULL, NULL, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN); GetCaretPos(&p); printf(" all=%ld,%ld", (long)p.x, (long)p.y);
    SetCaretPos(50, 30); sx_fresh(); ScrollWindowEx(sx_top, 0, 20, &part, &away, NULL, NULL, SW_INVALIDATE); GetCaretPos(&p); printf(" away=%ld,%ld\n", (long)p.x, (long)p.y);
    DestroyCaret();
    /* 看不见的 */
    ShowWindow(sx_top, SW_HIDE);
    { HRGN g = CreateRectRgn(1, 2, 3, 4); int a = ScrollWindowEx(sx_top, 0, 20, NULL, NULL, g, &r, SW_INVALIDATE); printf("Window/sx_hidden\t%d", a); sx_rgn("rgn", g); printf(" rect=%ld,%ld,%ld,%ld\n", (long)r.left, (long)r.top, (long)r.right, (long)r.bottom); DeleteObject(g); }
    DestroyWindow(sx_top);
    UnregisterClassW(L"KeainieScrollWin", inst);
}
