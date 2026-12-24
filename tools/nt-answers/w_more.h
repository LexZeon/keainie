/* SPDX-License-Identifier: MIT
 * 窗口的又一批调用（v5-93）：滚一块画面、窗口的形状、分层窗口、插入点、盯鼠标离开、改窗口类、滚动条的信息、从点找子窗口、
 * 激活、快捷键、挂事件、桌面和窗口站。编辑器、列表、界面库一开头就用。
 * 文档「ScrollWindowEx」「ScrollDC」「SetWindowRgn」「GetWindowRgn」「SetLayeredWindowAttributes」「GetLayeredWindowAttributes」
 * 「UpdateLayeredWindow」「CreateCaret」「GetCaretPos」「TrackMouseEvent」「SetClassLongPtrW」「GetScrollBarInfo」「EnableScrollBar」
 * 「ChildWindowFromPointEx」「RealChildWindowFromPoint」「SetActiveWindow」「RegisterHotKey」「SetWinEventHook」「GetTitleBarInfo」
 * 「ShowOwnedPopups」「AttachThreadInput」「EnumPropsExW」「CreateDesktopW」「CreateWindowStationW」「GetLastInputInfo」「LockWindowUpdate」
 * 「WindowFromDC」「SetSysColors」「GetWindowDisplayAffinity」「ActivateKeyboardLayout」「SetMenuInfo」「MenuItemFromPoint」「HiliteMenuItem」。
 * 窗口过程记下收到的消息（号和要紧的参数）。句柄只打是哪一个，不打值；错误码先放 57005，没动的打 dead。
 * window.c 在 main 前包含这个文件。 */

static char mo_log[6000];
static size_t mo_used;
static int mo_on;
static HWND mo_top, mo_kid1, mo_kid2, mo_pop;

static void mo_add(const char *text)
{
    size_t n = strlen(text);
    if (mo_used + n + 1 < sizeof mo_log) {
        memcpy(mo_log + mo_used, text, n + 1);
        mo_used += n;
    }
}

static const char *mo_who(HWND w)
{
    if (!w) return "0";
    if (w == mo_top) return "t";
    if (w == mo_kid1) return "k1";
    if (w == mo_kid2) return "k2";
    if (w == mo_pop) return "p";
    if (w == GetDesktopWindow()) return "desk";
    return "?";
}

static const char *mo_err(void)
{
    static char at[4][16];
    static int i;
    DWORD e = GetLastError();
    char *b = at[i++ & 3];
    if (e == 57005) return "dead";
    snprintf(b, 16, "%lu", (unsigned long)e);
    return b;
}
#define MO_ERR(call) (SetLastError(57005), (call))

static LRESULT CALLBACK mo_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (mo_on && m < 0xC000 && m != WM_GETICON && m != WM_NCHITTEST && m != 0x7f) {
        char b[96];
        if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) {
            WINDOWPOS *p = (WINDOWPOS *)lp;
            snprintf(b, sizeof b, " %s:%04x(%d,%d,%dx%d,%04x)", mo_who(w), m, p->x, p->y, p->cx, p->cy, p->flags);
        } else if (m == WM_ERASEBKGND || m == WM_PAINT || m == WM_NCPAINT || m == WM_NCCALCSIZE || m == WM_ACTIVATE || m == WM_SETFOCUS || m == WM_KILLFOCUS || m == WM_ACTIVATEAPP) {
            snprintf(b, sizeof b, " %s:%04x", mo_who(w), m);
        } else if (m == WM_NCACTIVATE) {
            snprintf(b, sizeof b, " %s:%04x(%llx,%s)", mo_who(w), m, (unsigned long long)wp, mo_who((HWND)lp));
        } else {
            snprintf(b, sizeof b, " %s:%04x(%llx,%llx)", mo_who(w), m, (unsigned long long)wp, (unsigned long long)lp);
        }
        mo_add(b);
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void mo_start(void)
{
    mo_used = 0;
    mo_log[0] = 0;
    mo_on = 1;
}
static const char *mo_stop(void)
{
    mo_on = 0;
    return mo_used ? mo_log : " -";
}
static void mo_pump(void)
{
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
}
static void mo_rect(const char *name, const RECT *r)
{
    printf(" %s=%ld,%ld,%ld,%ld", name, r->left, r->top, r->right, r->bottom);
}
static void mo_region(const char *name, HRGN g)
{
    union { RGNDATA d; BYTE b[1200]; } u;
    DWORD n = GetRegionData(g, sizeof u, &u.d), i;
    printf(" %s=", name);
    if (!n) {
        printf("?");
        return;
    }
    if (!u.d.rdh.nCount) printf("-");
    for (i = 0; i < u.d.rdh.nCount; i++) {
        RECT *r = (RECT *)u.d.Buffer + i;
        printf("%s%ld,%ld,%ld,%ld", i ? ";" : "", r->left, r->top, r->right, r->bottom);
    }
}

static void CALLBACK mo_event(HWINEVENTHOOK h, DWORD e, HWND w, LONG o, LONG c, DWORD tid, DWORD time)
{
    char b[64];
    (void)h;
    (void)time;
    if (w != mo_top && w != mo_kid1 && w != mo_pop) return;
    snprintf(b, sizeof b, " %s:%lx:%ld:%ld%s", mo_who(w), (unsigned long)e, o, c, tid == GetCurrentThreadId() ? "" : ":other");
    mo_add(b);
}

static BOOL CALLBACK mo_name(LPWSTR name, LPARAM lp)
{
    char b[80];
    (void)lp;
    snprintf(b, sizeof b, " %ls", name);
    mo_add(b);
    return TRUE;
}
static BOOL CALLBACK mo_prop(HWND w, LPWSTR name, HANDLE v, ULONG_PTR lp)
{
    char b[80];
    if (IS_INTRESOURCE(name)) snprintf(b, sizeof b, " %s:atom=%llx,%llx", mo_who(w), (unsigned long long)(ULONG_PTR)v, (unsigned long long)lp);
    else snprintf(b, sizeof b, " %s:%ls=%llx,%llx", mo_who(w), name, (unsigned long long)(ULONG_PTR)v, (unsigned long long)lp);
    mo_add(b);
    return TRUE;
}

static DWORD WINAPI mo_thread(LPVOID p)
{
    HWND *w = p;
    MSG m;
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    w[1] = GetFocus();
    SetEvent(((HANDLE *)p)[2]);
    WaitForSingleObject(((HANDLE *)p)[3], 5000);
    w[1] = GetFocus();
    w[4] = GetActiveWindow();
    SetEvent(((HANDLE *)p)[2]);
    WaitForSingleObject(((HANDLE *)p)[3], 5000);
    return 0;
}

static void probe_more(void)
{
    static const WCHAR name[] = L"KeainieMore", kid[] = L"KeainieMoreKid";
    WNDCLASSW wc;
    HRGN g = CreateRectRgn(0, 0, 0, 0), g2;
    RECT r, r2;
    int i, a, b, c;
    BOOL ok, ok2;
    HDC dc;

    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = mo_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = name;
    wc.cbClsExtra = 16;
    RegisterClassW(&wc);
    wc.lpszClassName = kid;
    wc.hbrBackground = NULL;
    wc.cbClsExtra = 0;
    RegisterClassW(&wc);
    mo_top = CreateWindowExW(0, name, L"more", WS_OVERLAPPEDWINDOW | WS_HSCROLL | WS_VSCROLL, 100, 100, 340, 260, NULL, NULL, wc.hInstance, NULL);
    mo_kid1 = CreateWindowExW(0, kid, L"one", WS_CHILD | WS_VISIBLE, 10, 10, 60, 40, mo_top, (HMENU)101, wc.hInstance, NULL);
    mo_kid2 = CreateWindowExW(WS_EX_TRANSPARENT, kid, L"two", WS_CHILD | WS_VISIBLE | WS_DISABLED, 40, 30, 60, 40, mo_top, (HMENU)102, wc.hInstance, NULL);
    ShowWindow(mo_top, SW_SHOWNORMAL);
    UpdateWindow(mo_top);
    mo_pump();
    ValidateRect(mo_top, NULL);
    ValidateRect(mo_kid1, NULL);
    ValidateRect(mo_kid2, NULL);

    /* 滚动条的信息：两条、控件的；没有的、认不得的 */
    {
        SCROLLINFO si = {sizeof si, SIF_ALL, 0, 100, 20, 30, 0};
        SCROLLBARINFO sb;
        SetScrollInfo(mo_top, SB_VERT, &si, FALSE);
        GetWindowRect(mo_top, &r);
        for (i = 0; i < 4; i++) {
            static const LONG ids[] = {OBJID_VSCROLL, OBJID_HSCROLL, OBJID_CLIENT, OBJID_WINDOW};
            memset(&sb, 0, sizeof sb);
            sb.cbSize = sizeof sb;
            ok = MO_ERR(GetScrollBarInfo(i == 2 ? mo_kid1 : mo_top, ids[i], &sb));
            printf("Window/mo_sbinfo_%d\tok=%d,%s bar=%ld,%ld,%ld,%ld line=%d thumb=%d,%d state=%lx,%lx,%lx,%lx,%lx,%lx\n", i, ok, mo_err(),
                   sb.rcScrollBar.left ? sb.rcScrollBar.left - r.left : 0, sb.rcScrollBar.top ? sb.rcScrollBar.top - r.top : 0, sb.rcScrollBar.right ? sb.rcScrollBar.right - r.left : 0,
                   sb.rcScrollBar.bottom ? sb.rcScrollBar.bottom - r.top : 0, sb.dxyLineButton, sb.xyThumbTop, sb.xyThumbBottom, (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1],
                   (unsigned long)sb.rgstate[2], (unsigned long)sb.rgstate[3], (unsigned long)sb.rgstate[4], (unsigned long)sb.rgstate[5]);
        }
        memset(&sb, 0, sizeof sb);
        ok = MO_ERR(GetScrollBarInfo(mo_top, OBJID_VSCROLL, &sb));
        printf("Window/mo_sbinfo_bad\tsize=%d,%s", ok, mo_err());
        sb.cbSize = sizeof sb;
        ok = MO_ERR(GetScrollBarInfo(NULL, OBJID_VSCROLL, &sb));
        printf(" none=%d,%s\n", ok, mo_err());
        mo_start();
        a = MO_ERR(EnableScrollBar(mo_top, SB_VERT, ESB_DISABLE_LTUP));
        printf("Window/mo_sbenable\tup=%d,%s", a, mo_err());
        a = EnableScrollBar(mo_top, SB_VERT, ESB_DISABLE_LTUP);
        b = EnableScrollBar(mo_top, SB_BOTH, ESB_DISABLE_BOTH);
        c = EnableScrollBar(mo_top, SB_BOTH, ESB_ENABLE_BOTH);
        printf(" again=%d both=%d enable=%d same=%d", a, b, c, EnableScrollBar(mo_top, SB_BOTH, ESB_ENABLE_BOTH));
        EnableScrollBar(mo_top, SB_HORZ, ESB_DISABLE_BOTH);
        sb.cbSize = sizeof sb;
        GetScrollBarInfo(mo_top, OBJID_HSCROLL, &sb);
        printf(" state=%lx,%lx,%lx,%lx,%lx,%lx", (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1], (unsigned long)sb.rgstate[2], (unsigned long)sb.rgstate[3], (unsigned long)sb.rgstate[4], (unsigned long)sb.rgstate[5]);
        EnableScrollBar(mo_top, SB_HORZ, ESB_ENABLE_BOTH);
        printf(" msgs:%s\n", mo_stop());
        mo_pump();
        ValidateRect(mo_top, NULL);
    }

    /* 滚一块画面：露出来的地方、拷过去的像素、子窗口跟不跟着走、要画的地方跟着挪 */
    {
        static const COLORREF col[] = {RGB(255, 0, 0), RGB(0, 255, 0), RGB(0, 0, 255), RGB(255, 255, 0)};
        RECT part = {0, 100, 120, 180}, clip = {20, 110, 100, 160}, inv = {30, 120, 50, 140};
        ShowWindow(mo_kid1, SW_HIDE);
        ShowWindow(mo_kid2, SW_HIDE);
        mo_pump();
        dc = GetDC(mo_top);
#define MO_PAINT() do { for (i = 0; i < 16; i++) { HBRUSH h = CreateSolidBrush(col[(i + i / 4) & 3]); SetRect(&r, (i % 4) * 30, 100 + (i / 4) * 20, (i % 4) * 30 + 30, 120 + (i / 4) * 20); FillRect(dc, &r, h); DeleteObject(h); } ValidateRect(mo_top, NULL); } while (0)
#define MO_SHOT() do { int x_, y_; for (y_ = 0; y_ < 4; y_++) { putchar(y_ ? '/' : ' '); for (x_ = 0; x_ < 8; x_++) { COLORREF q = GetPixel(dc, x_ * 15 + 7, 100 + y_ * 20 + 5); putchar(q == col[0] ? 'r' : q == col[1] ? 'g' : q == col[2] ? 'b' : q == col[3] ? 'y' : q == RGB(255, 255, 255) ? '.' : '?'); } } } while (0)
        MO_PAINT();
        memset(&r2, 0, sizeof r2);
        mo_start();
        a = MO_ERR(ScrollWindowEx(mo_top, 15, 20, &part, NULL, g, &r2, 0));
        printf("Window/mo_scroll_plain\tret=%d,%s", a, mo_err());
        mo_rect("rect", &r2);
        mo_region("rgn", g);
        printf(" upd=%d", GetUpdateRect(mo_top, NULL, FALSE));
        MO_SHOT();
        printf(" msgs:%s\n", mo_stop());
        MO_PAINT();
        mo_start();
        a = ScrollWindowEx(mo_top, -15, 0, &part, &clip, g, &r2, SW_INVALIDATE);
        printf("Window/mo_scroll_clip\tret=%d", a);
        mo_rect("rect", &r2);
        mo_region("rgn", g);
        ok = GetUpdateRect(mo_top, &r, FALSE);
        printf(" upd=%d", ok);
        mo_rect("at", &r);
        MO_SHOT();
        printf(" msgs:%s\n", mo_stop());
        MO_PAINT();
        mo_start();
        a = ScrollWindowEx(mo_top, 0, -20, &part, NULL, NULL, NULL, SW_INVALIDATE | SW_ERASE);
        ok = GetUpdateRect(mo_top, &r, FALSE);
        printf("Window/mo_scroll_erase\tret=%d upd=%d", a, ok);
        mo_rect("at", &r);
        MO_SHOT();
        printf(" msgs:%s\n", mo_stop());
        MO_PAINT();
        InvalidateRect(mo_top, &inv, FALSE);
        a = ScrollWindowEx(mo_top, 15, 0, &part, NULL, g, &r2, SW_INVALIDATE);
        g2 = CreateRectRgn(0, 0, 0, 0);
        b = GetUpdateRgn(mo_top, g2, FALSE);
        printf("Window/mo_scroll_pending\tret=%d upd=%d", a, b);
        mo_region("given", g);
        mo_region("rgn", g2);
        printf("\n");
        MO_PAINT();
        a = ScrollWindowEx(mo_top, 500, 0, &part, NULL, g, &r2, SW_INVALIDATE);
        printf("Window/mo_scroll_far\tret=%d", a);
        mo_rect("rect", &r2);
        MO_PAINT();
        a = ScrollWindowEx(mo_top, 0, 0, &part, NULL, g, &r2, SW_INVALIDATE);
        printf(" none=%d", a);
        mo_rect("rect", &r2);
        a = MO_ERR(ScrollWindowEx((HWND)0x1234, 1, 0, &part, NULL, g, &r2, SW_INVALIDATE));
        printf(" bad=%d,%s\n", a, mo_err());
        MO_PAINT();
        memset(&r2, 0, sizeof r2);
        a = MO_ERR(ScrollDC(dc, 15, 20, &part, &clip, g, &r2));
        printf("Window/mo_scrolldc\tret=%d,%s", a, mo_err());
        mo_rect("rect", &r2);
        mo_region("rgn", g);
        printf(" upd=%d", GetUpdateRect(mo_top, NULL, FALSE));
        MO_SHOT();
        MO_PAINT();
        a = ScrollDC(dc, 30, 0, NULL, &part, NULL, &r2);
        printf(" noscroll=%d", a);
        mo_rect("rect", &r2);
        MO_SHOT();
        printf("\n");
        {
            /* 内存 DC 也能滚 */
            HDC m = CreateCompatibleDC(dc);
            HBITMAP bm = CreateCompatibleBitmap(dc, 40, 10);
            HGDIOBJ was = SelectObject(m, bm);
            RECT all = {0, 0, 40, 10};
            PatBlt(m, 0, 0, 20, 10, WHITENESS);
            a = ScrollDC(m, 10, 0, &all, &all, g, &r2);
            printf("Window/mo_scrolldc_mem\tret=%d", a);
            mo_rect("rect", &r2);
            printf(" px=%06lx,%06lx,%06lx,%06lx\n", (unsigned long)GetPixel(m, 5, 5), (unsigned long)GetPixel(m, 15, 5), (unsigned long)GetPixel(m, 25, 5), (unsigned long)GetPixel(m, 35, 5));
            SelectObject(m, was);
            DeleteObject(bm);
            DeleteDC(m);
        }
        ReleaseDC(mo_top, dc);
        ShowWindow(mo_kid1, SW_SHOWNA);
        ShowWindow(mo_kid2, SW_SHOWNA);
        mo_pump();
        ValidateRect(mo_top, NULL);
        ValidateRect(mo_kid1, NULL);
        ValidateRect(mo_kid2, NULL);
        mo_start();
        a = ScrollWindowEx(mo_top, 7, 5, NULL, NULL, NULL, NULL, SW_INVALIDATE | SW_SCROLLCHILDREN);
        printf("Window/mo_scroll_children\tret=%d msgs:%s", a, mo_stop());
        GetWindowRect(mo_kid1, &r);
        MapWindowPoints(NULL, mo_top, (POINT *)&r, 2);
        mo_rect("k1", &r);
        GetWindowRect(mo_kid2, &r);
        MapWindowPoints(NULL, mo_top, (POINT *)&r, 2);
        mo_rect("k2", &r);
        printf("\n");
        mo_start();
        ok = ScrollWindow(mo_top, -7, -5, NULL, NULL);
        printf("Window/mo_scroll_window\tret=%d msgs:%s\n", ok, mo_stop());
        mo_pump();
        ValidateRect(mo_top, NULL);
    }

    /* 窗口的形状：发什么消息、读回来的、去掉；点在外面的归不归它 */
    {
        POINT p;
        a = MO_ERR(GetWindowRgn(mo_top, g));
        printf("Window/mo_rgn_none\tget=%d,%s", a, mo_err());
        memset(&r, 0xff, sizeof r);
        a = GetWindowRgnBox(mo_top, &r);
        printf(" box=%d", a);
        mo_rect("at", &r);
        printf("\n");
        g2 = CreateRoundRectRgn(0, 0, 200, 150, 20, 20);
        mo_start();
        ok = MO_ERR(SetWindowRgn(mo_top, g2, TRUE));
        printf("Window/mo_rgn_set\tret=%d,%s msgs:%s", ok, mo_err(), mo_stop());
        a = GetWindowRgn(mo_top, g);
        GetRgnBox(g, &r);
        printf(" get=%d", a);
        mo_rect("box", &r);
        GetWindowRect(mo_top, &r);
        p.x = r.left + 250;
        p.y = r.top + 200;
        printf(" hit_out=%d", WindowFromPoint(p) == mo_top);
        p.x = r.left + 100;
        p.y = r.top + 90;
        printf(" hit_in=%s\n", mo_who(WindowFromPoint(p)));
        dc = GetDC(mo_top);
        a = GetClipBox(dc, &r);
        ReleaseDC(mo_top, dc);
        printf("Window/mo_rgn_clip\tkind=%d", a);
        mo_rect("box", &r);
        printf("\n");
        mo_start();
        ok = SetWindowRgn(mo_top, NULL, FALSE);
        printf("Window/mo_rgn_clear\tret=%d msgs:%s get=%d", ok, mo_stop(), GetWindowRgn(mo_top, g));
        ok = MO_ERR(SetWindowRgn((HWND)0x1234, NULL, FALSE));
        printf(" bad=%d,%s", ok, mo_err());
        ok = MO_ERR(SetWindowRgn(mo_top, (HRGN)0x1234, FALSE));
        printf(" badrgn=%d,%s\n", ok, mo_err());
        SetWindowRgn(mo_top, NULL, FALSE);
        mo_pump();
    }

    /* 分层窗口 */
    {
        COLORREF key = 0x123456;
        BYTE alpha = 0x77;
        DWORD flags = 0x55;
        ok = MO_ERR(SetLayeredWindowAttributes(mo_top, 0, 128, LWA_ALPHA));
        printf("Window/mo_layer_plain\tset=%d,%s", ok, mo_err());
        ok = MO_ERR(GetLayeredWindowAttributes(mo_top, &key, &alpha, &flags));
        printf(" get=%d,%s:%06lx,%x,%lx\n", ok, mo_err(), (unsigned long)key, alpha, (unsigned long)flags);
        SetWindowLongW(mo_top, GWL_EXSTYLE, GetWindowLongW(mo_top, GWL_EXSTYLE) | WS_EX_LAYERED);
        ok = MO_ERR(GetLayeredWindowAttributes(mo_top, &key, &alpha, &flags));
        printf("Window/mo_layer_set\tfresh=%d,%s", ok, mo_err());
        mo_start();
        ok = MO_ERR(SetLayeredWindowAttributes(mo_top, RGB(1, 2, 3), 200, LWA_ALPHA | LWA_COLORKEY));
        printf(" set=%d,%s msgs:%s", ok, mo_err(), mo_stop());
        ok = GetLayeredWindowAttributes(mo_top, &key, &alpha, &flags);
        printf(" get=%d:%06lx,%x,%lx", ok, (unsigned long)key, alpha, (unsigned long)flags);
        ok = SetLayeredWindowAttributes(mo_top, RGB(9, 9, 9), 100, LWA_ALPHA);
        ok2 = GetLayeredWindowAttributes(mo_top, &key, &alpha, &flags);
        printf(" alpha=%d,%d:%06lx,%x,%lx", ok, ok2, (unsigned long)key, alpha, (unsigned long)flags);
        ok = MO_ERR(SetLayeredWindowAttributes(mo_top, 0, 0, 0x10));
        printf(" badflag=%d,%s", ok, mo_err());
        ok = GetLayeredWindowAttributes(mo_top, NULL, NULL, NULL);
        printf(" nulls=%d\n", ok);
        {
            HDC s = GetDC(NULL), m = CreateCompatibleDC(s);
            HBITMAP bm = CreateCompatibleBitmap(s, 64, 64);
            HGDIOBJ was = SelectObject(m, bm);
            POINT zero = {0, 0}, at = {50, 60};
            SIZE size = {64, 48};
            BLENDFUNCTION f = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA};
            ok = MO_ERR(UpdateLayeredWindow(mo_top, s, &at, &size, m, &zero, 0, &f, ULW_ALPHA));
            printf("Window/mo_layer_update\tafter_attr=%d,%s", ok, mo_err());
            SetWindowLongW(mo_top, GWL_EXSTYLE, GetWindowLongW(mo_top, GWL_EXSTYLE) & ~WS_EX_LAYERED);
            ok = MO_ERR(UpdateLayeredWindow(mo_top, s, &at, &size, m, &zero, 0, &f, ULW_ALPHA));
            printf(" plain=%d,%s", ok, mo_err());
            mo_pop = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW, name, NULL, WS_POPUP, 10, 10, 30, 30, mo_top, NULL, wc.hInstance, NULL);
            mo_start();
            ok = MO_ERR(UpdateLayeredWindow(mo_pop, s, &at, &size, m, &zero, 0, &f, ULW_ALPHA));
            printf(" pop=%d,%s msgs:%s", ok, mo_err(), mo_stop());
            GetWindowRect(mo_pop, &r);
            mo_rect("at", &r);
            GetClientRect(mo_pop, &r);
            mo_rect("client", &r);
            ok = MO_ERR(SetLayeredWindowAttributes(mo_pop, 0, 100, LWA_ALPHA));
            printf(" attr=%d,%s", ok, mo_err());
            ok = MO_ERR(GetLayeredWindowAttributes(mo_pop, &key, &alpha, &flags));
            printf(" get=%d,%s\n", ok, mo_err());
            DestroyWindow(mo_pop);
            mo_pop = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW, name, NULL, WS_POPUP | WS_VISIBLE, 10, 10, 30, 30, mo_top, NULL, wc.hInstance, NULL);
            size.cx = 100;
            size.cy = 100;
            ok = MO_ERR(UpdateLayeredWindow(mo_pop, s, NULL, &size, m, &zero, 0, &f, ULW_ALPHA));
            printf("Window/mo_layer_update_bad\tbig=%d,%s", ok, mo_err());
            GetWindowRect(mo_pop, &r);
            mo_rect("at", &r);
            size.cx = 64;
            size.cy = 0;
            ok = MO_ERR(UpdateLayeredWindow(mo_pop, s, NULL, &size, m, &zero, 0, &f, ULW_ALPHA));
            printf(" empty=%d,%s", ok, mo_err());
            size.cy = 64;
            ok = MO_ERR(UpdateLayeredWindow(mo_pop, s, NULL, &size, m, &zero, 0, &f, 9));
            printf(" flag9=%d,%s", ok, mo_err());
            ok = MO_ERR(UpdateLayeredWindow(mo_pop, s, NULL, &size, m, NULL, 0, &f, ULW_ALPHA));
            printf(" nosrcpt=%d,%s", ok, mo_err());
            ok = MO_ERR(UpdateLayeredWindow(mo_pop, NULL, &at, NULL, NULL, NULL, 0, NULL, 0));
            printf(" move=%d,%s", ok, mo_err());
            GetWindowRect(mo_pop, &r);
            mo_rect("at", &r);
            ok = MO_ERR(UpdateLayeredWindow(mo_pop, NULL, NULL, &size, NULL, NULL, 0, NULL, 0));
            printf(" size=%d,%s\n", ok, mo_err());
            DestroyWindow(mo_pop);
            SelectObject(m, was);
            DeleteObject(bm);
            DeleteDC(m);
            ReleaseDC(NULL, s);
        }
        mo_pump();
    }

    /* 插入点：没有时、建、挪、显示、毁；GetGUIThreadInfo；画出来的（反色） */
    {
        POINT p = {7, 7};
        GUITHREADINFO gi;
        ok = MO_ERR(DestroyCaret());
        printf("Window/mo_caret_none\tdestroy=%d,%s", ok, mo_err());
        ok = MO_ERR(ShowCaret(mo_top));
        printf(" show=%d,%s", ok, mo_err());
        ok = MO_ERR(HideCaret(mo_top));
        printf(" hide=%d,%s", ok, mo_err());
        ok = MO_ERR(SetCaretPos(3, 4));
        printf(" set=%d,%s", ok, mo_err());
        ok = GetCaretPos(&p);
        printf(" get=%d:%ld,%ld\n", ok, p.x, p.y);
        SetFocus(mo_top);
        ok = MO_ERR(CreateCaret(mo_top, NULL, 2, 16));
        printf("Window/mo_caret\tcreate=%d,%s", ok, mo_err());
        ok = GetCaretPos(&p);
        printf(" at=%d:%ld,%ld", ok, p.x, p.y);
        ok = SetCaretPos(30, 40);
        GetCaretPos(&p);
        printf(" set=%d:%ld,%ld", ok, p.x, p.y);
        memset(&gi, 0, sizeof gi);
        gi.cbSize = sizeof gi;
        GetGUIThreadInfo(GetCurrentThreadId(), &gi);
        printf(" gui=%lx,%s", (unsigned long)gi.flags, mo_who(gi.hwndCaret));
        mo_rect("rc", &gi.rcCaret);
        ok = ShowCaret(mo_top);
        GetGUIThreadInfo(GetCurrentThreadId(), &gi);
        printf(" show=%d gui=%lx", ok, (unsigned long)gi.flags);
        ok = ShowCaret(mo_top);
        ok2 = MO_ERR(ShowCaret(mo_kid1));
        printf(" twice=%d other=%d,%s", ok, ok2, mo_err());
        ok = HideCaret(NULL);
        ok2 = HideCaret(mo_top);
        printf(" hide=%d,%d", ok, ok2);
        ok = MO_ERR(HideCaret(mo_kid1));
        printf(",%d,%s", ok, mo_err());
        ok = MO_ERR(CreateCaret((HWND)0x1234, NULL, 2, 16));
        printf(" bad=%d,%s", ok, mo_err());
        ok = GetCaretPos(&p);
        printf(" kept=%d:%ld,%ld", ok, p.x, p.y);
        ok = MO_ERR(CreateCaret(mo_kid1, (HBITMAP)1, 3, 10));
        GetCaretPos(&p);
        printf(" replace=%d,%s:%ld,%ld", ok, mo_err(), p.x, p.y);
        ok = DestroyCaret();
        ok2 = MO_ERR(DestroyCaret());
        printf(" destroy=%d,%d,%s", ok, ok2, mo_err());
        GetCaretPos(&p);
        printf(" pos=%ld,%ld", p.x, p.y);
        CreateCaret(mo_top, NULL, 0, 0);
        SetCaretPos(1, 1);
        GetGUIThreadInfo(GetCurrentThreadId(), &gi);
        mo_rect("zero", &gi.rcCaret);
        DestroyCaret();
        printf("\n");
        ShowWindow(mo_kid1, SW_HIDE);
        ShowWindow(mo_kid2, SW_HIDE);
        mo_pump();
        dc = GetDC(mo_top);
        PatBlt(dc, 0, 0, 60, 60, WHITENESS);
        SetPixel(dc, 11, 12, RGB(255, 0, 0));
        CreateCaret(mo_top, NULL, 3, 5);
        SetCaretPos(10, 10);
        ShowCaret(mo_top);
        printf("Window/mo_caret_paint\tnow=%06lx,%06lx,%06lx", (unsigned long)GetPixel(dc, 10, 10), (unsigned long)GetPixel(dc, 11, 12), (unsigned long)GetPixel(dc, 13, 10));
        SetCaretPos(20, 10);
        printf(" moved=%06lx,%06lx", (unsigned long)GetPixel(dc, 10, 10), (unsigned long)GetPixel(dc, 20, 14));
        HideCaret(mo_top);
        printf(" hidden=%06lx,%06lx\n", (unsigned long)GetPixel(dc, 10, 10), (unsigned long)GetPixel(dc, 20, 14));
        DestroyCaret();
        ReleaseDC(mo_top, dc);
        ShowWindow(mo_kid1, SW_SHOWNA);
        ShowWindow(mo_kid2, SW_SHOWNA);
        mo_pump();
    }

    /* 盯鼠标：查、盯着、取消、窗口外面的马上说离开了 */
    {
        TRACKMOUSEEVENT t = {sizeof t, TME_QUERY, 0, 0};
        MSG m;
        ok = MO_ERR(TrackMouseEvent(&t));
        printf("Window/mo_track\tquery=%d,%s:%lx,%s,%lu", ok, mo_err(), (unsigned long)t.dwFlags, mo_who(t.hwndTrack), (unsigned long)t.dwHoverTime);
        t.cbSize = 8;
        ok = MO_ERR(TrackMouseEvent(&t));
        printf(" size=%d,%s", ok, mo_err());
        GetWindowRect(mo_top, &r);
        SetCursorPos(r.right + 60, r.bottom + 60);
        mo_pump();
        t.cbSize = sizeof t;
        t.dwFlags = TME_LEAVE;
        t.hwndTrack = mo_top;
        ok = MO_ERR(TrackMouseEvent(&t));
        printf(" leave=%d,%s", ok, mo_err());
        a = PeekMessageW(&m, NULL, WM_MOUSELEAVE, WM_MOUSELEAVE, PM_REMOVE);
        printf(" posted=%d,%s", a, a ? mo_who(m.hwnd) : "-");
        t.hwndTrack = (HWND)0x1234;
        ok = MO_ERR(TrackMouseEvent(&t));
        printf(" bad=%d,%s", ok, mo_err());
        t.hwndTrack = mo_top;
        t.dwFlags = 0x100;
        ok = MO_ERR(TrackMouseEvent(&t));
        printf(" flag=%d,%s\n", ok, mo_err());
        SetCursorPos(r.left + 200, r.top + 150);
        /* 光标真到了窗口上（收到 WM_MOUSEMOVE）再盯：系统把它送过来要一会儿 */
        for (i = 0, a = 0; i < 40 && !a; i++) {
            Sleep(5);
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
                if (m.message == WM_MOUSEMOVE && m.hwnd == mo_top) a = 1;
                DispatchMessageW(&m);
            }
        }
        t.dwFlags = TME_LEAVE | TME_HOVER;
        t.dwHoverTime = HOVER_DEFAULT;
        ok = TrackMouseEvent(&t);
        t.dwFlags = TME_QUERY;
        t.hwndTrack = NULL;
        TrackMouseEvent(&t);
        printf("Window/mo_track_in\ton=%d query=%lx,%s,%lu", ok, (unsigned long)t.dwFlags, mo_who(t.hwndTrack), (unsigned long)t.dwHoverTime);
        t.cbSize = sizeof t;
        t.dwFlags = TME_CANCEL | TME_HOVER;
        t.hwndTrack = mo_top;
        ok = TrackMouseEvent(&t);
        t.dwFlags = TME_QUERY;
        TrackMouseEvent(&t);
        printf(" cancel=%d,%lx", ok, (unsigned long)t.dwFlags);
        SetCursorPos(r.right + 60, r.bottom + 60);
        for (i = 0, a = 0; i < 40 && !a; i++) {
            Sleep(5);
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
                if (m.message == WM_MOUSELEAVE) a = 1, b = m.hwnd == mo_top, c = m.wParam == 0 && m.lParam == 0;
        }
        t.dwFlags = TME_QUERY;
        TrackMouseEvent(&t);
        printf(" left=%d,%d,%d after=%lx", a, a ? b : 0, a ? c : 0, (unsigned long)t.dwFlags);
        SetCursorPos(r.left + 200, r.top + 150);
        for (i = 0, a = 0; i < 40 && !a; i++) {
            Sleep(5);
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
                if (m.message == WM_MOUSEMOVE && m.hwnd == mo_top) a = 1;
                DispatchMessageW(&m);
            }
        }
        t.dwFlags = TME_HOVER;
        t.hwndTrack = mo_top;
        t.dwHoverTime = 30;
        TrackMouseEvent(&t);
        for (i = 0, a = 0; i < 60 && !a; i++) {
            Sleep(5);
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
                if (m.message == WM_MOUSEHOVER) a = 1, b = LOWORD(m.lParam), c = HIWORD(m.lParam);
        }
        ScreenToClient(mo_top, (POINT *)&r);
        printf(" hover=%d,%d,%d\n", a, a ? b - (200 + (int)r.left) : 0, a ? c - (150 + (int)r.top) : 0);
    }

    /* 改窗口类：样式、背景、过程、多出来的字节；答原来的；认不得的位置 */
    {
        ULONG_PTR old;
        HBRUSH br = CreateSolidBrush(RGB(1, 2, 3));
        old = MO_ERR(SetClassLongPtrW(mo_top, GCL_STYLE, CS_DBLCLKS | CS_HREDRAW));
        printf("Window/mo_class\tstyle=%llx,%s now=%lx", (unsigned long long)old, mo_err(), (unsigned long)GetClassLongW(mo_top, GCL_STYLE));
        old = SetClassLongPtrW(mo_top, GCLP_HBRBACKGROUND, (LONG_PTR)br);
        printf(" brush=%llx now=%d", (unsigned long long)old, GetClassLongPtrW(mo_top, GCLP_HBRBACKGROUND) == (ULONG_PTR)br);
        SetClassLongPtrW(mo_top, GCLP_HBRBACKGROUND, COLOR_WINDOW + 1);
        old = SetClassLongPtrW(mo_top, GCLP_WNDPROC, (LONG_PTR)DefWindowProcW);
        printf(" proc=%d now=%d", old == (ULONG_PTR)mo_proc, GetClassLongPtrW(mo_top, GCLP_WNDPROC) == (ULONG_PTR)DefWindowProcW);
        printf(" window=%d", GetWindowLongPtrW(mo_top, GWLP_WNDPROC) == (LONG_PTR)mo_proc);
        SetClassLongPtrW(mo_top, GCLP_WNDPROC, (LONG_PTR)mo_proc);
        old = SetClassLongPtrW(mo_top, GCLP_HCURSOR, 0);
        printf(" cursor=%d now=%llx", old == (ULONG_PTR)LoadCursorW(NULL, (LPCWSTR)IDC_ARROW), (unsigned long long)GetClassLongPtrW(mo_top, GCLP_HCURSOR));
        SetClassLongPtrW(mo_top, GCLP_HCURSOR, (LONG_PTR)LoadCursorW(NULL, (LPCWSTR)IDC_ARROW));
        old = SetClassLongPtrW(mo_top, GCLP_HICON, (LONG_PTR)LoadIconW(NULL, (LPCWSTR)IDI_APPLICATION));
        printf(" icon=%llx now=%d", (unsigned long long)old, GetClassLongPtrW(mo_top, GCLP_HICON) == (ULONG_PTR)LoadIconW(NULL, (LPCWSTR)IDI_APPLICATION));
        SetClassLongPtrW(mo_top, GCLP_HICON, 0);
        printf("\n");
        old = MO_ERR(SetClassLongPtrW(mo_top, 0, 0x1122334455667788LL));
        printf("Window/mo_class_extra\tset=%llx,%s get=%llx", (unsigned long long)old, mo_err(), (unsigned long long)GetClassLongPtrW(mo_top, 0));
        old = SetClassLongW(mo_top, 4, 0x99);
        printf(" long=%llx get=%llx", (unsigned long long)old, (unsigned long long)GetClassLongPtrW(mo_top, 0));
        old = SetClassWord(mo_top, 0, 0x7777);
        printf(" word=%llx get=%x", (unsigned long long)old, GetClassWord(mo_top, 0));
        old = MO_ERR(SetClassLongPtrW(mo_top, 12, 1));
        printf(" past=%llx,%s", (unsigned long long)old, mo_err());
        old = MO_ERR(GetClassLongPtrW(mo_top, 12));
        printf(" getpast=%llx,%s", (unsigned long long)old, mo_err());
        old = MO_ERR(SetClassLongPtrW(mo_top, -1, 1));
        printf(" neg=%llx,%s", (unsigned long long)old, mo_err());
        old = MO_ERR(SetClassLongPtrW(mo_top, GCL_CBWNDEXTRA, 24));
        printf(" wndextra=%llx,%s,%lx", (unsigned long long)old, mo_err(), (unsigned long)GetClassLongW(mo_top, GCL_CBWNDEXTRA));
        SetClassLongPtrW(mo_top, GCL_CBWNDEXTRA, 0);
        old = MO_ERR(SetClassLongPtrW(mo_top, GCL_CBCLSEXTRA, 24));
        printf(" clsextra=%llx,%s,%lx", (unsigned long long)old, mo_err(), (unsigned long)GetClassLongW(mo_top, GCL_CBCLSEXTRA));
        old = MO_ERR(SetClassLongPtrW((HWND)0x1234, GCL_STYLE, 0));
        printf(" bad=%llx,%s\n", (unsigned long long)old, mo_err());
        DeleteObject(br);
        SetClassLongPtrW(mo_top, GCL_STYLE, 0);
    }

    /* 从点找子窗口（父窗口客户区坐标）：都算、不算看不见的、禁用的、透明的；点在外面 */
    {
        POINT in1 = {20, 20}, both = {50, 40}, in2 = {90, 60}, none = {200, 100}, out = {-5, -5};
        POINT *pts[] = {&in1, &both, &in2, &none, &out};
        printf("Window/mo_from_point\t");
        for (i = 0; i < 5; i++) {
            printf("%s%s", i ? " " : "", mo_who(ChildWindowFromPoint(mo_top, *pts[i])));
            printf(",%s", mo_who(ChildWindowFromPointEx(mo_top, *pts[i], CWP_SKIPDISABLED)));
            printf(",%s", mo_who(ChildWindowFromPointEx(mo_top, *pts[i], CWP_SKIPTRANSPARENT)));
            printf(",%s", mo_who(RealChildWindowFromPoint(mo_top, *pts[i])));
        }
        ShowWindow(mo_kid1, SW_HIDE);
        printf(" hidden=%s,%s", mo_who(ChildWindowFromPoint(mo_top, in1)), mo_who(ChildWindowFromPointEx(mo_top, in1, CWP_SKIPINVISIBLE)));
        ShowWindow(mo_kid1, SW_SHOWNA);
        printf(" bad=%s,%s\n", mo_who(MO_ERR(ChildWindowFromPoint((HWND)0x1234, in1))), mo_err());
        mo_pump();
    }

    /* 激活、别的窗口、标题栏、WindowFromDC、锁住画、上回有输入是什么时候 */
    {
        TITLEBARINFO ti;
        LASTINPUTINFO li = {sizeof li, 0};
        HWND was;
        mo_pop = CreateWindowExW(0, name, L"pop", WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE, 300, 300, 200, 120, mo_top, NULL, wc.hInstance, NULL);
        mo_pump();
        mo_start();
        was = MO_ERR(SetActiveWindow(mo_top));
        printf("Window/mo_active\twas=%s,%s now=%s focus=%s msgs:%s\n", mo_who(was), mo_err(), mo_who(GetActiveWindow()), mo_who(GetFocus()), mo_stop());
        was = MO_ERR(SetActiveWindow(mo_top));
        printf("Window/mo_active_more\tsame=%s,%s", mo_who(was), mo_err());
        was = MO_ERR(SetActiveWindow(mo_kid1));
        printf(" kid=%s,%s,%s", mo_who(was), mo_err(), mo_who(GetActiveWindow()));
        was = MO_ERR(SetActiveWindow((HWND)0x1234));
        printf(" bad=%s,%s", mo_who(was), mo_err());
        was = MO_ERR(SetActiveWindow(NULL));
        printf(" null=%s,%s,%s", mo_who(was), mo_err(), mo_who(GetActiveWindow()));
        SetActiveWindow(mo_top);
        printf(" last_popup=%s\n", mo_who(GetLastActivePopup(mo_top)));
        memset(&ti, 0, sizeof ti);
        ti.cbSize = sizeof ti;
        ok = MO_ERR(GetTitleBarInfo(mo_top, &ti));
        GetWindowRect(mo_top, &r);
        OffsetRect(&ti.rcTitleBar, -r.left, -r.top);
        printf("Window/mo_titlebar\tok=%d,%s", ok, mo_err());
        mo_rect("rc", &ti.rcTitleBar);
        printf(" state=%lx,%lx,%lx,%lx,%lx,%lx", (unsigned long)ti.rgstate[0], (unsigned long)ti.rgstate[1], (unsigned long)ti.rgstate[2], (unsigned long)ti.rgstate[3], (unsigned long)ti.rgstate[4], (unsigned long)ti.rgstate[5]);
        ok = GetTitleBarInfo(mo_pop, &ti);
        printf(" pop=%d,%lx,%lx,%lx,%lx,%lx,%lx", ok, (unsigned long)ti.rgstate[0], (unsigned long)ti.rgstate[1], (unsigned long)ti.rgstate[2], (unsigned long)ti.rgstate[3], (unsigned long)ti.rgstate[4], (unsigned long)ti.rgstate[5]);
        ok = GetTitleBarInfo(mo_kid1, &ti);
        printf(" kid=%d,%lx", ok, (unsigned long)ti.rgstate[0]);
        ti.cbSize = 4;
        ok = MO_ERR(GetTitleBarInfo(mo_top, &ti));
        printf(" size=%d,%s\n", ok, mo_err());
        mo_start();
        ok = MO_ERR(ShowOwnedPopups(mo_top, FALSE));
        printf("Window/mo_owned\thide=%d,%s,%d msgs:%s", ok, mo_err(), IsWindowVisible(mo_pop), mo_stop());
        mo_start();
        ok = ShowOwnedPopups(mo_top, TRUE);
        printf(" show=%d,%d msgs:%s", ok, IsWindowVisible(mo_pop), mo_stop());
        ok = MO_ERR(ShowOwnedPopups((HWND)0x1234, TRUE));
        printf(" bad=%d,%s\n", ok, mo_err());
        dc = GetDC(mo_kid1);
        printf("Window/mo_from_dc\tkid=%s", mo_who(WindowFromDC(dc)));
        ReleaseDC(mo_kid1, dc);
        dc = GetWindowDC(mo_top);
        printf(" window=%s", mo_who(WindowFromDC(dc)));
        ReleaseDC(mo_top, dc);
        dc = GetDC(NULL);
        printf(" screen=%s", mo_who(WindowFromDC(dc)));
        ReleaseDC(NULL, dc);
        dc = CreateCompatibleDC(NULL);
        printf(" mem=%s", mo_who(WindowFromDC(dc)));
        DeleteDC(dc);
        printf(" bad=%s,%s\n", mo_who(MO_ERR(WindowFromDC((HDC)0x1234))), mo_err());
        ok = MO_ERR(LockWindowUpdate(mo_top));
        ok2 = LockWindowUpdate(mo_pop);
        printf("Window/mo_lock\tlock=%d second=%d", ok, ok2);
        ok = MO_ERR(LockWindowUpdate(NULL));
        printf(" unlock=%d,%s", ok, mo_err());
        ok = MO_ERR(LockWindowUpdate((HWND)0x1234));
        printf(" bad=%d,%s", ok, mo_err());
        ok = MO_ERR(GetLastInputInfo(&li));
        printf(" input=%d,%s,%d", ok, mo_err(), li.dwTime <= GetTickCount());
        li.cbSize = 4;
        ok = MO_ERR(GetLastInputInfo(&li));
        printf(" size=%d,%s\n", ok, mo_err());
        DestroyWindow(mo_pop);
        mo_pop = NULL;
        mo_pump();
    }

    /* 全局快捷键：登记、重的、去掉、线程的 */
    {
        INPUT in[4];
        MSG m;
        ok = MO_ERR(RegisterHotKey(mo_top, 7, MOD_CONTROL | MOD_ALT, VK_F11));
        printf("Window/mo_hotkey\treg=%d,%s", ok, mo_err());
        ok = MO_ERR(RegisterHotKey(mo_top, 8, MOD_CONTROL | MOD_ALT, VK_F11));
        printf(" dup=%d,%s", ok, mo_err());
        ok = MO_ERR(RegisterHotKey(mo_top, 7, MOD_CONTROL | MOD_SHIFT, VK_F11));
        printf(" same_id=%d,%s", ok, mo_err());
        memset(in, 0, sizeof in);
        for (i = 0; i < 4; i++) in[i].type = INPUT_KEYBOARD;
        in[0].ki.wVk = in[3].ki.wVk = VK_CONTROL;
        in[1].ki.wVk = in[2].ki.wVk = VK_F11;
        in[2].ki.dwFlags = in[3].ki.dwFlags = KEYEVENTF_KEYUP;
        ok = RegisterHotKey(mo_top, 9, MOD_CONTROL, VK_F11);
        SendInput(4, in, sizeof in[0]);
        Sleep(30);
        printf(" ctrl=%d keys=", ok);
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
            if (m.message == WM_HOTKEY || m.message == WM_KEYDOWN || m.message == WM_KEYUP) printf("%s:%04x(%llx,%llx) ", mo_who(m.hwnd), m.message, (unsigned long long)m.wParam, (unsigned long long)(m.message == WM_HOTKEY ? m.lParam : 0));
        ok = UnregisterHotKey(mo_top, 7);
        ok2 = MO_ERR(UnregisterHotKey(mo_top, 77));
        printf(" unreg=%d missing=%d,%s", ok, ok2, mo_err());
        UnregisterHotKey(mo_top, 8);
        UnregisterHotKey(mo_top, 9);
        ok = MO_ERR(RegisterHotKey(NULL, 5, 0, VK_F9));
        printf(" thread=%d,%s", ok, mo_err());
        ok = UnregisterHotKey(NULL, 5);
        ok2 = MO_ERR(RegisterHotKey((HWND)0x1234, 5, 0, VK_F9));
        printf(",%d bad=%d,%s\n", ok, ok2, mo_err());
        mo_pump();
    }

    /* 挂事件：自己进程的窗口建、显示、换标题、焦点、藏、毁，过一会儿在收消息的时候叫到 */
    {
        HWINEVENTHOOK h = MO_ERR(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, mo_event, GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_OUTOFCONTEXT));
        HWND keep = mo_kid1;
        printf("Window/mo_event\thook=%d,%s", h != NULL, mo_err());
        mo_start();
        mo_on = 0;
        mo_kid1 = CreateWindowExW(0, kid, L"ev", WS_CHILD, 150, 10, 30, 20, mo_top, NULL, wc.hInstance, NULL);
        ShowWindow(mo_kid1, SW_SHOWNA);
        SetWindowTextW(mo_kid1, L"other");
        SetWindowPos(mo_kid1, NULL, 151, 11, 30, 20, SWP_NOZORDER | SWP_NOACTIVATE);
        SetFocus(mo_kid1);
        EnableWindow(mo_kid1, FALSE);
        NotifyWinEvent(EVENT_OBJECT_VALUECHANGE, mo_kid1, OBJID_CLIENT, 3);
        printf(" before=%d", (int)mo_used);
        mo_pump();
        printf(" seen:%s", mo_used ? mo_log : " -");
        mo_used = 0;
        mo_log[0] = 0;
        ShowWindow(mo_kid1, SW_HIDE);
        DestroyWindow(mo_kid1);
        mo_pump();
        printf(" gone:%s", mo_used ? mo_log : " -");
        ok = UnhookWinEvent(h);
        ok2 = MO_ERR(UnhookWinEvent(h));
        printf(" unhook=%d,%d,%s", ok, ok2, mo_err());
        h = MO_ERR(SetWinEventHook(5, 4, NULL, mo_event, 0, 0, WINEVENT_OUTOFCONTEXT));
        printf(" order=%d,%s", h != NULL, mo_err());
        h = MO_ERR(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, mo_event, 0, 0, WINEVENT_INCONTEXT));
        printf(" nomod=%d,%s", h != NULL, mo_err());
        h = MO_ERR(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, NULL, 0, 0, WINEVENT_OUTOFCONTEXT));
        printf(" noproc=%d,%s\n", h != NULL, mo_err());
        mo_kid1 = keep;
        SetFocus(mo_top);
        mo_pump();
    }

    /* 别的线程的输入接过来：焦点两边看到的一样 */
    {
        HANDLE t[5];
        DWORD id;
        memset(t, 0, sizeof t);
        t[2] = CreateEventW(NULL, FALSE, FALSE, NULL);
        t[3] = CreateEventW(NULL, FALSE, FALSE, NULL);
        SetFocus(mo_top);
        t[0] = CreateThread(NULL, 0, mo_thread, t, 0, &id);
        WaitForSingleObject(t[2], 5000);
        printf("Window/mo_attach\talone=%s", mo_who((HWND)t[1]));
        ok = MO_ERR(AttachThreadInput(id, GetCurrentThreadId(), TRUE));
        printf(" on=%d,%s", ok, mo_err());
        SetEvent(t[3]);
        WaitForSingleObject(t[2], 5000);
        printf(" focus=%s active=%s", mo_who((HWND)t[1]), mo_who((HWND)t[4]));
        ok = MO_ERR(AttachThreadInput(id, GetCurrentThreadId(), FALSE));
        printf(" off=%d,%s", ok, mo_err());
        ok = MO_ERR(AttachThreadInput(id, GetCurrentThreadId(), FALSE));
        printf(" again=%d,%s", ok, mo_err());
        ok = MO_ERR(AttachThreadInput(GetCurrentThreadId(), GetCurrentThreadId(), TRUE));
        printf(" self=%d,%s", ok, mo_err());
        ok = MO_ERR(AttachThreadInput(4, GetCurrentThreadId(), TRUE));
        printf(" bad=%d,%s\n", ok, mo_err());
        SetEvent(t[3]);
        WaitForSingleObject(t[0], 5000);
        CloseHandle(t[0]);
        CloseHandle(t[2]);
        CloseHandle(t[3]);
    }

    /* 窗口的属性一个个数出来；帮助号；挡截屏；菜单的几样 */
    {
        DWORD aff = 99;
        SetPropW(mo_top, L"KeainieA", (HANDLE)0x11);
        SetPropW(mo_top, L"KeainieB", (HANDLE)0x22);
        mo_start();
        mo_on = 0;
        a = EnumPropsExW(mo_top, mo_prop, 5);
        printf("Window/mo_props\tret=%d both=%d,%d", a, strstr(mo_log, "KeainieA=11,5") != NULL, strstr(mo_log, "KeainieB=22,5") != NULL);
        RemovePropW(mo_top, L"KeainieA");
        RemovePropW(mo_top, L"KeainieB");
        a = MO_ERR(EnumPropsExW((HWND)0x1234, mo_prop, 5));
        printf(" bad=%d", a);
        ok = SetWindowContextHelpId(mo_top, 0x4321);
        printf(" help=%d,%lx", ok, (unsigned long)GetWindowContextHelpId(mo_top));
        ok = GetWindowDisplayAffinity(mo_top, &aff);
        printf(" affinity=%d,%lu\n", ok, (unsigned long)aff);
    }
    {
        HMENU menu = CreateMenu(), sub = CreatePopupMenu();
        MENUINFO mi = {sizeof mi, 0, 0, 0, 0, 0, 0};
        POINT p;
        AppendMenuW(sub, MF_STRING, 11, L"x");
        AppendMenuW(menu, MF_POPUP, (UINT_PTR)sub, L"File");
        AppendMenuW(menu, MF_STRING, 12, L"Edit");
        SetMenu(mo_top, menu);
        mi.fMask = MIM_STYLE | MIM_MENUDATA | MIM_HELPID | MIM_MAXHEIGHT;
        mi.dwStyle = MNS_NOTIFYBYPOS;
        mi.dwMenuData = 0x77;
        mi.dwContextHelpID = 5;
        mi.cyMax = 300;
        ok = MO_ERR(SetMenuInfo(menu, &mi));
        printf("Window/mo_menu\tset=%d,%s", ok, mo_err());
        memset(&mi, 0, sizeof mi);
        mi.cbSize = sizeof mi;
        mi.fMask = MIM_STYLE | MIM_MENUDATA | MIM_HELPID | MIM_MAXHEIGHT | MIM_BACKGROUND;
        ok = GetMenuInfo(menu, &mi);
        printf(" get=%d,%lx,%llx,%lu,%u,%d", ok, (unsigned long)mi.dwStyle, (unsigned long long)mi.dwMenuData, (unsigned long)mi.dwContextHelpID, mi.cyMax, mi.hbrBack != NULL);
        ok = SetMenuContextHelpId(menu, 9);
        printf(" help=%d,%lu", ok, (unsigned long)GetMenuContextHelpId(menu));
        GetMenuItemRect(mo_top, menu, 1, &r);
        p.x = r.left + 2;
        p.y = r.top + 2;
        printf(" from=%d", MenuItemFromPoint(mo_top, menu, p));
        p.y += 300;
        printf(",%d", MenuItemFromPoint(mo_top, menu, p));
        a = MO_ERR(HiliteMenuItem(mo_top, menu, 1, MF_BYPOSITION | MF_HILITE));
        printf(" hilite=%d,%s,%x", a, mo_err(), GetMenuState(menu, 1, MF_BYPOSITION));
        a = HiliteMenuItem(mo_top, menu, 12, MF_BYCOMMAND | MF_UNHILITE);
        printf(" off=%d,%x", a, GetMenuState(menu, 1, MF_BYPOSITION));
        a = MO_ERR(HiliteMenuItem(mo_top, menu, 77, MF_BYCOMMAND | MF_HILITE));
        printf(" missing=%d,%s\n", a, mo_err());
        SetMenu(mo_top, NULL);
        DestroyMenu(menu);
        mo_pump();
    }

    /* 桌面、窗口站：数名字、开默认的、自己建、关、换线程的 */
    {
        HDESK d, mine, was = GetThreadDesktop(GetCurrentThreadId());
        HWINSTA ws, now = GetProcessWindowStation();
        WCHAR nm[64];
        DWORD need;
        mo_start();
        mo_on = 0;
        ok = EnumDesktopsW(now, mo_name, 0);
        printf("Window/mo_desktop\tenum=%d default=%d", ok, strstr(mo_log, "Default") != NULL);
        d = MO_ERR(OpenDesktopW(L"Default", 0, FALSE, GENERIC_READ));
        printf(" open=%d,%s", d != NULL, mo_err());
        ok = CloseDesktop(d);
        printf(" close=%d", ok);
        d = MO_ERR(OpenDesktopW(L"KeainieNone", 0, FALSE, GENERIC_READ));
        printf(" none=%d,%s", d != NULL, mo_err());
        d = MO_ERR(OpenInputDesktop(0, FALSE, GENERIC_READ));
        nm[0] = 0;
        if (d) GetUserObjectInformationW(d, UOI_NAME, nm, sizeof nm, &need);
        printf(" input=%d,%ls", d != NULL, nm);
        if (d) CloseDesktop(d);
        ok = MO_ERR(CloseDesktop(was));
        printf(" inuse=%d,%s", ok, mo_err());
        ok = MO_ERR(CloseDesktop((HDESK)0x1234));
        printf(" bad=%d,%s", ok, mo_err());
        mine = MO_ERR(CreateDesktopW(L"KeainieDesk", NULL, NULL, 0, GENERIC_ALL, NULL));
        printf(" create=%d,%s", mine != NULL, mo_err());
        nm[0] = 0;
        if (mine) GetUserObjectInformationW(mine, UOI_NAME, nm, sizeof nm, &need);
        printf(",%ls", nm);
        ok = MO_ERR(SetThreadDesktop(mine));
        printf(" set=%d,%s", ok, mo_err());
        ok = MO_ERR(SetThreadDesktop(was));
        printf(" same=%d,%s", ok, mo_err());
        printf(" close=%d\n", mine ? CloseDesktop(mine) : -1);
        mo_used = 0;
        mo_log[0] = 0;
        ok = EnumWindowStationsW(mo_name, 0);
        printf("Window/mo_station\tenum=%d winsta0=%d", ok, strstr(mo_log, "WinSta0") != NULL);
        ws = MO_ERR(OpenWindowStationW(L"WinSta0", FALSE, WINSTA_ENUMDESKTOPS));
        printf(" open=%d,%s", ws != NULL, mo_err());
        if (ws) printf(" close=%d", CloseWindowStation(ws));
        ws = MO_ERR(OpenWindowStationW(L"KeainieNone", FALSE, WINSTA_ENUMDESKTOPS));
        printf(" none=%d,%s", ws != NULL, mo_err());
        ws = MO_ERR(CreateWindowStationW(L"KeainieSta", 0, GENERIC_ALL, NULL));
        printf(" create=%d,%s", ws != NULL, mo_err());
        nm[0] = 0;
        if (ws) GetUserObjectInformationW(ws, UOI_NAME, nm, sizeof nm, &need);
        printf(",%ls", nm);
        if (ws) {
            ok = MO_ERR(SetProcessWindowStation(ws));
            printf(" set=%d,%s", ok, mo_err());
            printf(",%d", GetProcessWindowStation() == ws);
            SetProcessWindowStation(now);
            printf(" close=%d", CloseWindowStation(ws));
        }
        ws = MO_ERR(CreateWindowStationW(NULL, 0, GENERIC_ALL, NULL));
        printf(" unnamed=%d,%s", ws != NULL, mo_err());
        if (ws) CloseWindowStation(ws);
        ok = MO_ERR(CloseWindowStation(now));
        printf(" inuse=%d,%s\n", ok, mo_err());
    }

    /* 零碎的：键盘布局、鼠标当指针、默认的排版方向、系统颜色、响一声、DragDetect */
    {
        HKL cur = GetKeyboardLayout(0), old;
        DWORD layout = 99;
        INT which[1] = {COLOR_HIGHLIGHT};
        COLORREF set[1] = {RGB(1, 2, 3)}, before = GetSysColor(COLOR_HIGHLIGHT);
        BYTE keys[256];
        old = MO_ERR(ActivateKeyboardLayout(cur, 0));
        printf("Window/mo_misc\tlayout=%d,%s", old == cur, mo_err());
        old = MO_ERR(ActivateKeyboardLayout((HKL)0x12345678, 0));
        printf(" badlayout=%d,%s", old != NULL, mo_err());
        ok = GetProcessDefaultLayout(&layout);
        printf(" dir=%d,%lu", ok, (unsigned long)layout);
        mo_start();
        ok = SetSysColors(1, which, set);
        printf(" color=%d,%06lx", ok, (unsigned long)GetSysColor(COLOR_HIGHLIGHT));
        set[0] = before;
        SetSysColors(1, which, set);
        mo_stop();
        printf(",%d", strstr(mo_log, "t:0015(0,0)") != NULL);
        memset(keys, 0, sizeof keys);
        keys['Q'] = 0x80;
        keys[VK_CAPITAL] = 1;
        ok = SetKeyboardState(keys);
        printf(" keys=%d,%x,%x", ok, (unsigned)GetKeyState('Q') & 0xffff, (unsigned)GetKeyState(VK_CAPITAL) & 0xffff);
        memset(keys, 0, sizeof keys);
        SetKeyboardState(keys);
        printf(" beep=%d", MessageBeep(MB_OK));
        printf(" wait=%d", (PostMessageW(mo_top, WM_USER, 0, 0), WaitMessage()));
        mo_pump();
        printf("\n");
    }

    /* 印一个窗口到内存里 */
    {
        HDC m;
        HBITMAP bm;
        HGDIOBJ was;
        dc = GetDC(NULL);
        m = CreateCompatibleDC(dc);
        bm = CreateCompatibleBitmap(dc, 340, 260);
        was = SelectObject(m, bm);
        mo_start();
        ok = MO_ERR(PrintWindow(mo_kid1, m, 0));
        printf("Window/mo_print\tret=%d,%s msgs:", ok, mo_err());
        mo_stop();
        printf("%d%d%d", strstr(mo_log, "k1:0317") != NULL, strstr(mo_log, "k1:0318") != NULL, strstr(mo_log, "k1:000f") != NULL);
        ok = MO_ERR(PrintWindow((HWND)0x1234, m, 0));
        printf(" bad=%d,%s\n", ok, mo_err());
        SelectObject(m, was);
        DeleteObject(bm);
        DeleteDC(m);
        ReleaseDC(NULL, dc);
    }

    DestroyWindow(mo_top);
    mo_pump();
    UnregisterClassW(name, wc.hInstance);
    UnregisterClassW(kid, wc.hInstance);
    DeleteObject(g);
}
