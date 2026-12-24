/* SPDX-License-Identifier: MIT
 * 滚一块画面的细处（v5-94；文档「ScrollWindowEx」「ScrollDC」「ScrollWindow」，w_more.h 的 mo_scroll* 问过大概）：不给裁剪矩形时画不画到
 * 外面去，盖着子窗口的怎么算，子窗口哪几个跟着挪，等着画的地方怎么挪，插入符跟不跟着走，看不见的窗口。
 * 客户区画成一格一格不同的颜色，滚完说每一格里是原来哪一格的。window.c 在 main 前包含这个文件，调 probe_scrollwin()、probe_scrollkids()。 */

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

/* ---- 滚进来的子窗口、插入符挪不挪、画面不够大的（v5-95；文档「ScrollWindowEx」的备注：父窗口有 WS_CLIPCHILDREN 时露出来的
 * 「including any areas in child windows that need updating」，插入符「if the SW_SCROLLCHILDREN flag is set and the caret rectangle
 * intersects the scroll rectangle」才挪）。sk_kid 在外面等着滚进来，sk_in 是它里头的，sk_edge 带边框，都先画好、清干净。 */
static HWND sk_in, sk_edge;

static LRESULT CALLBACK sk_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    size_t n = strlen(sx_log);
    if (sx_on && n + 40 < sizeof sx_log && (m == WM_PAINT || m == WM_NCPAINT || m == WM_ERASEBKGND || m == WM_MOVE || m == WM_SYNCPAINT))
        snprintf(sx_log + n, sizeof sx_log - n, " %s:%x%s", w == sx_top ? "t" : w == sx_kid ? "k" : w == sk_in ? "i" : w == sk_edge ? "e" : "?", m, m != WM_NCPAINT ? "" : wp == 1 ? "all" : "rgn");
    if (m == WM_ERASEBKGND) return 1;
    return DefWindowProcW(w, m, wp, lp);
}

static void sk_upd(const char *name, HWND w)
{
    HRGN u = CreateRectRgn(0, 0, 0, 0);
    RECT r;
    int a;
    if (!IsWindowVisible(w)) return;
    a = GetUpdateRgn(w, u, FALSE);
    printf(" %s=%d,%d", name, a, GetUpdateRect(w, NULL, FALSE));
    sx_rgn("", u);
    if (w != sx_top) { GetWindowRect(w, &r); MapWindowPoints(NULL, sx_top, (POINT *)&r, 2); printf(" at=%ld,%ld", (long)r.left, (long)r.top); }
    DeleteObject(u);
}

static void sk_pump(void)
{
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}

/* 子窗口摆在 (60, y)、带边框的摆在 (140, y)，都画过、没有要画的 */
static void sk_fresh(int y)
{
    SetWindowPos(sx_kid, NULL, 60, y, 40, 40, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS);
    SetWindowPos(sk_edge, NULL, 140, y, 40, 40, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS);
    RedrawWindow(sx_top, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
    sk_pump();
    RedrawWindow(sx_top, NULL, NULL, RDW_VALIDATE | RDW_NOERASE | RDW_NOFRAME | RDW_ALLCHILDREN);
}

static void sk_do(const char *name, int dx, int dy, const RECT *part, const RECT *clip, UINT flags)
{
    HRGN g = CreateRectRgn(0, 0, 0, 0);
    int a;
    sx_log[0] = 0; sx_on = 1;
    a = ScrollWindowEx(sx_top, dx, dy, part, clip, g, NULL, flags);
    sx_on = 0;
    printf("Window/sk_%s\t%d", name, a);
    sx_rgn("rgn", g);
    sk_upd("top", sx_top); sk_upd("kid", sx_kid); sk_upd("in", sk_in); sk_upd("edge", sk_edge);
    printf(" msgs:%s", sx_log[0] ? sx_log : " -");
    sx_log[0] = 0; sx_on = 1;
    sk_pump();
    sx_on = 0;
    printf(" then:%s\n", sx_log[0] ? sx_log : " -");
    DeleteObject(g);
}

static void sk_caret(const char *name, int x, int y, const RECT *part, const RECT *clip, UINT flags)
{
    POINT p;
    SetCaretPos(x, y);
    ScrollWindowEx(sx_top, 0, 20, part, clip, NULL, NULL, flags);
    GetCaretPos(&p);
    printf(" %s=%ld,%ld", name, (long)p.x, (long)p.y);
    ValidateRect(sx_top, NULL);
}

static void probe_scrollkids(void)
{
    WNDCLASSEXW wc;
    HINSTANCE inst = GetModuleHandleW(NULL);
    RECT part = {40, 20, 120, 100}, half = {0, 0, 200, 60}, low = {0, 0, 200, 100}, over = {60, 80, 80, 100}, away = {140, 0, 200, 40}, at, r;
    const UINT all = SW_INVALIDATE | SW_ERASE | SW_SCROLLCHILDREN;
    HRGN g;
    HDC dc;
    int a, round, w, h;

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = sk_proc; wc.hInstance = inst; wc.lpszClassName = L"KeainieScrollKids"; wc.hbrBackground = GetStockObject(WHITE_BRUSH);
    RegisterClassExW(&wc);
    sx_top = CreateWindowExW(0, wc.lpszClassName, L"", WS_POPUP | WS_CLIPCHILDREN, 300, 200, 200, 140, NULL, NULL, inst, NULL);
    sx_kid = CreateWindowExW(0, wc.lpszClassName, L"", WS_CHILD | WS_VISIBLE, 60, 200, 40, 40, sx_top, NULL, inst, NULL);
    sk_in = CreateWindowExW(0, wc.lpszClassName, L"", WS_CHILD | WS_VISIBLE, 10, 10, 20, 20, sx_kid, NULL, inst, NULL);
    sk_edge = CreateWindowExW(0, wc.lpszClassName, L"", WS_CHILD | WS_VISIBLE | WS_BORDER, 140, 200, 40, 40, sx_top, NULL, inst, NULL);
    ShowWindow(sx_top, SW_SHOW);
    sk_pump();
    for (round = 0; round < 2; round++) {
        char n[40];
#define SK(name) (snprintf(n, sizeof n, "%s%s", name, round ? "_plain" : ""), n)
        if (round) SetWindowLongW(sx_top, GWL_STYLE, GetWindowLongW(sx_top, GWL_STYLE) & ~WS_CLIPCHILDREN);
        sk_fresh(200); sk_do(SK("whole"), 0, -100, NULL, NULL, all);                                   /* 整个滚进来 */
        sk_fresh(160); sk_do(SK("part_in"), 0, -40, NULL, NULL, all);                                  /* 滚进来一半 */
        sk_fresh(120); sk_do(SK("rest"), 0, -20, NULL, NULL, all);                                     /* 露着一半，另一半滚出来 */
        sk_fresh(120); sk_do(SK("no_erase"), 0, -20, NULL, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
        sk_fresh(120); sk_do(SK("noflag"), 0, -20, NULL, NULL, SW_SCROLLCHILDREN);
        sk_fresh(100); sk_do(SK("stay"), 0, -20, NULL, NULL, SW_INVALIDATE | SW_ERASE);                /* 不带着滚，露出来的压在它上面 */
        sk_fresh(40); InvalidateRect(sx_top, &over, FALSE); sk_do(SK("parent_pending"), 0, 20, NULL, NULL, all);
        sk_fresh(40); InvalidateRect(sx_top, NULL, FALSE); sk_do(SK("parent_pending_all"), 0, 20, NULL, NULL, all);
        sk_fresh(40); sk_do(SK("rect"), 0, 20, &half, NULL, all);
        sk_fresh(80); sk_do(SK("rect_in"), 0, -20, &low, NULL, all);                                   /* 从滚动矩形外面滚进来一半 */
        sk_fresh(80); sk_do(SK("clip_in"), 0, -20, NULL, &low, all);                                   /* 从裁剪外面滚进来一半 */
        sk_fresh(40); InvalidateRect(sk_in, NULL, FALSE); sk_do(SK("in_pending"), 0, 20, NULL, NULL, all);
    }
#undef SK
    /* sk_kid 自己有 WS_CLIPCHILDREN：里头的跟不跟着要画（父窗口现在没有） */
    SetWindowLongW(sx_kid, GWL_STYLE, GetWindowLongW(sx_kid, GWL_STYLE) | WS_CLIPCHILDREN);
    sk_fresh(120); sk_do("inner_clips", 0, -20, NULL, NULL, all);
    sk_fresh(100); sk_do("inner_clips_stay", 0, -20, NULL, NULL, SW_INVALIDATE | SW_ERASE);
    SetWindowLongW(sx_kid, GWL_STYLE, GetWindowLongW(sx_kid, GWL_STYLE) & ~WS_CLIPCHILDREN);
    sk_fresh(101); sk_do("border_only", 0, -20, NULL, NULL, all);                                      /* 露出来的只压到下边框那一行 */
    ShowWindow(sk_in, SW_HIDE);
    sk_fresh(120); sk_do("in_hidden", 0, -20, NULL, NULL, all);
    ShowWindow(sk_in, SW_SHOWNA);
    /* 两个叠着的，都有 WS_CLIPSIBLINGS */
    SetWindowLongW(sx_kid, GWL_STYLE, GetWindowLongW(sx_kid, GWL_STYLE) | WS_CLIPSIBLINGS);
    SetWindowLongW(sk_edge, GWL_STYLE, GetWindowLongW(sk_edge, GWL_STYLE) | WS_CLIPSIBLINGS);
    sk_fresh(120); SetWindowPos(sk_edge, NULL, 80, 120, 40, 40, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS);
    sk_pump();
    sk_do("siblings", 0, -20, NULL, NULL, all);
    ShowWindow(sx_kid, SW_HIDE); ShowWindow(sk_edge, SW_HIDE);
    sk_fresh(200);
    /* 插入符 2 宽 10 高，滚动矩形 40,20,120,100：和它碰得到才挪 */
    CreateCaret(sx_top, NULL, 2, 10); ShowCaret(sx_top);
    printf("Window/sk_caret\t");
    sk_caret("in", 50, 30, &part, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sk_caret("out", 10, 120, &half, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sk_caret("beside", 38, 30, &part, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sk_caret("touch", 39, 30, &part, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sk_caret("above", 50, 10, &part, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sk_caret("touch_top", 50, 11, &part, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sk_caret("away", 50, 30, &part, &away, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sk_caret("outside", 10, 300, NULL, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sk_caret("noflag", 50, 30, &part, NULL, SW_SCROLLCHILDREN);
    HideCaret(sx_top);
    sk_caret("hidden", 50, 30, &part, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    sk_caret("hidden_out", 10, 120, &half, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
    printf("\n");
    DestroyCaret();
    /* ScrollDC 看不看等着画的 */
    g = CreateRectRgn(0, 0, 0, 0);
    InvalidateRect(sx_top, &over, FALSE);
    dc = GetDC(sx_top); a = ScrollDC(dc, 40, 0, &part, NULL, g, &r); ReleaseDC(sx_top, dc);
    printf("Window/sk_dc_pending\tret=%d rect=%ld,%ld,%ld,%ld", a, (long)r.left, (long)r.top, (long)r.right, (long)r.bottom); sx_rgn("rgn", g);
    dc = GetWindowDC(sx_top); a = ScrollDC(dc, 40, 0, &part, NULL, g, &r); ReleaseDC(sx_top, dc);
    printf(" whole=%d", a); sx_rgn("rgn", g); sk_upd("top", sx_top); printf("\n");
    ValidateRect(sx_top, NULL);
    /* 画过以后变大、没人画过就滚：红的那块跟着走，后面是滚完它该在的地方的颜色 */
    {
        HBRUSH red = CreateSolidBrush(RGB(255, 0, 0));
        SetRect(&r, 0, 40, 20, 60);
        dc = GetDC(sx_top); FillRect(dc, &r, red); ReleaseDC(sx_top, dc); DeleteObject(red);
    }
    SetWindowPos(sx_top, NULL, 0, 0, 300, 180, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    ValidateRect(sx_top, NULL);
    dc = GetDC(sx_top); a = ScrollDC(dc, 0, -20, NULL, NULL, g, &r);
    printf("Window/sk_grown\tdc=%d", a); sx_rgn("rgn", g); printf(" %06lx", (unsigned long)GetPixel(dc, 10, 30)); ReleaseDC(sx_top, dc);
    SetWindowPos(sx_top, NULL, 0, 0, 340, 240, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    ValidateRect(sx_top, NULL);
    a = ScrollWindowEx(sx_top, 0, -20, NULL, NULL, g, NULL, SW_INVALIDATE);
    printf(" window=%d", a); sx_rgn("rgn", g); dc = GetDC(sx_top); printf(" %06lx\n", (unsigned long)GetPixel(dc, 10, 10)); ReleaseDC(sx_top, dc);
    /* 弹窗换进 sx_top 里、没改成 WS_CHILD，四边都伸出去 */
    {
        HWND out = CreateWindowExW(0, wc.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 0, 0, 400, 300, NULL, NULL, inst, NULL);
        SetParent(out, sx_top);
        SetWindowPos(out, NULL, -20, -30, 400, 300, SWP_NOZORDER | SWP_NOACTIVATE);
        sk_pump(); ValidateRect(out, NULL);
        a = ScrollWindowEx(out, 0, 20, NULL, NULL, g, NULL, SW_INVALIDATE);
        printf("Window/sk_out\tdown=%d", a); sx_rgn("rgn", g);
        ValidateRect(out, NULL);
        a = ScrollWindowEx(out, -10, 0, NULL, NULL, g, NULL, SW_INVALIDATE);
        printf(" left=%d", a); sx_rgn("rgn", g); printf("\n");
        DestroyWindow(out);
    }
    DestroyWindow(sx_top);
    /* 整个窗口的 DC，带边框和标题栏 */
    sx_top = CreateWindowExW(0, wc.lpszClassName, L"", WS_OVERLAPPEDWINDOW, 300, 200, 300, 200, NULL, NULL, inst, NULL);
    ShowWindow(sx_top, SW_SHOWNOACTIVATE);
    sk_pump();
    GetWindowRect(sx_top, &at); w = at.right - at.left; h = at.bottom - at.top;
    dc = GetWindowDC(sx_top);
    a = ScrollDC(dc, 0, 10, NULL, NULL, g, &r);
    printf("Window/sk_window_dc\tdown=%d,%ld,%ld,%ld,%ld", a, (long)r.left, (long)r.top, (long)r.right - w, (long)r.bottom);
    a = ScrollDC(dc, 0, -10, NULL, NULL, g, &r);
    printf(" up=%d,%ld,%ld,%ld,%ld", a, (long)r.left, (long)r.top - h, (long)r.right - w, (long)r.bottom - h);
    a = ScrollDC(dc, 10, 0, NULL, NULL, g, &r);
    printf(" right=%d,%ld,%ld,%ld,%ld\n", a, (long)r.left, (long)r.top, (long)r.right, (long)r.bottom - h);
    ReleaseDC(sx_top, dc);
    DeleteObject(g);
    DestroyWindow(sx_top);
    UnregisterClassW(L"KeainieScrollKids", inst);
}
