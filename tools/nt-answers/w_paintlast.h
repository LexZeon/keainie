/* SPDX-License-Identifier: MIT
 * 带 WS_EX_TRANSPARENT 的窗口什么时候画（文档「Extended Window Styles」：要等同一条线程建的、在它底下的兄弟画完才画）：两个交叠的兄弟
 * WM_PAINT 的先后、交叠的那一点最后是谁的颜色；GetMessage 取的、UpdateWindow、RDW_UPDATENOW 当场发的都问；只有底下那个要画时上面的跟不跟着画。
 * 字母是哪个窗口收到 WM_PAINT（小写是 WM_ERASEBKGND）。底下的 B 填蓝，透明的 T 只在中间填红，都带 WS_CLIPSIBLINGS。
 * window.c 在 probe_seethru() 以后调 probe_paintlast()。 */
static char pt_text[400];
static int pt_on, pt_busy; /* pt_busy：名字是 pt_who 的画完马上又要画，还剩几回 */
static char pt_who;
static HWND pt_top;

static LRESULT CALLBACK pt_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char name = (char)GetWindowLongPtrW(w, GWLP_USERDATA), one[2] = {0};
    if (m == WM_NCCREATE) { SetWindowLongPtrW(w, GWLP_USERDATA, (LONG_PTR)((CREATESTRUCTW *)lp)->lpCreateParams); return TRUE; }
    if (m == WM_ERASEBKGND) {
        if (pt_on > 1) { one[0] = (char)(name + 32); strcat(pt_text, one); }
        return 1;
    }
    if (m == WM_PAINT) {
        PAINTSTRUCT p;
        RECT r;
        HBRUSH b = CreateSolidBrush(name == 'P' ? RGB(255, 255, 255) : name == 'T' || name == 'U' ? RGB(255, 0, 0) : name == 'K' ? RGB(0, 255, 0) : RGB(0, 0, 255));
        if (pt_on) { one[0] = name; strcat(pt_text, one); }
        BeginPaint(w, &p); GetClientRect(w, &r);
        if (name == 'T' || name == 'U') InflateRect(&r, -10, -10);
        FillRect(p.hdc, &r, b); EndPaint(w, &p); DeleteObject(b);
        if (pt_busy && name == pt_who) { pt_busy--; InvalidateRect(w, NULL, FALSE); }
        return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

/* 每一个都放到最上面：后建的盖着先建的 */
static HWND pt_make(char name, HWND parent, DWORD ex, int x, int y, int w, int h)
{
    HWND made = CreateWindowExW(ex, L"KeainiePaintLast", L"", (parent ? WS_CHILD : WS_POPUP) | WS_VISIBLE | WS_CLIPSIBLINGS, x, y, w, h, parent, NULL, GetModuleHandleW(NULL), (void *)(LONG_PTR)name);
    if (parent) SetWindowPos(made, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    return made;
}

static char pt_color(HWND w, int x, int y)
{
    HDC dc = GetDC(w);
    COLORREF c;
    GdiFlush(); c = GetPixel(dc, x, y); ReleaseDC(w, dc);
    return c == RGB(255, 0, 0) ? 'T' : c == RGB(0, 0, 255) ? 'B' : c == RGB(0, 255, 0) ? 'K' : c == RGB(255, 255, 255) ? 'P' : '?';
}

static void pt_start(void) { bar_pump(30); pt_text[0] = 0; pt_on = 1; }
/* 当场收到的、后来取到的、(x, y) 那一点是谁的 */
static void pt_end(const char *name, int x, int y)
{
    char now[400];
    strcpy(now, pt_text); pt_text[0] = 0; bar_pump(60); pt_on = 0;
    printf("Window/last_%s\tnow=%s later=%s seen=%c\n", name, now, pt_text, pt_color(pt_top, x, y));
}

#define PT_ALL (RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN)
static HWND pt_open(void)
{
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = pt_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainiePaintLast"; RegisterClassW(&wc);
    pt_top = pt_make('P', NULL, WS_EX_TOPMOST | WS_EX_TOOLWINDOW, 100, 100, 300, 200);
    return pt_top;
}

static void probe_paintlast(void)
{
    HWND top, b, t, k, u, s;
    RECT part = {60, 20, 70, 30}, away = {0, 0, 5, 5}, on = {60, 60, 65, 65};
    int i;
    top = pt_open(); b = pt_make('B', top, 0, 10, 10, 100, 80); t = pt_make('T', top, WS_EX_TRANSPARENT, 60, 10, 100, 80);
    /* 头一回显示出来 */
    ShowWindow(top, SW_HIDE); pt_start(); ShowWindow(top, SW_SHOWNOACTIVATE); pt_end("show", 90, 50);
    /* 整棵 */
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL); pt_end("pump", 90, 50);
    pt_start(); InvalidateRect(top, NULL, TRUE); pt_end("pump_plain", 90, 50);
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL); UpdateWindow(top); pt_end("update_window", 90, 50);
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL | RDW_UPDATENOW); pt_end("update_now", 90, 50);
    pt_start(); pt_on = 2; RedrawWindow(top, NULL, NULL, PT_ALL | RDW_ERASENOW); pt_end("erase_now", 90, 50);
    /* 一个一个标：先标谁 */
    pt_start(); InvalidateRect(t, NULL, FALSE); InvalidateRect(b, NULL, FALSE); pt_end("top_first", 90, 50);
    pt_start(); InvalidateRect(b, NULL, FALSE); InvalidateRect(t, NULL, FALSE); pt_end("bottom_first", 90, 50);
    /* 只标一个：另一个跟不跟着画 */
    pt_start(); InvalidateRect(b, NULL, FALSE); pt_end("only_bottom", 90, 50);
    pt_start(); InvalidateRect(b, &part, FALSE); pt_end("only_bottom_part", 90, 50);
    pt_start(); InvalidateRect(b, &away, FALSE); pt_end("only_bottom_away", 90, 50);
    pt_start(); InvalidateRect(t, NULL, FALSE); pt_end("only_top", 90, 50);
    pt_start(); InvalidateRect(b, NULL, FALSE); UpdateWindow(b); pt_end("only_bottom_update", 90, 50);
    pt_start(); RedrawWindow(b, NULL, NULL, RDW_INVALIDATE | RDW_UPDATENOW); pt_end("only_bottom_now", 90, 50);
    /* 两个都要画，只催一个 */
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL); UpdateWindow(t); pt_end("both_update_top", 90, 50);
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL); UpdateWindow(b); pt_end("both_update_bottom", 90, 50);
    pt_start(); InvalidateRect(t, NULL, FALSE); InvalidateRect(b, NULL, FALSE); UpdateWindow(t); pt_end("two_update_top", 90, 50);
    /* 都要画，取的时候只要一个窗口的（文档「PeekMessageW」的 hWnd）：哪几个要画、要谁的 */
    for (i = 0; i < 7; i++) {
        static const struct { const char *name; int parent, solid, bottom; char want; } asks[] = {{"top", 1, 0, 1, 'T'}, {"bottom", 1, 0, 1, 'B'}, {"parent", 0, 0, 1, 'P'}, {"pair_top", 0, 0, 1, 'T'}, {"pair_bottom", 0, 0, 1, 'B'},
            {"solid_bottom", 0, 1, 1, 'B'}, {"solid_top", 0, 1, 1, 'T'}};
        MSG m = {0};
        BOOL got;
        char name[40];
        if (asks[i].solid) SetWindowLongW(t, GWL_EXSTYLE, 0);
        pt_start(); if (asks[i].parent) RedrawWindow(top, NULL, NULL, PT_ALL); else InvalidateRect(t, NULL, FALSE), InvalidateRect(b, NULL, FALSE);
        got = PeekMessageW(&m, asks[i].want == 'T' ? t : asks[i].want == 'B' ? b : top, WM_PAINT, WM_PAINT, PM_REMOVE); if (got) DispatchMessageW(&m);
        sprintf(name, "filter_%s", asks[i].name); pt_end(name, 90, 50);
        if (asks[i].solid) SetWindowLongW(t, GWL_EXSTYLE, WS_EX_TRANSPARENT);
    }
    /* 底下那个有子窗口 K：K 先于 T 吗；T 也有子窗口 U（不透明的那种叫 S） */
    k = pt_make('K', b, 0, 50, 0, 40, 80);
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL); pt_end("inner_pump", 90, 50);
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL | RDW_UPDATENOW); pt_end("inner_now", 90, 50);
    pt_start(); InvalidateRect(t, NULL, FALSE); InvalidateRect(k, NULL, FALSE); pt_end("inner_only", 90, 50);
    pt_start(); InvalidateRect(k, NULL, FALSE); pt_end("inner_alone", 90, 50);
    s = pt_make('S', t, 0, 0, 60, 50, 20);
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL); pt_end("both_inner_pump", 90, 50);
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL | RDW_UPDATENOW); pt_end("both_inner_now", 90, 50);
    pt_start(); InvalidateRect(s, NULL, FALSE); InvalidateRect(b, NULL, FALSE); pt_end("top_inner_only", 90, 50);
    DestroyWindow(s); DestroyWindow(k); bar_pump(30);
    /* 不挨着的 */
    SetWindowPos(t, NULL, 150, 100, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL); pt_end("apart_pump", 90, 50);
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL | RDW_UPDATENOW); pt_end("apart_now", 90, 50);
    SetWindowPos(t, NULL, 60, 10, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    /* 透明的在底下 */
    SetWindowPos(b, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL); pt_end("below_pump", 90, 50);
    pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL | RDW_UPDATENOW); pt_end("below_now", 90, 50);
    /* 两个透明的，中间再夹一个不透明的：从上往下 S U T B、S T B U */
    SetWindowPos(t, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    u = pt_make('U', top, WS_EX_TRANSPARENT, 40, 30, 100, 80); s = pt_make('S', top, 0, 20, 40, 100, 80);
    for (i = 0; i < 4; i++) {
        static const char *names[] = {"four", "mixed", "bottom", "top"};
        char name[40];
        if (i == 1) SetWindowPos(b, u, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); /* S U B T */
        if (i == 2) SetWindowPos(s, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); /* U B T S */
        if (i == 3) { SetWindowPos(s, u, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); SetWindowPos(t, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } /* T U S B */
        sprintf(name, "%s_pump", names[i]); pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL); pt_end(name, 65, 45);
        sprintf(name, "%s_now", names[i]); pt_start(); RedrawWindow(top, NULL, NULL, PT_ALL | RDW_UPDATENOW); pt_end(name, 65, 45);
        sprintf(name, "%s_each", names[i]); pt_start(); InvalidateRect(u, NULL, FALSE); InvalidateRect(t, NULL, FALSE); InvalidateRect(s, NULL, FALSE); InvalidateRect(b, NULL, FALSE); pt_end(name, 65, 45);
        sprintf(name, "%s_back", names[i]); pt_start(); InvalidateRect(b, NULL, FALSE); InvalidateRect(s, NULL, FALSE); InvalidateRect(t, NULL, FALSE); InvalidateRect(u, NULL, FALSE); pt_end(name, 65, 45);
    }
    /* 画完马上又要画的，别的轮不轮得到：上面的 T、底下的 B（都不透明）、它们的父窗口（不带动子窗口） */
    DestroyWindow(u); DestroyWindow(s); SetWindowLongW(t, GWL_EXSTYLE, 0); SetWindowLongW(top, GWL_STYLE, GetWindowLongW(top, GWL_STYLE) | WS_CLIPCHILDREN); bar_pump(30);
    for (i = 0; i < 3; i++) {
        static const char *names[] = {"busy_upper", "busy_lower", "busy_parent"};
        pt_start(); pt_who = "TBP"[i]; pt_busy = 5; InvalidateRect(b, NULL, FALSE); InvalidateRect(t, NULL, FALSE); if (i == 2) InvalidateRect(top, NULL, FALSE);
        pt_end(names[i], 90, 50); pt_busy = 0;
    }
    DestroyWindow(top); bar_pump(30);
    /* 两个顶层窗口：都要画时谁先 */
    top = pt_open(); t = pt_make('T', NULL, WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, 150, 120, 200, 150); bar_pump(100);
    pt_start(); InvalidateRect(t, NULL, FALSE); InvalidateRect(top, NULL, FALSE); pt_end("tops_top_first", 5, 5);
    pt_start(); InvalidateRect(top, NULL, FALSE); InvalidateRect(t, NULL, FALSE); pt_end("tops_bottom_first", 5, 5);
    pt_start(); InvalidateRect(top, NULL, FALSE); InvalidateRect(t, NULL, FALSE); UpdateWindow(t); pt_end("tops_update_top", 5, 5);
    pt_start(); InvalidateRect(top, NULL, FALSE); pt_end("tops_only_bottom", 5, 5);
    pt_start(); InvalidateRect(top, &on, FALSE); pt_end("tops_only_bottom_part", 5, 5);
    SetWindowLongW(t, GWL_EXSTYLE, WS_EX_TOPMOST | WS_EX_TOOLWINDOW); bar_pump(30);
    pt_start(); InvalidateRect(t, NULL, FALSE); InvalidateRect(top, NULL, FALSE); pt_end("tops_solid_top_first", 5, 5);
    pt_start(); InvalidateRect(top, NULL, FALSE); InvalidateRect(t, NULL, FALSE); pt_end("tops_solid_bottom_first", 5, 5);
    for (i = 0; i < 2; i++) {
        pt_start(); pt_who = "TP"[i]; pt_busy = 5; InvalidateRect(top, NULL, FALSE); InvalidateRect(t, NULL, FALSE); pt_end(i ? "tops_busy_lower" : "tops_busy_upper", 5, 5); pt_busy = 0;
    }
    DestroyWindow(t); DestroyWindow(top); bar_pump(30);
}
