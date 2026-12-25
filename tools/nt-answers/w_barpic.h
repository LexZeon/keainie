/* SPDX-License-Identifier: MIT
 * 菜单栏上的图（文档「MENUITEMINFOW」的 hbmpItem、MFT_RIGHTJUSTIFY，「AppendMenuW」的 MF_BITMAP，「WM_MEASUREITEM」「WM_DRAWITEM」
 * 「GetMenuItemRect」）：带图的项多宽、图画在哪，系统的小图，靠右的项，MDI 子窗口最大化时菜单栏上多出来的四项。
 * 用 w_menutall.h 的 mt_log 和 w_menubar.h 的 bar_*。window.c 的后半卷调 probe_barpic()、probe_barlate()、probe_barmdi()。 */
static HWND bp_window;
static HMENU bp_bar;
static int bp_on, bp_high = 12;
static HBRUSH bp_blue;

static LRESULT CALLBACK bp_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_MEASUREITEM) {
        MEASUREITEMSTRUCT *i = (MEASUREITEMSTRUCT *)lp;
        if (bp_on) mt_log("measure:%u,%u,%u", i->itemID, i->itemWidth, i->itemHeight);
        i->itemWidth = 30; i->itemHeight = (UINT)bp_high;
        return TRUE;
    }
    if (m == WM_DRAWITEM) {
        DRAWITEMSTRUCT *i = (DRAWITEMSTRUCT *)lp;
        RECT r = {0}, win;
        POINT o = {0, 0};
        GetWindowRect(w, &win); GetMenuItemRect(w, bp_bar, 0, &r); GetViewportOrgEx(i->hDC, &o);
        if (bp_on) mt_log("draw:%u,a%x,s%x,at=%ld,%ld,%ldx%ld o=%ld,%ld dc=%s,%lu", i->itemID, i->itemAction, i->itemState, i->rcItem.left - (r.left - win.left), i->rcItem.top - (r.top - win.top),
                          i->rcItem.right - i->rcItem.left, i->rcItem.bottom - i->rcItem.top, o.x, o.y, WindowFromDC(i->hDC) == w ? "w" : WindowFromDC(i->hDC) ? "x" : "0", GetObjectType(i->hDC));
        if (bp_on) FillRect(i->hDC, &i->rcItem, bp_blue);
        return TRUE;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static HWND bp_open(HMENU bar)
{
    WNDCLASSW wc = {0};
    HWND w;
    wc.lpfnWndProc = bp_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieBarPic"; wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassW(&wc);
    w = CreateWindowW(wc.lpszClassName, L"bar", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 120, 500, 220, NULL, bar, wc.hInstance, NULL);
    SetForegroundWindow(w); bar_pump(80);
    return w;
}

/* 全是一种颜色的 32 位图 */
static HBITMAP bp_picture(int w, int h, DWORD color)
{
    BITMAPINFO b = {0};
    DWORD *p;
    HBITMAP made;
    int i;
    b.bmiHeader.biSize = sizeof(b.bmiHeader); b.bmiHeader.biWidth = w; b.bmiHeader.biHeight = h; b.bmiHeader.biPlanes = 1; b.bmiHeader.biBitCount = 32;
    made = CreateDIBSection(NULL, &b, DIB_RGB_COLORS, (void **)&p, NULL, 0);
    for (i = 0; i < w * h; i++) p[i] = color;
    return made;
}

/* 整个是蓝的小图标 */
static HICON bp_icon(void)
{
    ICONINFO i = {0};
    HICON made;
    i.fIcon = TRUE; i.hbmColor = bp_picture(16, 16, 0xff0000ff); i.hbmMask = CreateBitmap(16, 16, 1, 1, NULL);
    made = CreateIconIndirect(&i); DeleteObject(i.hbmColor); DeleteObject(i.hbmMask);
    return made;
}

static int bp_width(const WCHAR *text)
{
    NONCLIENTMETRICSW n;
    HFONT f, old;
    HDC dc = GetDC(NULL);
    SIZE s = {0, 0};
    n.cbSize = sizeof(n); SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof(n), &n, 0);
    f = CreateFontIndirectW(&n.lfMenuFont); old = SelectObject(dc, f);
    GetTextExtentPoint32W(dc, text, lstrlenW(text), &s);
    SelectObject(dc, old); DeleteObject(f); ReleaseDC(NULL, dc);
    return s.cx;
}

/* 第 i 项多宽（减掉 less）、多高，里头蓝的点、比底色深的点各从哪儿到哪儿（项的左上角起），dots 是 1 一个个点打出来，是 2 只说很深的点从哪儿到哪儿（系统的小图边上淡的点，每版字体都不大一样） */
static void bp_item(HWND w, HMENU bar, int i, int less, int dots)
{
    RECT r = {0}, blue = {9999, 9999, -1, -1}, dark = blue, deep = blue;
    HDC screen = GetDC(NULL), mem = CreateCompatibleDC(screen);
    HBITMAP bits, old;
    COLORREF back, first = 0;
    int x, y, wide, high, done = GetMenuItemRect(w, bar, (UINT)i, &r);
    wide = r.right - r.left; high = r.bottom - r.top;
    mt_log("%d:%d,%dx%d", i, done, wide - less, high);
    if (wide <= 0 || high <= 0) return;
    bits = CreateCompatibleBitmap(screen, wide, high); old = SelectObject(mem, bits);
    BitBlt(mem, 0, 0, wide, high, screen, r.left, r.top, SRCCOPY);
    back = GetPixel(mem, 0, 1);
    for (y = 0; y < high; y++) {
        char row[80];
        for (x = 0; x < wide; x++) {
            COLORREF c = GetPixel(mem, x, y);
            RECT *at = GetBValue(c) > GetRValue(c) + 90 && GetRValue(c) == GetGValue(c) ? &blue : &dark;
            if (x < 79) row[x] = c == back || (c & 0xff) > 0xf0 ? '.' : (c & 0xff) > 0xc8 ? '-' : (c & 0xff) > 0x80 ? '+' : '#';
            if (c == back || y == high - 1) continue; /* 最底下一行是菜单栏的底线 */
            if (at == &blue && at->right < 0) first = c;
            if (x < at->left) at->left = x;
            if (x > at->right) at->right = x;
            if (y < at->top) at->top = y;
            if (y > at->bottom) at->bottom = y;
        }
        for (x = 0; x < wide && x < 79; x++) if (row[x] == '#') { deep.left = min(deep.left, x); deep.right = max(deep.right, x); deep.top = min(deep.top, y); deep.bottom = y; }
        row[wide < 79 ? wide : 79] = 0;
        if (dots == 1) mt_log("%s", row);
    }
    if (blue.right >= 0 && bp_on) mt_log("pic=%ld,%ld", blue.left, blue.top); /* 自己画的画到哪儿为止真 Windows 说不清 */
    else if (blue.right >= 0) mt_log("pic=%ld,%ld,%ld,%ld:%06lx", blue.left, blue.top, blue.right, blue.bottom, first);
    if (dots == 2) mt_log("deep=%ld,%ld,%ld,%ld", deep.left, deep.top, deep.right, deep.bottom);
    if (!dots && !less && dark.right >= 0) mt_log("ink=%ld,%ld,%ld,%ld", dark.left, dark.top, dark.right, dark.bottom);
    SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem); ReleaseDC(NULL, screen);
}

static void bp_set(HMENU m, int at, HBITMAP p, ULONG_PTR data)
{
    MENUITEMINFOW i = {0};
    i.cbSize = sizeof(i); i.fMask = MIIM_BITMAP | MIIM_DATA; i.hbmpItem = p; i.dwItemData = data; SetMenuItemInfoW(m, (UINT)at, TRUE, &i);
}

/* 菜单栏的颜色：空着的地方从上到下哪一行换成什么，头一项左上角斜着六个点、上边、左边、下边、字最深的颜色 */
static int bp_looks;
static void bp_look(HWND w)
{
    RECT r, bar;
    MENUBARINFO info = {0};
    HDC screen = GetDC(NULL), mem = CreateCompatibleDC(screen);
    HBITMAP bits, old;
    COLORREF c = 0, now, dark = 0xffffff;
    int x, y, wide, high;
    info.cbSize = sizeof(info); GetMenuBarInfo(w, OBJID_MENU, 0, &info); bar = info.rcBar; GetMenuItemRect(w, bp_bar, 0, &r);
    wide = r.right - r.left; high = r.bottom - r.top;
    bits = CreateCompatibleBitmap(screen, wide + 1, high + 3); old = SelectObject(mem, bits);
    BitBlt(mem, 0, 0, wide, high, screen, r.left, r.top, SRCCOPY); BitBlt(mem, wide, 0, 1, high + 3, screen, bar.right - 20, bar.top, SRCCOPY); ReleaseDC(NULL, screen);
    for (y = 0; y < high + 3; y++) { now = GetPixel(mem, wide, y); if (!y || now != c) mt_log("%d:%06lx", y, now); c = now; }
    mt_log("item");
    for (x = 0; x < 6; x++) mt_log("%06lx", GetPixel(mem, x, x));
    mt_log("%06lx %06lx %06lx |", GetPixel(mem, 4, 0), GetPixel(mem, 0, 9), GetPixel(mem, 4, high - 1));
    for (y = 3; y < high - 3; y++) for (x = 5; x < wide - 5; x++) { c = GetPixel(mem, x, y); if ((c & 0xff) < (dark & 0xff)) dark = c; }
    mt_log("text=%06lx", dark);
    SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem);
}
static void CALLBACK bp_lit(HWND w, UINT m, UINT_PTR id, DWORD t)
{
    (void)m; (void)t;
    if (bp_looks++ < 2) return;
    KillTimer(w, id); bp_look(w); EndMenu();
}
static void probe_barlook(void)
{
    static const char *names[] = {"plain", "gray", "f10", "open", "classic", "classic_f10", "classic_open"};
    HMENU sub = CreatePopupMenu();
    HWND w;
    int k;
    AppendMenuW(sub, MF_STRING, 5, L"Open"); bp_bar = CreateMenu(); AppendMenuW(bp_bar, MF_POPUP, (UINT_PTR)sub, L"&HHHH");
    w = bp_open(bp_bar); SetCursorPos(5, 5); bar_pump(60); mt_text[0] = 0;
    for (k = 0; k < 7; k++) {
        if (k == 1 || k == 2) { EnableMenuItem(bp_bar, 0, MF_BYPOSITION | (k == 1 ? MF_GRAYED : MF_ENABLED)); DrawMenuBar(w); bar_pump(50); }
        if (k == 4) { AppendMenuW(bp_bar, MF_OWNERDRAW, 9, L"x"); DrawMenuBar(w); bar_pump(50); }
        if (k == 0 || k == 1 || k == 4) bp_look(w);
        else { bp_looks = 0; SetTimer(w, 7, 60, bp_lit); SendMessageW(w, WM_SYSCOMMAND, SC_KEYMENU, k == 3 || k == 6 ? 'h' : 0); KillTimer(w, 7); bar_pump(30); }
        printf("Window/barlook_%s\t%s\n", names[k], mt_text); mt_text[0] = 0;
    }
    DestroyWindow(w); bar_pump(20);
}

static void probe_barpic(void)
{
    static const struct { const char *name; int w, h; } sizes[] = {{"16", 16, 16}, {"8", 8, 8}, {"40x30", 40, 30}};
    HWND w;
    HMENU bar;
    RECT c, win;
    POINT o = {0, 0};
    char name[60];
    int k, step;
    for (k = 0; k < 3; k++) for (step = 0; step < 2; step++) {
        HBITMAP p = bp_picture(sizes[k].w, sizes[k].h, 0xff0000ff);
        bp_bar = bar = CreateMenu();
        if (step) { AppendMenuW(bar, MF_STRING, 1, L"HHHH"); bp_set(bar, 0, p, 0); } else AppendMenuW(bar, MF_BITMAP, 1, (LPCWSTR)p);
        AppendMenuW(bar, MF_STRING, 2, L"HHHH");
        w = bp_open(bar); SetCursorPos(5, 5); bar_pump(50);
        GetWindowRect(w, &win); GetClientRect(w, &c); ClientToScreen(w, &o);
        bp_item(w, bar, 0, step ? bp_width(L"HHHH") : 0, 0); bp_item(w, bar, 1, bp_width(L"HHHH"), 0);
        mt_log("client=%ld", o.y - win.top);
        EnableMenuItem(bar, 0, MF_BYPOSITION | MF_GRAYED); DrawMenuBar(w); bar_pump(50); mt_log("gray"); bp_item(w, bar, 0, step ? bp_width(L"HHHH") : 0, 0);
        DestroyWindow(w); bar_pump(20); DeleteObject(p); o.x = o.y = 0;
        sprintf(name, "pic_%s%s", sizes[k].name, step ? "_text" : ""); printf("Window/bar%s\t%s\n", name, mt_text); mt_text[0] = 0;
    }
    /* 系统的小图：HBMMENU_SYSTEM 到 HBMMENU_POPUP_MINIMIZE */
    for (k = 1; k <= 11; k++) {
        bp_bar = bar = CreateMenu();
        AppendMenuW(bar, MF_BITMAP, 1, (LPCWSTR)(ULONG_PTR)k);
        w = bp_open(bar); if (k == 1) { bp_set(bar, 0, HBMMENU_SYSTEM, (ULONG_PTR)w); DrawMenuBar(w); }
        SetCursorPos(5, 5); bar_pump(80); bp_item(w, bar, 0, k == 1 ? 14 : 0, k > 1 ? 2 : 0);
        DestroyWindow(w); bar_pump(20);
        printf("Window/barpic_system_%d\t%s\n", k, mt_text); mt_text[0] = 0;
    }
    /* 照 MDI 那样自己加的：先加的在哪儿；后加的普通项插到它们前面吗；四个小图各多大 */
    {
        static const struct { UINT id; ULONG_PTR pic; } add[] = {{SC_CLOSE, 5}, {SC_RESTORE, 2}, {SC_MINIMIZE, 3}, {40, 0}, {41, 10}, {42, 7}};
        bp_bar = bar = CreateMenu(); AppendMenuW(bar, MF_STRING, 1, L"HH");
        for (k = 0; k < 6; k++) {
            if (add[k].pic) AppendMenuW(bar, MF_BITMAP | MF_HELP, add[k].id, (LPCWSTR)add[k].pic); else AppendMenuW(bar, MF_STRING, add[k].id, L"HH");
            for (step = 0; step < GetMenuItemCount(bar); step++) mt_log("%x", GetMenuItemID(bar, step));
            mt_log("|");
        }
        InsertMenuW(bar, 0, MF_BYPOSITION | MF_BITMAP, 43, (LPCWSTR)HBMMENU_SYSTEM); AppendMenuW(bar, MF_STRING, 44, L"HH"); InsertMenuW(bar, 5, MF_BYPOSITION | MF_STRING, 45, L"HH");
        for (step = 0; step < GetMenuItemCount(bar); step++) mt_log("%x", GetMenuItemID(bar, step));
        InsertMenuW(bar, 1, MF_BYPOSITION | MF_STRING, 46, L"HH"); mt_log("|"); /* 图标后面 */
        for (step = 0; step < GetMenuItemCount(bar); step++) mt_log("%x", GetMenuItemID(bar, step));
        printf("Window/barpic_magic\t%s\n", mt_text); mt_text[0] = 0;
        DeleteMenu(bar, 41, MF_BYCOMMAND); DeleteMenu(bar, 42, MF_BYCOMMAND); DeleteMenu(bar, 43, MF_BYCOMMAND); DeleteMenu(bar, 44, MF_BYCOMMAND); DeleteMenu(bar, 45, MF_BYCOMMAND); DeleteMenu(bar, 46, MF_BYCOMMAND); DeleteMenu(bar, 40, MF_BYCOMMAND);
        w = bp_open(bar); SetCursorPos(5, 5); bar_pump(80);
        for (step = 1; step < 4; step++) { bp_item(w, bar, step, 0, 2); mt_log("|"); }
        DestroyWindow(w); bar_pump(20);
        printf("Window/barpic_mdi_like\t%s\n", mt_text); mt_text[0] = 0;
    }
    /* 靠右的（MFT_RIGHTJUSTIFY）：它和它后面的都靠右 */
    {
        RECT r, last;
        MENUBARINFO info = {0};
        bp_bar = bar = CreateMenu();
        AppendMenuW(bar, MF_STRING, 1, L"One"); AppendMenuW(bar, MF_STRING | MF_HELP, 2, L"HHHH"); AppendMenuW(bar, MF_STRING, 3, L"HH"); AppendMenuW(bar, MF_STRING | MF_HELP, 4, L"H");
        w = bp_open(bar); info.cbSize = sizeof(info); GetMenuBarInfo(w, OBJID_MENU, 0, &info);
        last = info.rcBar;
        for (k = 0; k < 4; k++) { GetMenuItemRect(w, bar, (UINT)k, &r); mt_log("%d:%s%s", k, r.left == last.right ? "next" : r.left == info.rcBar.left ? "start" : "gap", r.right == info.rcBar.right ? ",end" : ""); last = r; }
        DestroyWindow(w); bar_pump(20);
        printf("Window/barpic_right\t%s\n", mt_text); mt_text[0] = 0;
    }
    /* 自己画的图：头一项，前面有一项的，高的 */
    for (k = 0; k < 3; k++) {
        static const char *kinds[] = {"", "_second", "_tall"};
        int at = k == 1;
        bp_high = k == 2 ? 30 : 12;
        bp_bar = bar = CreateMenu(); if (at) AppendMenuW(bar, MF_BITMAP, 1, (LPCWSTR)HBMMENU_POPUP_MINIMIZE);
        AppendMenuW(bar, MF_STRING, 1, L"HHHH"); bp_set(bar, at, HBMMENU_CALLBACK, 5);
        bp_blue = CreateSolidBrush(RGB(0, 0, 255)); bp_on = 1; w = bp_open(bar); mt_text[0] = 0; if (at) bp_item(w, bar, 0, 14, 0); bp_item(w, bar, at, bp_width(L"HHHH"), 0); RedrawWindow(w, NULL, NULL, RDW_INVALIDATE | RDW_FRAME | RDW_UPDATENOW); bar_pump(50); bp_on = 0;
        DestroyWindow(w); bar_pump(20); DeleteObject(bp_blue);
        printf("Window/barpic_callback%s\t%s\n", kinds[k], mt_text); mt_text[0] = 0;
    }
}

/* 窗口开着以后菜单栏的高矮变了再 DrawMenuBar（文档「DrawMenuBar」）：客户区跟不跟着让、收到哪些消息、有没有要重画的 */
static int bl_on;
static LRESULT CALLBACK bl_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (bl_on) {
        if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) mt_log("%s:%x", m == WM_WINDOWPOSCHANGING ? "ing" : "ed", ((WINDOWPOS *)lp)->flags);
        if (m == WM_NCCALCSIZE) mt_log("calc:%d", (int)wp);
        if (m == WM_NCPAINT) mt_log("ncpaint:%s", wp == 1 ? "1" : "part");
        if (m == WM_SIZE) mt_log("size");
        if (m == WM_ERASEBKGND) mt_log("erase");
        if (m == WM_PAINT) mt_log("paint");
        if (m == WM_MEASUREITEM) mt_log("measure");
    }
    if (m == WM_MEASUREITEM) { MEASUREITEMSTRUCT *i = (MEASUREITEMSTRUCT *)lp; i->itemWidth = 30; i->itemHeight = 30; return TRUE; }
    if (m == WM_DRAWITEM) return TRUE;
    return DefWindowProcW(w, m, wp, lp);
}
static void bl_step(const char *name, HWND w)
{
    RECT win, u = {0};
    POINT o = {0, 0}, was = {0, 0};
    BOOL done;
    DWORD error;
    ClientToScreen(w, &was); mt_text[0] = 0; bl_on = 1; SetLastError(0xdead); done = DrawMenuBar(w); error = GetLastError(); bl_on = 0;
    GetWindowRect(w, &win); ClientToScreen(w, &o); GetUpdateRect(w, &u, FALSE);
    mt_log("| %d,%lu client=%ld moved=%ld hit=%ld", done, done ? 0 : error, o.y - win.top, o.y - was.y, (long)SendMessageW(w, WM_NCHITTEST, 0, MAKELPARAM(win.left + 200, o.y - 2)));
    printf("Window/barlate_%s\t%s\n", name, mt_text); mt_text[0] = 0;
    if (o.y != was.y && IsWindowVisible(w)) printf("Window/barlate_%s_update\t%ld,%ld\n", name, u.top, u.bottom); /* 客户区跟着挪过去，只有露出来的要重画 */
    bar_pump(40);
}
static void probe_barlate(void)
{
    WNDCLASSW wc = {0};
    HBITMAP p = bp_picture(40, 30, 0xff0000ff);
    HMENU bar = CreateMenu();
    HWND w, child;
    wc.lpfnWndProc = bl_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieBarLate"; wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); RegisterClassW(&wc);
    AppendMenuW(bar, MF_STRING, 1, L"HHHH"); bp_bar = bar;
    w = CreateWindowW(wc.lpszClassName, L"late", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 120, 500, 220, NULL, bar, wc.hInstance, NULL);
    SetForegroundWindow(w); SetCursorPos(5, 5); bar_pump(80);
    bl_step("same", w); bp_set(bar, 0, p, 0); bl_step("grow", w); bl_step("grown", w); bp_set(bar, 0, NULL, 0); bl_step("shrink", w);
    bp_set(bar, 0, HBMMENU_CALLBACK, 0); bl_step("asked", w); bp_set(bar, 0, NULL, 0); bl_step("back", w);
    ShowWindow(w, SW_HIDE); bar_pump(30); bp_set(bar, 0, p, 0); bl_step("hidden", w); ShowWindow(w, SW_SHOW); bar_pump(50); bl_step("shown", w);
    SetMenu(w, NULL); bar_pump(30); bl_step("no_menu", w);
    child = CreateWindowW(wc.lpszClassName, L"", WS_CHILD | WS_VISIBLE, 10, 10, 50, 50, w, NULL, wc.hInstance, NULL); bar_pump(30); bl_step("child", child);
    DestroyWindow(w); bar_pump(20); DestroyMenu(bar); DeleteObject(p);
    SetLastError(0xdead); { BOOL done = DrawMenuBar(w); printf("Window/barlate_gone\t%d %lu\n", done, GetLastError()); }
}

/* MDI：子窗口最大化以后菜单栏上多出来的项，从左到右 */
static char bp_sent[200];
static LRESULT CALLBACK bp_child(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_SYSCOMMAND) sprintf(bp_sent + strlen(bp_sent), "%sC:%lx", bp_sent[0] ? "," : "", (unsigned long)wp);
    if (m == WM_CLOSE) { strcat(bp_sent, ",close"); return 0; }
    return DefMDIChildProcW(w, m, wp, lp);
}
static HWND bp_client;
static LRESULT CALLBACK bp_frame(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_CREATE) {
        CLIENTCREATESTRUCT c = {NULL, 500};
        bp_client = CreateWindowW(L"MDICLIENT", NULL, WS_CHILD | WS_CLIPCHILDREN | WS_VISIBLE, 0, 0, 0, 0, w, NULL, GetModuleHandleW(NULL), &c);
        return 0;
    }
    return DefFrameProcW(w, bp_client, m, wp, lp);
}

static DWORD WINAPI bp_press(void *at) { POINT *p = at; Sleep(80); bar_click(*p); Sleep(200); SetEvent(mt_done); return 0; }

static void probe_barmdi(void)
{
    WNDCLASSW wc = {0};
    MENUBARINFO info = {0};
    HWND frame, child;
    HMENU bar = CreateMenu(), sub = CreatePopupMenu();
    RECT r;
    int i, k, n, order[16];
    static const char *names[] = {"left", "min", "restore", "close"};
    wc.lpfnWndProc = bp_frame; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieBarFrame"; wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW); RegisterClassW(&wc);
    wc.lpfnWndProc = bp_child; wc.lpszClassName = L"KeainieBarChild"; wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hIcon = bp_icon(); RegisterClassW(&wc);
    AppendMenuW(sub, MF_STRING, 1, L"One"); AppendMenuW(bar, MF_POPUP, (UINT_PTR)sub, L"HHHH"); AppendMenuW(bar, MF_STRING, 2, L"HH");
    frame = CreateWindowW(L"KeainieBarFrame", L"frame", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 150, 100, 500, 300, NULL, bar, wc.hInstance, NULL);
    child = CreateMDIWindowW(L"KeainieBarChild", L"child", 0, 10, 10, 200, 100, bp_client, wc.hInstance, 0);
    SetForegroundWindow(frame); bar_pump(100);
    SendMessageW(bp_client, WM_MDIMAXIMIZE, (WPARAM)child, 0); SetCursorPos(5, 5); bar_pump(200);
    info.cbSize = sizeof(info); GetMenuBarInfo(frame, OBJID_MENU, 0, &info);
    n = GetMenuItemCount(bar); mt_text[0] = 0; mt_log("count=%d", n);
    for (i = 0; i < n && i < 16; i++) order[i] = i;
    for (i = 0; i < n; i++) for (k = i + 1; k < n; k++) { /* 从左到右 */
        RECT a, b;
        GetMenuItemRect(frame, bar, (UINT)order[i], &a); GetMenuItemRect(frame, bar, (UINT)order[k], &b);
        if (b.left < a.left) { int t = order[i]; order[i] = order[k]; order[k] = t; }
    }
    for (i = 0; i < n; i++) {
        MENUITEMINFOW m = {0};
        m.cbSize = sizeof(m); m.fMask = MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_BITMAP | MIIM_DATA | MIIM_SUBMENU; GetMenuItemInfoW(bar, (UINT)order[i], TRUE, &m);
        GetMenuItemRect(frame, bar, (UINT)order[i], &r);
        mt_log("%s(%x,%llx,%x,%s):%s,%dx%d,right=%ld", m.wID == SC_CLOSE ? "close" : m.wID == SC_RESTORE ? "restore" : m.wID == SC_MINIMIZE ? "min" : i == 0 ? "icon" : "own",
               m.fType & ~(UINT)(MFT_BITMAP | MFT_OWNERDRAW), (unsigned long long)(ULONG_PTR)m.hbmpItem > 11 ? 99ull : (unsigned long long)(ULONG_PTR)m.hbmpItem, m.fState, !m.dwItemData ? "0" : (HWND)m.dwItemData == child ? "child" : "x",
               m.hSubMenu ? "sub" : "none", i == 1 || i == 2 ? 0 : (int)(r.right - r.left), (int)(r.bottom - r.top), i > 2 ? info.rcBar.right - r.right : 0);
    }
    printf("Window/barmdi_items\t%s\n", mt_text); mt_text[0] = 0;
    for (k = 0; k < 4; k++) {
        bp_item(frame, bar, order[k ? n - 4 + k : 0], 0, k > 0);
        printf("Window/barmdi_%s_ink\t%s\n", names[k], mt_text); mt_text[0] = 0;
    }
    {
        HDC screen = GetDC(NULL);
        GetMenuItemRect(frame, bar, (UINT)order[n - 3], &r);
        mt_log("edge=%06lx ring=%06lx inside=%06lx line=%06lx", GetPixel(screen, r.left + 8, r.top + 1), GetPixel(screen, r.left + 8, r.top + 2), GetPixel(screen, r.left + 8, r.top + 6), GetPixel(screen, r.left + 7, r.top + 12));
        ReleaseDC(NULL, screen); printf("Window/barmdi_colors\t%s\n", mt_text); mt_text[0] = 0;
    }
    /* 点一下最小化、还原、关 */
    for (k = 3; k > 0; k--) {
        POINT at;
        HANDLE t;
        GetMenuItemRect(frame, bar, (UINT)order[n - 4 + k], &r); at = bar_mid(r); bp_sent[0] = 0;
        mt_done = CreateEventW(NULL, FALSE, FALSE, NULL);
        t = CreateThread(NULL, 0, bp_press, &at, 0, NULL);
        while (WaitForSingleObject(mt_done, 0) != WAIT_OBJECT_0) bar_pump(10);
        bar_pump(100); if (t) CloseHandle(t);
        CloseHandle(mt_done);
        printf("Window/barmdi_click_%s\t%s count=%d zoomed=%d iconic=%d\n", names[k], bp_sent, GetMenuItemCount(bar), IsZoomed(child), IsIconic(child));
        if (k > 1) { SendMessageW(bp_client, WM_MDIMAXIMIZE, (WPARAM)child, 0); bar_pump(60); }
    }
    DestroyWindow(frame); bar_pump(30);
}
