/* SPDX-License-Identifier: MIT
 * 菜单放不下的时候（文档「Menus」「MENUINFO」的 cyMax、「TrackPopupMenuEx」「WM_MENUSELECT」）：菜单栏的子菜单往下伸出屏幕、
 * 比屏幕还高时摆在哪，盖不盖住光标，松开鼠标选没选上，键盘、箭头、滚轮怎么往下滚。
 * 屏幕多高、字多宽每台机器不一样，所以答的是离菜单栏那一项、离屏幕边多远。菜单开着时由另一条线程问、按键。
 * 滚没滚看画面：每一项带一张图，图的红色是它第几项（真 Windows 的 GetMenuItemRect 不管滚没滚）。
 * 每题隔着点（mt_run 换着两处点菜单栏），不用等双击的时间。window.c 前半卷的最后调，
 * 用 w_menubar.h 的 bar_click、bar_key、bar_tap、bar_mid。 */
static HWND mt_window;
static HMENU mt_bar, mt_sub;
static char mt_text[4000];
static int mt_selected, mt_max;
static POINT mt_at;

static void mt_log(const char *format, ...)
{
    char one[200];
    va_list args;
    va_start(args, format);
    vsnprintf(one, sizeof(one), format, args);
    va_end(args);
    if (strlen(mt_text) + strlen(one) + 2 > sizeof(mt_text)) return;
    strcat(mt_text, " ");
    strcat(mt_text, one);
}

static void mt_print(const char *name)
{
    printf("Window/menutall_%s\t%s\n", name, mt_text);
    mt_text[0] = 0;
}

static LRESULT CALLBACK mt_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_COMMAND) mt_log("command:%u", (unsigned)LOWORD(wp));
    if (m == WM_EXITMENULOOP) mt_log("exit");
    if (m == WM_MENUSELECT) mt_selected = HIWORD(wp) == 0xffff ? -1 : (int)LOWORD(wp);
    if (m == WM_MEASUREITEM) { MEASUREITEMSTRUCT *i = (MEASUREITEMSTRUCT *)lp; i->itemWidth = (UINT)i->itemData; i->itemHeight = 20; return TRUE; }
    return DefWindowProcW(w, m, wp, lp);
}

static HWND mt_popup(void)
{
    HWND menu = NULL;
    while ((menu = FindWindowExW(NULL, menu, L"#32768", NULL)) != NULL) if (IsWindowVisible(menu)) return menu;
    return NULL;
}

/* 窗口多高：没有箭头的（上下各 3 加每项 22）、有箭头的（再加 34）放了几项；再多一项就超过 most 了吗 */
static int mt_count, mt_most;
static void mt_high(long h)
{
    if ((h - 6) % 22 == 0) mt_log("h=%ld items", (h - 6) / 22 == mt_count ? -1 : (h - 6) / 22);
    else mt_log("h=%ld+%ld", (h - 40) / 22 == (mt_most - 40) / 22 ? -1 : (h - 40) / 22, (h - 40) % 22);
}

/* 弹出来的窗口摆在哪：正好对齐的才写（离多远和屏幕、字体有关） */
static void mt_near(const char *what, long d)
{
    if (d == 0) mt_log("%s", what);
}
static void mt_where(int item)
{
    HWND menu = mt_popup();
    RECT win, at;
    if (!menu) { mt_log("no window"); return; }
    GetWindowRect(menu, &win);
    if (item >= 0) {
        GetMenuItemRect(mt_window, mt_bar, (UINT)item, &at);
        mt_near("below", win.top - at.bottom); mt_near("above", at.top - win.bottom);
        mt_near("left", win.left - at.left); mt_near("right", win.left - at.right); mt_near("before", at.left - win.right);
    }
    mt_near("screen_bottom", GetSystemMetrics(SM_CYSCREEN) - win.bottom); mt_near("screen_right", GetSystemMetrics(SM_CXSCREEN) - win.right);
    mt_high(win.bottom - win.top);
}

/* 画面上看得见的头一项、最后一项：第几项@图离窗口上边（下边）多远；两头的箭头那一条里有没有画东西 */
static void mt_view(void)
{
    HWND menu = mt_popup();
    HDC screen = GetDC(NULL), mem = CreateCompatibleDC(screen);
    RECT win = {0};
    HBITMAP bits, old;
    int y, high, first = -1, last = -1, first_y = 0, last_y = 0;
    if (!menu) { mt_log("shut"); return; }
    GetWindowRect(menu, &win); high = win.bottom - win.top;
    bits = CreateCompatibleBitmap(screen, 1, high); old = SelectObject(mem, bits);
    BitBlt(mem, 0, 0, 1, high, screen, win.left + 14, win.top, SRCCOPY); ReleaseDC(NULL, screen);
    for (y = 0; y < high; y++) {
        COLORREF c = GetPixel(mem, 0, y);
        if (GetBValue(c) != 0xff || GetGValue(c) != 0x40) continue;
        if (first < 0) { first = GetRValue(c); first_y = y; }
        last = GetRValue(c); last_y = y;
    }
    mt_log("%d@%d..%d@%d", first, first_y, last - mt_count, high - last_y);
    SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem);
}

/* 两头的箭头：窗口上边（下边）20 行里和底色不一样的点从哪儿到哪儿（左右离正中多远），一行行打出正中 11 个点 */
static void mt_dots(int from_bottom)
{
    HWND menu = mt_popup();
    HDC screen = GetDC(NULL), mem = CreateCompatibleDC(screen);
    RECT win = {0};
    HBITMAP bits, old;
    COLORREF back;
    int x, y, wide, left = 9999, right = -9999, top = 99, bottom = -1;
    if (menu) GetWindowRect(menu, &win);
    wide = win.right - win.left;
    bits = CreateCompatibleBitmap(screen, wide ? wide : 1, 20); old = SelectObject(mem, bits);
    BitBlt(mem, 0, 0, wide, 20, screen, win.left, from_bottom ? win.bottom - 20 : win.top, SRCCOPY);
    back = GetPixel(mem, 6, 10);
    mt_log("back=%06lx", back);
    for (y = from_bottom ? 0 : 3; y < (from_bottom ? 17 : 20); y++) for (x = 5; x < wide - 5; x++) if (GetPixel(mem, x, y) != back) {
        if (x < left) left = x;
        if (x > right) right = x;
        if (y < top) top = y;
        if (y > bottom) bottom = y;
    }
    mt_log("wide=%d at=%d,%d,%d,%d", wide, left, top, right, bottom);
    if (left < 9999) mt_log("%06lx %06lx", GetPixel(mem, left, top), GetPixel(mem, left + 7, from_bottom ? 8 : 11));
    if (right >= left && right - left < 30) for (y = top; y <= bottom; y++) {
        char row[40];
        for (x = left; x <= right; x++) { int v = GetPixel(mem, x, y) & 0xff; row[x - left] = v == 0xff ? 'w' : v > 0xe8 ? '.' : v > 0xb0 ? '-' : v > 0x70 ? '+' : '#'; }
        row[right - left + 1] = 0; mt_log("%s", row);
    }
    SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem); ReleaseDC(NULL, screen);
}

/* GetMenuItemRect 答的第 i 项离窗口上边多远 */
static void mt_item(int i)
{
    RECT win = {0}, r = {0};
    HWND menu = mt_popup();
    BOOL done = GetMenuItemRect(NULL, mt_sub, (UINT)i, &r);
    if (menu) GetWindowRect(menu, &win);
    mt_log("i%d:%d,%ld", i, done, r.top - win.top - (i > 2 ? 22 * i : 0));
}

static void mt_key(WORD vk) { bar_tap(vk); }

static void mt_wheel(int by)
{
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_MOUSE; in.mi.dwFlags = MOUSEEVENTF_WHEEL; in.mi.mouseData = (DWORD)by;
    SendInput(1, &in, sizeof in); Sleep(60);
}

static HBITMAP mt_pictures[200];
static HBITMAP mt_picture(DWORD color)
{
    BITMAPINFO b = {0};
    DWORD *p;
    HBITMAP made;
    int i;
    b.bmiHeader.biSize = sizeof(b.bmiHeader); b.bmiHeader.biWidth = 16; b.bmiHeader.biHeight = 16; b.bmiHeader.biPlanes = 1; b.bmiHeader.biBitCount = 32;
    made = CreateDIBSection(NULL, &b, DIB_RGB_COLORS, (void **)&p, NULL, 0);
    for (i = 0; i < 256; i++) p[i] = color;
    return made;
}

/* 菜单有 n 项普通命令（最多 200），号从 1 起 */
static void mt_fill(HMENU menu, int n)
{
    int i;
    while (DeleteMenu(menu, 0, MF_BYPOSITION)) {}
    for (i = 1; i <= n; i++) {
        MENUITEMINFOW item = {0};
        if (!mt_pictures[i - 1]) mt_pictures[i - 1] = mt_picture(0xff0040ff | (DWORD)(i - 1) << 16);
        AppendMenuW(menu, MF_STRING, (UINT_PTR)i, L"One");
        item.cbSize = sizeof(item); item.fMask = MIIM_BITMAP; item.hbmpItem = mt_pictures[i - 1]; SetMenuItemInfoW(menu, (UINT)(i - 1), TRUE, &item);
    }
    mt_count = n; mt_most = GetSystemMetrics(SM_CYSCREEN);
}

static int mt_first(void)
{
    HWND menu = mt_popup();
    RECT win;
    HDC screen;
    COLORREF c;
    if (!menu) return -1;
    GetWindowRect(menu, &win); screen = GetDC(NULL); c = GetPixel(screen, win.left + 14, win.top + 30); ReleaseDC(NULL, screen);
    return GetGValue(c) == 0x40 ? GetRValue(c) : -2;
}

/* 只有图、没有字的菜单（own 是自己画的），每项宽 wide：宽和字体没关系 */
static HBITMAP mt_wide_picture;
static void mt_fill_wide(HMENU menu, int n, int wide, int own)
{
    int i;
    while (DeleteMenu(menu, 0, MF_BYPOSITION)) {}
    if (mt_wide_picture) DeleteObject(mt_wide_picture);
    mt_wide_picture = CreateBitmap(wide, 16, 1, 32, NULL);
    for (i = 1; i <= n; i++) AppendMenuW(menu, own ? MF_OWNERDRAW : MF_BITMAP, (UINT_PTR)i, own ? (LPCWSTR)(LONG_PTR)wide : (LPCWSTR)mt_wide_picture);
    mt_count = n;
}

static int mt_which, mt_runs;
static HANDLE mt_done;
static void mt_grab(RECT *w) { HWND menu = mt_popup(); if (menu) GetWindowRect(menu, w); }
static DWORD WINAPI mt_act(void *unused)
{
    RECT r, w = {0};
    POINT p;
    int i, n = GetMenuItemCount(mt_sub);
    (void)unused;
    Sleep(40);
    GetMenuItemRect(mt_window, mt_bar, 0, &r);
    p = bar_mid(r); p.x += (mt_runs++ & 1) ? 7 : -7;
    switch (mt_which) {
    case 0: /* 点开（按下马上松开，光标不动），看摆在哪、松开的那下有没有选上；再按一下 */
        bar_click(p); Sleep(130); mt_where(0); mt_log("sel=%d", mt_selected);
        break;
    case 1: case 11: /* 按住半秒（30 毫秒）再松开 */
        SetCursorPos(p.x, p.y); Sleep(60); mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0); Sleep(mt_which == 1 ? 200 : 30); if (mt_which == 1) mt_where(0);
        mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0); Sleep(130); if (mt_which == 1) mt_log("%s", mt_popup() ? "open" : "shut"); else mt_where(0);
        break;
    case 12: /* 盖住光标的：光标不动，再点一下 */
        bar_click(p); Sleep(130); bar_click(p); Sleep(100); mt_log("%s", mt_popup() ? "open" : "shut");
        break;
    case 13: /* 盖住光标的：光标挪一点就选上了 */
        bar_click(p); Sleep(130); SetCursorPos(p.x + 2, p.y); Sleep(100); mt_log("sel=%d", mt_selected > 0);
        break;
    case 14: /* 键盘打开 */
        bar_tap(VK_F10); bar_tap(VK_DOWN); Sleep(100); mt_where(0); mt_log("sel=%d", mt_selected);
        break;
    case 2: /* 键盘：往上绕到最后一项，再一步步往回，绕回头一项 */
        bar_click(p); Sleep(130); mt_view(); mt_item(0); mt_item(n - 1);
        mt_key(VK_UP); mt_log("up sel=%d", mt_selected - n); mt_view(); mt_item(0); mt_item(n - 1);
        mt_key(VK_UP); mt_log("up"); mt_view();
        while (mt_selected > 3) mt_key(VK_UP);
        mt_log("up sel=%d", mt_selected); mt_view(); mt_key(VK_UP); mt_view(); mt_key(VK_UP); mt_view();
        while (mt_selected < n - 3) mt_key(VK_DOWN);
        mt_log("down sel=%d", mt_selected - n); mt_view(); mt_key(VK_DOWN); mt_key(VK_DOWN); mt_key(VK_DOWN); mt_view(); mt_key(VK_DOWN); mt_log("sel=%d", mt_selected); mt_view();
        break;
    case 4: /* 滚轮：光标在菜单上、在外面 */
        bar_click(p); Sleep(130); mt_grab(&w); SetCursorPos(w.left + 40, w.top + 100); Sleep(100);
        mt_wheel(-240); mt_view(); mt_wheel(120); mt_view();
        mt_log("sel=%d", mt_selected > 0);
        break;
    case 15: /* 按住菜单栏拖到第 2 项上松开 */
        SetCursorPos(p.x, p.y); Sleep(60); mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0); Sleep(300);
        mt_grab(&w); SetCursorPos(w.left + 40, w.top + 45); Sleep(100); mt_log("sel=%d", mt_selected); mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0); Sleep(200); mt_log("%s", mt_popup() ? "open" : "shut");
        break;
    case 16: /* 按住菜单栏拖到下面的箭头上停着：也滚 */
        SetCursorPos(p.x, p.y); Sleep(60); mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0); Sleep(300);
        mt_grab(&w); SetCursorPos(w.left + 40, w.bottom - 10); Sleep(440); mt_view(); mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0); Sleep(100); mt_log("%s", mt_popup() ? "open" : "shut");
        break;
    case 17: /* 按住下面的箭头：头一下马上滚一项，0.4 秒以后连着滚，每项 0.1 秒上下；挪开了停，挪回来接着滚 */
        bar_click(p); Sleep(130); mt_grab(&w); SetCursorPos(w.left + 40, w.bottom - 10); Sleep(60); mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
        Sleep(200); { int a = mt_first(); Sleep(900); mt_log("first=%d more=%s", a, mt_first() - a > 3 && mt_first() - a < 9 ? "some" : mt_first() == a ? "none" : "many"); }
        SetCursorPos(w.left + 40, w.top + 100); Sleep(100); { int a = mt_first(); Sleep(300); mt_log("away=%s", a == mt_first() ? "stops" : "goes on"); }
        SetCursorPos(w.left + 40, w.bottom - 10); Sleep(100); { int a = mt_first(); Sleep(300); mt_log("again=%s", a == mt_first() ? "stops" : "goes on"); }
        mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0); Sleep(100); mt_log("%s", mt_popup() ? "open" : "shut");
        break;
    case 18: case 19: /* 右键在一项上点一下；在菜单外面点一下 */
        bar_click(p); Sleep(130); mt_grab(&w);
        if (mt_which == 18) SetCursorPos(w.left + 40, w.top + 45); else SetCursorPos(w.right + 60, w.top + 45);
        Sleep(60); mouse_event(MOUSEEVENTF_RIGHTDOWN, 0, 0, 0, 0); Sleep(60); mt_log("%s", mt_popup() ? "open" : "shut"); mouse_event(MOUSEEVENTF_RIGHTUP, 0, 0, 0, 0); Sleep(200); mt_log("%s", mt_popup() ? "open" : "shut");
        break;
    case 20: /* 高矮不齐的，滚到底 */
        bar_click(p); Sleep(130); mt_grab(&w); mt_log("h=%ld", w.bottom - w.top); mt_view(); mt_key(VK_UP); mt_view(); while (mt_selected > 5) mt_key(VK_UP); mt_view(); while (mt_selected > 2) mt_key(VK_UP); mt_view();
        break;
    case 6: /* 点箭头：点一下、再点一下、按住 */
        bar_click(p); Sleep(130); mt_grab(&w); p.x = w.left + 40; p.y = w.bottom - 10;
        SetCursorPos(p.x, p.y); Sleep(300); mt_view(); mt_log("sel=%d", mt_selected); bar_click(p); Sleep(100); mt_view(); bar_click(p); Sleep(100); mt_view();
        break;
    case 7: /* 画：上下两头的箭头，滚到底以后再看 */
        bar_click(p); Sleep(500); mt_dots(0); mt_log("| bottom"); mt_dots(1); mt_key(VK_UP); SetCursorPos(5, 5); Sleep(100); mt_log("| scrolled"); mt_dots(0); mt_log("| bottom"); mt_dots(1);
        break;
    case 8: /* 限高的菜单（cyMax） */
        bar_click(p); Sleep(130); mt_where(0); mt_view(); mt_key(VK_UP); mt_view();
        break;
    case 9: /* 滚到底以后点看得见的最后一项、头一项 */
    case 10:
        bar_click(p); Sleep(130); mt_key(VK_UP); mt_grab(&w); p.x = w.left + 40; p.y = mt_which == 9 ? w.bottom - 30 : w.top + 30; bar_click(p); Sleep(200);
        break;
    }
    PostMessageW(mt_window, WM_CANCELMODE, 0, 0);
    SetEvent(mt_done);
    return 0;
}

static void mt_run(const char *name, int which)
{
    HANDLE t;
    POINT away = {5, GetSystemMetrics(SM_CYSCREEN) - 5};
    SetCursorPos(away.x, away.y);
    bar_pump(60);
    mt_text[0] = 0; mt_which = which; mt_selected = -1;
    mt_done = CreateEventW(NULL, FALSE, FALSE, NULL);
    t = CreateThread(NULL, 0, mt_act, NULL, 0, NULL);
    while (WaitForSingleObject(mt_done, 0) != WAIT_OBJECT_0) bar_pump(20);
    bar_pump(50);
    if (t) { WaitForSingleObject(t, 3000); CloseHandle(t); }
    CloseHandle(mt_done);
    mt_print(name);
}

/* 弹出来的右键菜单盖住光标的：按下时弹的，松开的那下选没选上 */
static int mt_flags, mt_drag;
static DWORD WINAPI mt_context(void *unused)
{
    (void)unused;
    Sleep(200);
    mouse_event(MOUSEEVENTF_RIGHTDOWN, 0, 0, 0, 0); Sleep(mt_max); 
    { HWND menu = mt_popup(); RECT win = {0}; if (menu) GetWindowRect(menu, &win);
      mt_log("%s", !menu ? "shut" : mt_at.x >= win.left && mt_at.x < win.right && mt_at.y >= win.top && mt_at.y < win.bottom ? "over" : "beside"); mt_near("x", win.left - mt_at.x); }
    if (mt_drag) { HWND menu = mt_popup(); RECT win = {0}; if (menu) GetWindowRect(menu, &win); SetCursorPos(win.left + 40, win.top + 35); Sleep(100); mt_log("sel=%d", mt_selected); }
    mouse_event(MOUSEEVENTF_RIGHTUP, 0, 0, 0, 0); Sleep(130);
    mt_log("%s sel=%d", mt_popup() ? "open" : "shut", mt_selected > 0);
    PostMessageW(mt_window, WM_CANCELMODE, 0, 0);
    SetEvent(mt_done);
    return 0;
}
static LRESULT CALLBACK mt_right(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_RBUTTONDOWN) {
        POINT p = {(short)LOWORD(lp), (short)HIWORD(lp)};
        ClientToScreen(w, &p);
        TrackPopupMenu(mt_sub, (UINT)mt_flags, p.x, p.y, 0, w, NULL);
        return 0;
    }
    return mt_proc(w, m, wp, lp);
}
static void mt_press(const char *name, int n, int flags, int hold)
{
    RECT c;
    POINT p = {0, 0};
    HANDLE t;
    mt_fill(mt_sub, n); mt_flags = flags; mt_max = hold; mt_selected = -1;
    GetClientRect(mt_window, &c); p = bar_mid(c); p.x += (mt_runs++ & 1) ? 7 : -7; ClientToScreen(mt_window, &p); SetCursorPos(p.x, p.y); mt_at = p; bar_pump(60);
    mt_text[0] = 0;
    mt_done = CreateEventW(NULL, FALSE, FALSE, NULL);
    t = CreateThread(NULL, 0, mt_context, NULL, 0, NULL);
    while (WaitForSingleObject(mt_done, 0) != WAIT_OBJECT_0) bar_pump(20);
    bar_pump(100);
    if (t) { WaitForSingleObject(t, 3000); CloseHandle(t); }
    CloseHandle(mt_done);
    mt_print(name);
}

static HMENU mt_more;
static int mt_full; /* 这么多项比屏幕还高 */
static void mt_open(void)
{
    WNDCLASSW wc = {0};
    mt_full = GetSystemMetrics(SM_CYSCREEN) / 22 + 8;
    wc.lpfnWndProc = mt_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieMenuTall"; wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassW(&wc);
    mt_bar = CreateMenu(); mt_sub = CreatePopupMenu(); mt_more = CreatePopupMenu();
    AppendMenuW(mt_bar, MF_POPUP, (UINT_PTR)mt_sub, L"File"); AppendMenuW(mt_more, MF_STRING, 900, L"x"); AppendMenuW(mt_bar, MF_POPUP, (UINT_PTR)mt_more, L"Edit");
    mt_window = CreateWindowW(wc.lpszClassName, L"tall", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 120, 300, 220, NULL, mt_bar, wc.hInstance, NULL);
    SetForegroundWindow(mt_window); bar_pump(200);
}
static void mt_shut(void) { DestroyWindow(mt_window); bar_pump(50); }

/* 摆在哪：下面放得下、放不下上面放得下、上下都放不下、比屏幕高；靠着屏幕右边的 */
static void probe_menutall(void)
{
    int high = GetSystemMetrics(SM_CYSCREEN), wide = GetSystemMetrics(SM_CXSCREEN), near_full = (high - 60) / 22;
    mt_open();
    mt_fill(mt_sub, 4); mt_run("fits", 0); mt_run("fits_hold", 1);
    mt_fill(mt_sub, near_full); mt_run("neither", 0); mt_run("neither_30ms", 11); mt_run("neither_keys", 14); mt_run("neither_again", 12); mt_run("neither_nudge", 13);
    mt_fill(mt_sub, mt_full); mt_run("taller", 0); mt_run("taller_hold", 1);
    MoveWindow(mt_window, 200, high - 160, 300, 150, TRUE); bar_pump(50);
    mt_fill(mt_sub, 8); mt_run("low_hold", 1);
    MoveWindow(mt_window, wide - 60, 120, 300, 220, TRUE); bar_pump(50);
    mt_fill(mt_sub, 4); mt_run("edge", 0); mt_fill(mt_sub, mt_full); mt_run("edge_taller_hold", 1);
    mt_shut();
}

/* 右键弹出来的：下面放得下、上面放得下、都放不下、比屏幕高；松开右键选没选上 */
static void CALLBACK mt_look(HWND w, UINT m, UINT_PTR id, DWORD t)
{
    HWND menu = mt_popup();
    RECT win, work;
    (void)m; (void)t;
    KillTimer(w, id);
    if (menu) {
        GetWindowRect(menu, &win);
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0);
        mt_near("x", win.left - mt_at.x); mt_near("x_right", win.right - mt_at.x); mt_near("y", win.top - mt_at.y); mt_near("y_bottom", win.bottom - mt_at.y);
        if (win.top != mt_at.y && win.bottom != mt_at.y) mt_log("%s", win.top == max(work.top, work.bottom - (win.bottom - win.top)) ? "work_bottom" : win.top == 0 ? "top" : "else");
        mt_near("screen_right", GetSystemMetrics(SM_CXSCREEN) - win.right); mt_high(win.bottom - win.top);
    } else mt_log("no window");
    EndMenu();
}
static void mt_pop(const char *name, int n, int x, int y, UINT flags)
{
    mt_fill(mt_sub, n); mt_at.x = x; mt_at.y = y; mt_text[0] = 0;
    SetTimer(mt_window, 3, 80, mt_look); TrackPopupMenu(mt_sub, flags, x, y, 0, mt_window, NULL); KillTimer(mt_window, 3); bar_pump(30);
    mt_print(name);
}
static void probe_menupress(void)
{
    int high = GetSystemMetrics(SM_CYSCREEN), wide = GetSystemMetrics(SM_CXSCREEN), near_full = (high - 60) / 22;
    mt_open(); SetCursorPos(5, 5);
    mt_pop("pop_fits", 4, 300, 200, 0); mt_pop("pop_up", 8, 300, high - 100, 0); mt_pop("pop_neither", near_full, 300, 200, 0); mt_pop("pop_neither_low", near_full, 300, high - 200, 0);
    mt_pop("pop_taller", mt_full, 300, 200, 0); mt_pop("pop_neither_bottom", near_full, 300, 200, TPM_BOTTOMALIGN);
    /* 弹出来的伸到任务栏上的，正好挨着任务栏的 */
    {
        RECT work;
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0);
        mt_pop("pop_work", 4, 300, work.bottom - 84, 0); mt_pop("pop_work_edge", 4, 300, work.bottom - 94, 0);
    }
    mt_pop("pop_side", 4, wide - 30, 200, 0); mt_pop("pop_corner", 8, wide - 30, high - 100, 0); mt_pop("pop_taller_side", mt_full, wide - 30, 200, 0);
    SetWindowLongPtrW(mt_window, GWLP_WNDPROC, (LONG_PTR)mt_right);
    mt_press("press_hold", 4, TPM_RIGHTBUTTON, 300); mt_press("press_tall", mt_full, TPM_RIGHTBUTTON, 60); mt_press("press_tall_hold", mt_full, TPM_RIGHTBUTTON, 300);
    mt_drag = 1; mt_press("drag_right", 4, TPM_RIGHTBUTTON, 100); mt_press("drag_left_only", 4, 0, 100); mt_drag = 0;
    mt_shut();
}

/* 子菜单摆在哪：第一项有子菜单（n 项），父菜单在 (x, y) 弹 */
static HMENU mt_deep;
static int mt_sub_step;
static void CALLBACK mt_look_sub(HWND w, UINT m, UINT_PTR id, DWORD t)
{
    HWND menu = NULL, all[4];
    RECT a, b, item;
    int n = 0;
    (void)m; (void)t;
    if (mt_sub_step++ == 0) { PostMessageW(w, WM_KEYDOWN, VK_DOWN, 1); PostMessageW(w, WM_KEYDOWN, VK_RIGHT, 1); return; }
    KillTimer(w, id);
    while (n < 4 && (menu = FindWindowExW(NULL, menu, L"#32768", NULL)) != NULL) if (IsWindowVisible(menu)) all[n++] = menu;
    if (n == 2) {
        GetWindowRect(all[1], &a); GetWindowRect(all[0], &b); GetMenuItemRect(NULL, mt_sub, 0, &item);
        if (labs(b.left - a.right) < 40) mt_log("x=%ld", b.left - a.right);
        if (labs(b.right - a.left) < 40) mt_log("x_left=%ld", b.right - a.left);
        if (labs(b.top - item.top) < 9) mt_log("y=%ld", b.top - item.top);
        if (labs(b.bottom - item.bottom) < 9) mt_log("y_bottom=%ld", b.bottom - item.bottom);
        mt_near("screen_bottom", GetSystemMetrics(SM_CYSCREEN) - b.bottom); mt_high(b.bottom - b.top);
    } else mt_log("windows=%d", n);
    EndMenu();
}
static void mt_two(const char *name, int n, int x, int y)
{
    mt_fill(mt_deep, n); mt_text[0] = 0; mt_sub_step = 0;
    SetTimer(mt_window, 3, 100, mt_look_sub); TrackPopupMenu(mt_sub, 0, x, y, 0, mt_window, NULL); KillTimer(mt_window, 3); bar_pump(30);
    mt_print(name);
}
static void probe_menusub(void)
{
    int high = GetSystemMetrics(SM_CYSCREEN), wide = GetSystemMetrics(SM_CXSCREEN), near_full = (high - 60) / 22;
    mt_open(); SetCursorPos(5, 5);
    mt_deep = CreatePopupMenu(); AppendMenuW(mt_sub, MF_POPUP, (UINT_PTR)mt_deep, L"One"); AppendMenuW(mt_sub, MF_STRING, 90, L"Two");
    mt_two("sub_fits", 4, 300, 200); mt_two("sub_low", 8, 300, high - 100); mt_two("sub_neither", near_full, 300, 200); mt_two("sub_taller", mt_full, 300, 200);
    mt_two("sub_side", 4, wide - 60, 200); mt_two("sub_side_taller", mt_full, wide - 60, 200);
    mt_shut();
}

/* 往下滚 */
static void probe_menuroll(void)
{
    MENUINFO mi = {0};
    mi.cbSize = sizeof(mi); mi.fMask = MIM_MAXHEIGHT; mi.cyMax = 120;
    mt_open(); mt_fill(mt_sub, 10); mt_most = 120; SetMenuInfo(mt_sub, &mi);
    mt_run("keys", 2); mt_run("wheel", 4); mt_run("arrow_click", 6); mt_run("pick_last", 9); mt_run("pick_first", 10); mt_run("drag_item", 15);
    mt_shut();
}

/* 限高的（cyMax）、两头的箭头 */
static void probe_menumax(void)
{
    static const int widths[] = {16, 61};
    MENUINFO mi = {0};
    int i;
    mi.cbSize = sizeof(mi); mi.fMask = MIM_MAXHEIGHT;
    mt_open(); mt_fill(mt_sub, 120); mt_most = mi.cyMax = 200; SetMenuInfo(mt_sub, &mi); mt_run("drag_arrow", 16); mt_run("arrow_hold", 17); mt_run("right_item", 18); mt_run("right_outside", 19);
    mt_most = mi.cyMax = 120; SetMenuInfo(mt_sub, &mi);
    for (i = 0; i < 2; i++) { char name[20]; sprintf(name, "ink_%d", widths[i]); mt_fill_wide(mt_sub, 20, widths[i], 0); mt_run(name, 7); sprintf(name, "ink_own_%d", widths[i]); mt_fill_wide(mt_sub, 20, widths[i], 1); mt_run(name, 7); }
    mt_fill(mt_sub, 20); mt_most = mi.cyMax = 120; SetMenuInfo(mt_sub, &mi); mt_run("max", 8);
    /* 高矮不齐：三项、两条线、六项 */
    mt_fill(mt_sub, 9); InsertMenuW(mt_sub, 3, MF_BYPOSITION | MF_SEPARATOR, 0, NULL); InsertMenuW(mt_sub, 3, MF_BYPOSITION | MF_SEPARATOR, 0, NULL); mt_run("uneven", 20); mt_fill(mt_sub, 20);
    mt_most = mi.cyMax = 60; SetMenuInfo(mt_sub, &mi); mt_run("max_60", 8);
    mt_most = mi.cyMax = 446; SetMenuInfo(mt_sub, &mi); mt_run("max_446", 8);
    mt_most = mi.cyMax = 445; SetMenuInfo(mt_sub, &mi); mt_run("max_445", 8);
    mt_shut();
}
