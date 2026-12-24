/* SPDX-License-Identifier: MIT
 * 弹出菜单多大、每项在哪，自己画的项什么时候重新量、助记键怎么办（文档「MENUITEMINFOW」「MENUINFO」「WM_MEASUREITEM」「WM_MENUCHAR」
 * 「GetMenuItemRect」）。Mac 上没有 Segoe UI，字宽不一样，所以答的是减掉字宽以后剩多少：弹出来的窗口比最宽的那项多几个像素。
 * 看画在哪的（pl_ink 是 1）多等 120 毫秒：真 Windows 刚弹出来时外框还没画上。
 * window.c 在 probe_ownmenu() 以后调 probe_poplook()，用它的 om_log、om_print。 */
static HWND pl_window;
static HMENU pl_menu, pl_old; /* pl_old 的第 6 项不看：旧样式的灰字描两遍，头一列有没有毛边看字体 */
static int pl_texts, pl_keys, pl_measured, pl_step, pl_letter;
static const char *pl_name;
static int pl_spot, pl_moved, pl_colored, pl_bold, pl_wait, pl_tall, pl_ink, pl_fill; /* 看画在哪：1 是没选中的，2 是先按一下向下；pl_fill 是自己画的项涂成黄的（2 又把整项裁掉，3 换字的颜色，4 挪原点） */

static LRESULT CALLBACK pl_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_MEASUREITEM) {
        MEASUREITEMSTRUCT *i = (MEASUREITEMSTRUCT *)lp;
        om_log("m%s", i->itemID > 100 ? "sub" : om_id(i->itemID));
        i->itemWidth = (UINT)(i->itemData >> 8); i->itemHeight = (UINT)(i->itemData & 0xff);
        pl_measured++;
        return TRUE;
    }
    if (m == WM_DRAWITEM) {
        DRAWITEMSTRUCT *i = (DRAWITEMSTRUCT *)lp;
        HBRUSH yellow = pl_fill ? CreateSolidBrush(RGB(255, 255, 0)) : NULL;
        if (yellow) { FillRect(i->hDC, &i->rcItem, yellow); DeleteObject(yellow); }
        if (pl_fill == 2) ExcludeClipRect(i->hDC, i->rcItem.left, i->rcItem.top, i->rcItem.right, i->rcItem.bottom);
        if (pl_fill == 3) { SetTextColor(i->hDC, RGB(255, 0, 0)); SetBkColor(i->hDC, RGB(0, 255, 0)); }
        if (pl_fill == 4) SetViewportOrgEx(i->hDC, -10, 3, NULL);
        return TRUE;
    }
    if (m == WM_MENUCHAR) { om_log("char:%llx", (unsigned long long)wp); return MAKELRESULT(0, MNC_CLOSE); }
    if (m == WM_COMMAND) om_log("command:%x", (unsigned)wp);
    return DefWindowProcW(w, m, wp, lp);
}

static int pl_width(const WCHAR *text)
{
    NONCLIENTMETRICSW n;
    HFONT f, old;
    HDC dc = GetDC(NULL);
    SIZE s = {0, 0};
    n.cbSize = sizeof(n); SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof(n), &n, 0);
    if (pl_bold) n.lfMenuFont.lfWeight = FW_BOLD;
    f = CreateFontIndirectW(&n.lfMenuFont); old = SelectObject(dc, f);
    GetTextExtentPoint32W(dc, text, lstrlenW(text), &s);
    SelectObject(dc, old); DeleteObject(f); ReleaseDC(NULL, dc);
    return s.cx;
}

/* 第 i 项里和底色不一样的点从哪儿开始（减掉项的左上角）、到第几行为止、底色、最深的颜色；字到哪儿为止看字体，不答。
 * pl_colored 是另答图（蓝的）的外框 */
static void pl_ink_of(HDC screen, const RECT *item, int i)
{
    int red_l = 0, red_t = 0, red_r = -1, red_b = 0, w = item->right - item->left, h = item->bottom - item->top, x, y, left = w, top = h, bottom = -1;
    HDC mem = CreateCompatibleDC(screen);
    HBITMAP bits = CreateCompatibleBitmap(screen, w, h), old = SelectObject(mem, bits);
    COLORREF back, c, first = 0, dark = 0xffffff;
    BitBlt(mem, 0, 0, w, h, screen, item->left, item->top, SRCCOPY);
    back = GetPixel(mem, w - 1, h / 2);
    for (y = 1; y < h - 1; y++) for (x = 4; x < w - 4; x++) {
        c = GetPixel(mem, x, y);
        if (c == back) continue;
        if (pl_colored && GetRValue(c) == GetGValue(c) && GetBValue(c) > GetRValue(c) + 90 && GetBValue(c) > 0xc0) { /* 图 */
            if (red_r < 0) { red_l = x; red_t = y; first = c; }
            if (x < red_l) red_l = x;
            if (x > red_r) red_r = x;
            red_b = y;
            continue;
        }
        if (GetRValue(c) + GetGValue(c) + GetBValue(c) < GetRValue(dark) + GetGValue(dark) + GetBValue(dark)) dark = c;
        if (x < left) left = x;
        if (y < top) top = y;
        if (y > bottom) bottom = y;
    }
    /* 记号、字边上的深浅看画法，最深的只分四档 */
    om_log("ink%d:%d,%d-%d back=%06lx edge=%06lx", i, left, top, bottom, back, GetPixel(mem, 1, h / 2));
    if (pl_ink == 1) om_log("dark=%lu", (GetGValue(dark) + 32) / 64);
    if (pl_colored && red_r >= 0) om_log("pic=%d,%d,%d,%d:%06lx", red_l, red_t, red_r, red_b, first);
    SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem);
}

/* 一块屏幕的样子：从最浅到最深过了百分之 much 的是 #，别的是 .（边上的点深浅差一点点不算数）。
 * 先整块拷下来再看：真 Windows 上一个点一个点读屏幕，每次都等合成，一张要好几秒 */
static void pl_dots(HDC screen, int x0, int y0, int wide, int high, int much)
{
    int x, y, v, low = 255, most = 0;
    HDC mem = CreateCompatibleDC(screen);
    HBITMAP bits = CreateCompatibleBitmap(screen, wide, high ? high : 1), old = SelectObject(mem, bits);
    BitBlt(mem, 0, 0, wide, high, screen, x0, y0, SRCCOPY);
    for (y = 0; y < high; y++) for (x = 0; x < wide; x++) {
        v = GetPixel(mem, x, y) & 0xff;
        if (v < low) low = v;
        if (v > most) most = v;
    }
    for (y = 0; y < high; y++) {
        char row[40];
        for (x = 0; x < wide; x++) row[x] = (most - (int)(GetPixel(mem, x, y) & 0xff)) * 100 > (most - low) * much ? '#' : '.';
        row[wide] = 0; om_log("%s", row);
    }
    SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem);
}

/* 第 1 项有多少点比底色深，和上一回的比：粗的多 */
static int pl_dark, pl_was;
static void pl_count(HDC screen, const RECT *item)
{
    int w = item->right - item->left, h = item->bottom - item->top, x, y;
    HDC mem = CreateCompatibleDC(screen);
    HBITMAP bits = CreateCompatibleBitmap(screen, w, h), old = SelectObject(mem, bits);
    BitBlt(mem, 0, 0, w, h, screen, item->left, item->top, SRCCOPY);
    pl_was = pl_dark; pl_dark = 0;
    for (y = 1; y < h - 1; y++) for (x = 4; x < w - 4; x++) pl_dark += 255 - (int)((GetPixel(mem, x, y) >> 8) & 0xff);
    pl_dark -= (w - 8) * (h - 2) * (255 - (int)((GetPixel(mem, w - 1, h / 2) >> 8) & 0xff));
    SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem);
}

static void CALLBACK pl_look(HWND w, UINT m, UINT_PTR id, DWORD t)
{
    HWND menu = NULL;
    RECT r, win = {0}, client = {0};
    POINT at = {0, 0};
    int i;
    (void)w; (void)m; (void)t;
    if (pl_wait) { pl_wait--; return; }
    if (pl_step++ > (pl_ink == 2 || pl_ink == 3 || pl_ink == 5)) { KillTimer(w, id); EndMenu(); return; }
    while ((menu = FindWindowExW(NULL, menu, L"#32768", NULL)) != NULL) if (IsWindowVisible(menu)) break;
    if (pl_letter) { KillTimer(w, id); PostMessageW(w, WM_KEYDOWN, pl_letter, 1); SetTimer(w, id, 200, pl_look); return; }
    if (!menu) { om_log("no window"); return; }
    if (pl_tall) { GetWindowRect(menu, &win); i = GetSystemMetrics(SM_CYSCREEN) - (win.bottom - win.top); om_log("top=%ld less=%s", win.top, i < 0 ? "over" : i < 22 ? "part of one" : "more"); return; }
    if (pl_ink) {
        HDC screen = GetDC(NULL);
        static const int spots[] = {1, 2, 3, 4};
        /* 真 Windows 的角是圆的，角上那点露出底下的屏幕；外框的颜色在上边取 */
        GetWindowRect(menu, &win);
        if (pl_ink == 2 && pl_step == 1) { PostMessageW(w, WM_KEYDOWN, VK_DOWN, 1); ReleaseDC(NULL, screen); return; }
        if (pl_ink >= 3) {
            int x0 = win.left + 3, y0 = win.top + 3, wide = 8, high = 6;
            if (pl_ink == 3 && pl_step == 1) { PostMessageW(w, WM_KEYDOWN, VK_DOWN, 1); ReleaseDC(NULL, screen); return; }
            if (pl_ink == 5 && pl_step == 1) { SetCursorPos(win.left + 30 + 5 * (pl_moved++ % 3), win.top + 14); mouse_event(MOUSEEVENTF_MOVE, 1, 0, 0, 0); ReleaseDC(NULL, screen); return; }
            if (pl_ink == 4) { GetMenuItemRect(NULL, pl_menu, 1, &r); x0 = pl_menu == NULL ? 0 : r.left; y0 = r.top + 6; wide = 22; high = 11;
                if (GetSubMenu(pl_menu, 1)) x0 = r.right - 22; }
            if (pl_ink == 6) { GetMenuItemRect(NULL, pl_menu, 0, &r); x0 = r.left + 4; y0 = r.top + 2; wide = 18; high = 18; }
            if (pl_ink == 8) { GetMenuItemRect(NULL, pl_menu, 0, &r); pl_count(screen, &r); om_log("%s", pl_dark * 10 > pl_was * 11 ? "darker" : "same"); ReleaseDC(NULL, screen); pl_step = 9; return; }
            if (pl_ink == 7) { GetMenuItemRect(NULL, pl_menu, 0, &r); om_log("%06lx", GetPixel(screen, r.left + pl_spot, r.top + 11)); high = 0; }
            pl_dots(screen, x0, y0, wide, high, pl_ink == 4 || pl_ink == 6 ? 70 : 50);
            if (pl_ink == 3 || pl_ink == 5) om_log("middle=%06lx", GetPixel(screen, x0 + 20, y0 + 3));
            ReleaseDC(NULL, screen); pl_step = 9; return;
        }
        om_log("corner %06lx", GetPixel(screen, win.left + 20, win.top));
        for (i = 0; i < 4; i++) om_log("%06lx", GetPixel(screen, win.left + spots[i], win.top + spots[i]));
        for (i = 0; i < GetMenuItemCount(pl_menu); i++) if ((i != 6 || pl_menu != pl_old) && GetMenuItemRect(NULL, pl_menu, i, &r)) pl_ink_of(screen, &r, i);
        ReleaseDC(NULL, screen);
        pl_step = 9;
        return;
    }
    GetWindowRect(menu, &win); GetClientRect(menu, &client); ClientToScreen(menu, &at);
    om_log("w=%ld h=%ld client=%ld,%ld,%ld,%ld |", win.right - win.left - pl_texts - pl_keys, win.bottom - win.top, at.x - win.left, at.y - win.top,
           client.right - pl_texts - pl_keys, client.bottom);
    for (i = 0; i < GetMenuItemCount(pl_menu); i++) {
        BOOL done = GetMenuItemRect(NULL, pl_menu, i, &r);
        om_log("%d:%ld,%ld,%ld,%ld", done, r.left - win.left, r.top - win.top, r.right - win.left - pl_texts - pl_keys, r.bottom - win.top);
    }
}

/* 弹出来看一眼：`text` 是最宽的字，`key` 是最宽的快捷键 */
static void pl_show(const char *name, HMENU menu, const WCHAR *text, const WCHAR *key)
{
    char full[60];
    pl_menu = menu; pl_name = name; pl_step = 0; pl_wait = pl_ink == 1 ? 2 : 0;
    pl_texts = text ? pl_width(text) : 0; pl_keys = key ? pl_width(key) : 0;
    SetTimer(pl_window, 9, 60, pl_look);
    TrackPopupMenu(menu, TPM_LEFTALIGN, 100, 100, 0, pl_window, NULL);
    KillTimer(pl_window, 9);
    { MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); }
    sprintf(full, "poplook_%s", name);
    printf("Window/%s\t%s\n", full, om_text);
    om_text[0] = 0;
}

#define PL_SIZE(w, h) ((LPCWSTR)(ULONG_PTR)((w) << 8 | (h)))

static void pl_open(void)
{
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = pl_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainiePopLook"; wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassW(&wc);
    pl_window = CreateWindowW(wc.lpszClassName, L"look", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 500, 70, 200, 160, NULL, NULL, wc.hInstance, NULL);
    SetForegroundWindow(pl_window); om_pump(50); om_text[0] = 0;
}

static void probe_poplook(void)
{
    HMENU m, sub;
    MENUITEMINFOW i = {0};
    MENUINFO mi = {0};
    HBITMAP pic = CreateBitmap(16, 16, 1, 1, NULL), big = CreateBitmap(30, 40, 1, 1, NULL);
    i.cbSize = sizeof(i); mi.cbSize = sizeof(mi);
    pl_open();
    printf("Window/poplook_metrics\tcymenu=%d check=%d,%d size=%d,%d\n", GetSystemMetrics(SM_CYMENU), GetSystemMetrics(SM_CXMENUCHECK), GetSystemMetrics(SM_CYMENUCHECK),
           GetSystemMetrics(SM_CXMENUSIZE), GetSystemMetrics(SM_CYMENUSIZE));

    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"One"); pl_show("one", m, L"One", NULL);
    AppendMenuW(m, MF_STRING, 2, L"A longer one"); pl_show("two", m, L"A longer one", NULL);
    AppendMenuW(m, MF_SEPARATOR, 0, NULL); AppendMenuW(m, MF_STRING | MF_CHECKED, 3, L"Three"); pl_show("separator", m, L"A longer one", NULL);
    AppendMenuW(m, MF_STRING, 4, L"Key\tCtrl+K"); pl_show("key", m, L"A longer one", L"Ctrl+K");
    DestroyMenu(m);
    m = CreatePopupMenu(); sub = CreatePopupMenu(); AppendMenuW(sub, MF_STRING, 1, L"in"); AppendMenuW(m, MF_POPUP, (UINT_PTR)sub, L"One"); pl_show("sub", m, L"One", NULL);
    DestroyMenu(m);
    /* 图 */
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"One");
    i.fMask = MIIM_BITMAP; i.hbmpItem = pic; SetMenuItemInfoW(m, 0, TRUE, &i); pl_show("picture", m, L"One", NULL);
    i.hbmpItem = big; SetMenuItemInfoW(m, 0, TRUE, &i); pl_show("picture_big", m, L"One", NULL);
    AppendMenuW(m, MF_STRING, 2, L"One"); pl_show("picture_big_two", m, L"One", NULL);
    DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_BITMAP, 1, (LPCWSTR)pic); pl_show("bitmap_only", m, NULL, NULL); DestroyMenu(m);
    /* 自己画的 */
    m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(50, 23)); pl_show("own", m, NULL, NULL);
    AppendMenuW(m, MF_OWNERDRAW, 2, PL_SIZE(20, 5)); pl_show("own_small", m, NULL, NULL);
    pl_show("own_again", m, NULL, NULL);
    i.fMask = MIIM_STATE; i.fState = MFS_CHECKED; SetMenuItemInfoW(m, 0, TRUE, &i); pl_show("own_state", m, NULL, NULL);
    CheckMenuItem(m, 0, MF_BYPOSITION | MF_UNCHECKED); EnableMenuItem(m, 0, MF_BYPOSITION | MF_ENABLED); pl_show("own_check", m, NULL, NULL);
    i.fMask = MIIM_DATA; i.dwItemData = (ULONG_PTR)PL_SIZE(60, 30); SetMenuItemInfoW(m, 0, TRUE, &i); pl_show("own_data", m, NULL, NULL);
    i.fMask = MIIM_ID; i.wID = 7; SetMenuItemInfoW(m, 0, TRUE, &i); pl_show("own_id", m, NULL, NULL);
    i.fMask = MIIM_STRING; i.dwTypeData = (LPWSTR)L"text"; SetMenuItemInfoW(m, 0, TRUE, &i); pl_show("own_string", m, NULL, NULL);
    i.fMask = MIIM_FTYPE; i.fType = MFT_OWNERDRAW; SetMenuItemInfoW(m, 0, TRUE, &i); pl_show("own_ftype", m, NULL, NULL);
    InsertMenuW(m, 1, MF_BYPOSITION | MF_OWNERDRAW, 8, PL_SIZE(70, 12)); pl_show("own_insert", m, NULL, NULL);
    DeleteMenu(m, 0, MF_BYPOSITION); pl_show("own_delete", m, NULL, NULL);
    ModifyMenuW(m, 0, MF_BYPOSITION | MF_OWNERDRAW, 9, PL_SIZE(10, 11)); pl_show("own_modify", m, NULL, NULL);
    mi.fMask = MIM_STYLE; mi.dwStyle = MNS_NOCHECK; SetMenuInfo(m, &mi); pl_show("own_no_check", m, NULL, NULL);
    DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(50, 23)); AppendMenuW(m, MF_STRING, 2, L"One\tK"); pl_show("own_mixed", m, NULL, L"K"); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(50, 23)); AppendMenuW(m, MF_STRING, 2, L"A longer one"); pl_show("own_mixed_text", m, L"A longer one", NULL); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(50, 23)); AppendMenuW(m, MF_STRING, 2, L"A longer one\tCtrl+K"); pl_show("own_mixed_key", m, L"A longer one", L"Ctrl+K"); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(200, 23)); AppendMenuW(m, MF_STRING, 2, L"One"); pl_show("own_mixed_wide", m, NULL, NULL); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(200, 23)); AppendMenuW(m, MF_SEPARATOR, 0, NULL); pl_show("own_mixed_separator", m, NULL, NULL); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW | MF_CHECKED, 1, PL_SIZE(50, 23)); pl_show("own_checked", m, NULL, NULL); DestroyMenu(m);
    m = CreatePopupMenu(); sub = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW | MF_POPUP, (UINT_PTR)sub, PL_SIZE(50, 23)); pl_show("own_sub", m, NULL, NULL); DestroyMenu(m);
    i.fMask = MIIM_BITMAP | MIIM_DATA; i.hbmpItem = HBMMENU_CALLBACK;
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"One"); i.dwItemData = (ULONG_PTR)PL_SIZE(16, 16); SetMenuItemInfoW(m, 0, TRUE, &i); pl_show("callback_16", m, L"One", NULL); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"One"); i.dwItemData = (ULONG_PTR)PL_SIZE(40, 30); SetMenuItemInfoW(m, 0, TRUE, &i); pl_show("callback_40", m, L"One", NULL);
    AppendMenuW(m, MF_STRING, 2, L"One"); pl_show("callback_40_two", m, L"One", NULL); DestroyMenu(m);
    /* 画在哪、什么颜色 */
    pl_ink = 1;
    m = CreatePopupMenu(); sub = CreatePopupMenu(); AppendMenuW(sub, MF_STRING, 1, L"in"); AppendMenuW(m, MF_STRING, 1, L"HHHH"); AppendMenuW(m, MF_STRING, 2, L"HHHH\tHH");
    AppendMenuW(m, MF_STRING, 3, L" \tHH"); AppendMenuW(m, MF_POPUP, (UINT_PTR)sub, L" "); AppendMenuW(m, MF_STRING | MF_CHECKED, 4, L" "); AppendMenuW(m, MF_SEPARATOR, 0, NULL);
    AppendMenuW(m, MF_STRING | MF_GRAYED, 5, L"HHHH"); AppendMenuW(m, MF_STRING, 6, L"HHHH"); SetMenuDefaultItem(m, 6, FALSE);
    pl_show("ink", m, NULL, NULL); pl_ink = 2; pl_show("ink_selected", m, NULL, NULL); pl_ink = 1;
    CheckMenuRadioItem(m, 4, 4, 4, MF_BYCOMMAND); pl_show("ink_radio", m, NULL, NULL);
    /* 默认的那项是粗的，粗的宽多少看字体，另问（own_bold） */
    SetMenuDefaultItem(m, (UINT)-1, FALSE);
    pl_old = m; AppendMenuW(m, MF_OWNERDRAW, 9, PL_SIZE(50, 23)); pl_show("ink_own", m, NULL, NULL); pl_ink = 2; pl_show("ink_own_selected", m, NULL, NULL);
    pl_ink = 0; pl_old = NULL; DestroyMenu(m);
    /* 选中的底是什么形状：左上角 8 乘 6 个点 */
    pl_ink = 3; m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); pl_show("selected_corner", m, NULL, NULL);
    pl_ink = 5; pl_show("hover_corner", m, NULL, NULL); EnableMenuItem(m, 0, MF_BYPOSITION | MF_GRAYED); pl_show("hover_gray", m, NULL, NULL); EnableMenuItem(m, 0, MF_BYPOSITION | MF_ENABLED);
    AppendMenuW(m, MF_STRING | MF_CHECKED, 2, L" "); pl_ink = 4; pl_show("check_dots", m, NULL, NULL);
    CheckMenuRadioItem(m, 2, 2, 2, MF_BYCOMMAND); pl_show("radio_dots", m, NULL, NULL); DestroyMenu(m);
    m = CreatePopupMenu(); sub = CreatePopupMenu(); AppendMenuW(sub, MF_STRING, 1, L"in"); AppendMenuW(m, MF_STRING, 1, L"HHHH"); AppendMenuW(m, MF_POPUP, (UINT_PTR)sub, L" ");
    pl_show("arrow_dots", m, NULL, NULL); DestroyMenu(m);
    pl_ink = 0;
    m = CreatePopupMenu(); sub = CreatePopupMenu(); AppendMenuW(sub, MF_STRING, 1, L"in"); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(5, 23)); AppendMenuW(m, MF_STRING, 2, L"A longer one");
    AppendMenuW(m, MF_POPUP, (UINT_PTR)sub, L"in"); pl_show("own_text_sub", m, L"A longer one", NULL);
    AppendMenuW(m, MF_STRING, 2, L"x\tCtrl+K"); pl_show("own_key_sub", m, L"A longer one", L"Ctrl+K"); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(5, 23)); AppendMenuW(m, MF_STRING, 2, L"A longer one"); AppendMenuW(m, MF_STRING | MF_CHECKED, 2, L"x");
    pl_show("own_text_check", m, L"A longer one", NULL); AppendMenuW(m, MF_STRING, 2, L"x\tCtrl+K"); pl_show("own_key_check", m, L"A longer one", L"Ctrl+K"); DestroyMenu(m);
    /* 默认的那项画得粗，两种样式都是；旧样式照粗的字算宽。新样式也宽一点，宽多少看主题怎么量字（真 Windows 宽 3，粗的字宽 6），不问 */
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"A longer one"); pl_ink = 8; pl_wait = 0; pl_dark = 1 << 20; pl_show("thin", m, NULL, NULL);
    SetMenuDefaultItem(m, 1, FALSE); pl_show("thick", m, NULL, NULL); pl_ink = 0; pl_bold = 1;
    AppendMenuW(m, MF_OWNERDRAW, 2, PL_SIZE(5, 23)); pl_show("own_bold", m, L"A longer one", NULL); pl_bold = 0;
    SetMenuDefaultItem(m, (UINT)-1, FALSE); pl_ink = 8; pl_dark = 1 << 20; pl_show("own_thin", m, NULL, NULL); SetMenuDefaultItem(m, 1, FALSE); pl_show("own_thick", m, NULL, NULL);
    pl_ink = 0; DestroyMenu(m);
    /* 自己画的那项把菜单撑宽了，快捷键在哪；快捷键宽、窄 */
    m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(200, 23)); AppendMenuW(m, MF_STRING, 2, L" \tHH"); AppendMenuW(m, MF_STRING, 3, L"H\tHHHH");
    pl_show("own_keys", m, L"HHHH", NULL); pl_ink = 1; pl_show("own_keys_ink", m, NULL, NULL); pl_ink = 0; DestroyMenu(m);
    /* 分栏 */
    m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(50, 23)); AppendMenuW(m, MF_OWNERDRAW | MF_MENUBREAK, 2, PL_SIZE(40, 20));
    AppendMenuW(m, MF_OWNERDRAW | MF_MENUBARBREAK, 3, PL_SIZE(30, 10)); pl_show("columns", m, NULL, NULL); DestroyMenu(m);
    /* 比屏幕高的 */
    pl_tall = 1; m = CreatePopupMenu(); for (i.cch = 0; i.cch < 200; i.cch++) AppendMenuW(m, MF_STRING, 1, L"One"); pl_show("tall", m, NULL, NULL);
    AppendMenuW(m, MF_OWNERDRAW, 2, PL_SIZE(20, 5)); pl_show("tall_own", m, NULL, NULL); pl_tall = 0; DestroyMenu(m);
    /* 空的 */
    m = CreatePopupMenu(); pl_show("empty", m, NULL, NULL); DestroyMenu(m);
    /* 助记键：自己画的项原来的字还在；没有字的 */
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"&File"); i.fMask = MIIM_FTYPE | MIIM_DATA; i.fType = MFT_OWNERDRAW; i.dwItemData = (ULONG_PTR)PL_SIZE(50, 20);
    SetMenuItemInfoW(m, 0, TRUE, &i); AppendMenuW(m, MF_STRING, 2, L"&Edit");
    pl_letter = 'F'; pl_show("letter_own", m, NULL, NULL);
    pl_letter = 'E'; pl_show("letter_text", m, NULL, NULL);
    pl_letter = 'Z'; pl_show("letter_none", m, NULL, NULL);
    pl_letter = 0; DestroyMenu(m);
    DestroyWindow(pl_window); DeleteObject(pic); DeleteObject(big);
}
