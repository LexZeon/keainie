/* SPDX-License-Identifier: MIT
 * 弹出菜单里剩下的几样记号（文档「SetMenuItemBitmaps」「MENUITEMINFOW」的 hbmpChecked、hbmpUnchecked、MFT_MENUBARBREAK、MFT_MENUBREAK，
 * 「DRAWITEMSTRUCT」的 ODS_DEFAULT）：程序给的勾选图画在哪、勾上没勾上用哪张、和 hbmpItem 一起给用哪张、黑白的什么颜色；
 * 分栏的竖线；自己画的默认项的 itemState。用 w_poplook.h 的 pl_open、pl_show，window.c 在 probe_poppic() 以后调 probe_menumark()。 */
static void mk_marks(HMENU m, int at, HBITMAP off, HBITMAP on)
{
    SetMenuItemBitmaps(m, (UINT)at, MF_BYPOSITION, off, on);
}

/* 黑白图：左上一块三角是 1，别的是 0 */
static HBITMAP mk_mono(int w, int h)
{
    static BYTE bits[64 * 8];
    int x, y, stride = (w + 15) / 16 * 2;
    memset(bits, 0, sizeof bits);
    for (y = 0; y < h; y++) for (x = 0; x < w - y; x++) bits[y * stride + x / 8] |= (BYTE)(0x80 >> x % 8);
    return CreateBitmap(w, h, 1, 1, bits);
}

static void mk_two(const char *name, HMENU m, const WCHAR *key)
{
    char full[60];
    sprintf(full, "mark_%s", name); pl_ink = 0; pl_show(full, m, L"HHHH", key);
    sprintf(full, "mark_%s_ink", name); pl_ink = 1; pl_show(full, m, NULL, NULL);
}

/* 两栏中间：第 1 项右边起 12 个点，从窗口上边到下边哪几行有线、什么颜色 */
static HMENU mk_menu;
static int mk_step;
static void CALLBACK mk_line(HWND w, UINT m, UINT_PTR id, DWORD t)
{
    HWND menu = NULL;
    RECT r, win;
    HDC screen, mem;
    HBITMAP bits, old;
    int x, y, wide = 12, high;
    (void)m; (void)t;
    if (mk_step++ < 2) return;
    KillTimer(w, id);
    while ((menu = FindWindowExW(NULL, menu, L"#32768", NULL)) != NULL) if (IsWindowVisible(menu)) break;
    if (!menu) { EndMenu(); return; }
    GetWindowRect(menu, &win); GetMenuItemRect(NULL, mk_menu, 0, &r);
    high = win.bottom - win.top; screen = GetDC(NULL); mem = CreateCompatibleDC(screen); bits = CreateCompatibleBitmap(screen, wide, high); old = SelectObject(mem, bits);
    BitBlt(mem, 0, 0, wide, high, screen, r.right - 3, win.top, SRCCOPY); ReleaseDC(NULL, screen);
    om_log("high=%d", high);
    for (x = 0; x < wide; x++) {
        COLORREF back = GetPixel(mem, 0, high / 2), c = GetPixel(mem, x, high / 2);
        int top = -1, bottom = -1;
        if (c == back) continue;
        for (y = 1; y < high - 1; y++) if (GetPixel(mem, x, y) == c) { if (top < 0) top = y; bottom = y; }
        om_log("%d:%06lx,%d-%d", x - 3, c, top, high - bottom);
    }
    SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem);
    EndMenu();
}
static void mk_split(const char *name, HMENU m)
{
    MSG msg;
    mk_menu = m; mk_step = 0; SetTimer(pl_window, 9, 60, mk_line);
    TrackPopupMenu(m, TPM_LEFTALIGN, 100, 100, 0, pl_window, NULL);
    KillTimer(pl_window, 9);
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    printf("Window/menumark_split_%s\t%s\n", name, om_text); om_text[0] = 0;
}

/* 自己画的、带子菜单的一项，右边 22 个点：哪儿和右上角不一样、最深的颜色、底色 */
static int mk_key;
static void CALLBACK mk_tail(HWND w, UINT m, UINT_PTR id, DWORD t)
{
    RECT r;
    HDC screen, mem;
    HBITMAP bits, old;
    COLORREF back, c, dark = 0xffffff;
    int x, y, high;
    (void)m; (void)t;
    if (mk_step++ == 0 && mk_key) { PostMessageW(w, WM_KEYDOWN, VK_DOWN, 1); return; }
    if (mk_step < 4) return;
    KillTimer(w, id); GetMenuItemRect(NULL, mk_menu, 0, &r); high = r.bottom - r.top;
    screen = GetDC(NULL); mem = CreateCompatibleDC(screen); bits = CreateCompatibleBitmap(screen, 22, high); old = SelectObject(mem, bits);
    BitBlt(mem, 0, 0, 22, high, screen, r.right - 22, r.top, SRCCOPY); ReleaseDC(NULL, screen);
    back = GetPixel(mem, 21, 0);
    for (y = 4; y < high - 4; y++) {
        char row[24] = {0};
        for (x = 0; x < 22; x++) { c = GetPixel(mem, x, y); row[x] = c == back ? '.' : '#'; if (c != back && (c & 0xffff) < (dark & 0xffff)) dark = c; }
        om_log("%s", row);
    }
    om_log("back=%06lx dark=%06lx", back, dark);
    SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem);
    EndMenu();
}
static void mk_arrow(const char *name, UINT state, int fill, int key, int high)
{
    HMENU m = CreatePopupMenu(), sub = CreatePopupMenu();
    MSG msg;
    AppendMenuW(sub, MF_STRING, 5, L"In"); AppendMenuW(m, MF_OWNERDRAW | MF_POPUP | state, (UINT_PTR)sub, PL_SIZE(50, high));
    mk_menu = m; mk_step = 0; mk_key = key; pl_fill = fill; SetTimer(pl_window, 9, 60, mk_tail); TrackPopupMenu(m, TPM_LEFTALIGN, 100, 100, 0, pl_window, NULL); KillTimer(pl_window, 9);
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    { char *at = strstr(om_text, " .."); if (!at) at = strstr(om_text, " back"); printf("Window/menumark_arrow_%s\t%s\n", name, at ? at : om_text); }
    om_text[0] = 0; pl_fill = 0; DestroyMenu(m);
}

static void probe_menumark(void)
{
    static const struct { const char *name; int w, h; } sizes[] = {{"13", 13, 13}, {"16", 16, 16}, {"30x40", 30, 40}};
    HBITMAP blue, other = pl_picture(16, 16, 0xff808080, 32), mono;
    HMENU m;
    MENUINFO mi = {0};
    char name[60];
    int k;
    pl_open(); pl_colored = 1; mi.cbSize = sizeof(mi); mi.fMask = MIM_STYLE;
    for (k = 0; k < 3; k++) {
        blue = pl_picture(sizes[k].w, sizes[k].h, 0xff0000ff, 32);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); mk_marks(m, 0, blue, NULL); sprintf(name, "%s_off", sizes[k].name); mk_two(name, m, NULL);
        CheckMenuItem(m, 0, MF_BYPOSITION | MF_CHECKED); if (k == 1) mk_two("16_off_checked", m, NULL); /* 只给了没勾上的，勾上以后 */
        mk_marks(m, 0, NULL, blue); if (k == 1) mk_two("16_on", m, NULL);
        if (k == 1) {
            CheckMenuItem(m, 0, MF_BYPOSITION | MF_UNCHECKED); mk_two("16_on_unchecked", m, NULL);
            AppendMenuW(m, MF_STRING, 2, L"HHHH"); mk_marks(m, 0, blue, other); mk_two("16_both_off", m, NULL);
            mk_marks(m, 0, other, blue); CheckMenuItem(m, 0, MF_BYPOSITION | MF_CHECKED); mk_two("16_both_on", m, NULL);
            CheckMenuRadioItem(m, 0, 1, 0, MF_BYPOSITION); mk_two("16_radio", m, NULL);
            EnableMenuItem(m, 0, MF_BYPOSITION | MF_GRAYED); mk_two("16_gray", m, NULL); EnableMenuItem(m, 0, MF_BYPOSITION | MF_ENABLED);
            /* 另给了 hbmpItem */
            pl_with(m, 0, other); mk_two("16_item", m, NULL);
            pl_with(m, 0, NULL);
        }
        AppendMenuW(m, MF_OWNERDRAW, 9, PL_SIZE(5, 9)); sprintf(name, "%s_old", sizes[k].name); mk_two(name, m, NULL);
        if (k == 1) { EnableMenuItem(m, 0, MF_BYPOSITION | MF_GRAYED); mk_two("16_old_gray", m, NULL); }
        DestroyMenu(m); DeleteObject(blue);
    }
    /* 用不上的那张也占地方吗；和没给的、自带勾的、另带图的在一起；不留记号那一栏的；旧样式里够不够 15 */
    blue = pl_picture(8, 8, 0xff0000ff, 32); m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); mk_marks(m, 0, blue, NULL); AppendMenuW(m, MF_STRING, 2, L"HHHH"); mk_two("8_and_plain", m, NULL);
    pl_with(m, 1, other); mk_marks(m, 1, other, NULL); mk_two("8_and_both", m, NULL); DestroyMenu(m); DeleteObject(blue);
    blue = pl_picture(30, 40, 0xff0000ff, 32);
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); mk_marks(m, 0, NULL, blue); mk_two("30_on_unchecked", m, NULL); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING | MF_CHECKED, 1, L"HHHH"); mk_marks(m, 0, blue, NULL); mk_two("30_off_checked", m, NULL); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); mk_marks(m, 0, blue, NULL); AppendMenuW(m, MF_STRING | MF_CHECKED, 2, L"HHHH"); mk_two("30_and_check", m, NULL);
    pl_with(m, 1, other); mk_two("30_and_item", m, NULL); AppendMenuW(m, MF_STRING, 3, L"HHHH"); mk_two("30_item_plain", m, NULL); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); pl_with(m, 0, blue); mk_marks(m, 0, other, NULL); mk_two("item_30", m, NULL); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); mk_marks(m, 0, blue, NULL); mi.dwStyle = MNS_NOCHECK; SetMenuInfo(m, &mi); mk_two("nocheck", m, NULL); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); mk_marks(m, 0, blue, NULL); pl_with(m, 0, other); mi.dwStyle = MNS_CHECKORBMP; SetMenuInfo(m, &mi); mk_two("either", m, NULL);
    CheckMenuItem(m, 0, MF_BYPOSITION | MF_CHECKED); mk_marks(m, 0, NULL, blue); mk_two("either_checked", m, NULL); mi.dwStyle = 0; DestroyMenu(m);
    DeleteObject(blue);
    for (k = 15; k <= 20; k += 5) {
        blue = pl_picture(k, k, 0xff0000ff, 32);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); mk_marks(m, 0, blue, NULL); AppendMenuW(m, MF_OWNERDRAW, 9, PL_SIZE(5, 9)); sprintf(name, "%d_old", k); mk_two(name, m, NULL);
        if (k == 20) { pl_with(m, 0, other); mk_two("20_old_item", m, NULL); }
        DestroyMenu(m); DeleteObject(blue);
    }
    /* 旧样式里灰的：深的、浅的点各是什么颜色 */
    pl_colored = 0; m = CreatePopupMenu(); AppendMenuW(m, MF_STRING | MF_GRAYED, 1, L" "); AppendMenuW(m, MF_OWNERDRAW, 9, PL_SIZE(5, 9)); pl_ink = 7;
    for (k = 0; k < 8; k++) {
        static const DWORD colors[] = {0xff000000, 0xff404040, 0xff808080, 0xffffffff, 0xffff0000, 0xff00ff00, 0xffffff00, 0x80000000};
        blue = pl_picture(16, 16, colors[k], 32); mk_marks(m, 0, blue, NULL); pl_spot = 8; sprintf(name, "mark_old_gray_%lx", colors[k]); pl_show(name, m, NULL, NULL); DeleteObject(blue);
    }
    blue = pl_picture(16, 16, 0xff000000, 32); mk_marks(m, 0, blue, NULL); for (k = 0; k <= 16; k += k == 1 ? 14 : 1) { pl_spot = k; sprintf(name, "mark_old_gray_at_%d", k); pl_show(name, m, NULL, NULL); } DeleteObject(blue);
    DestroyMenu(m); mono = mk_mono(16, 16); m = CreatePopupMenu(); AppendMenuW(m, MF_STRING | MF_GRAYED, 1, L" "); mk_marks(m, 0, mono, NULL); AppendMenuW(m, MF_OWNERDRAW, 9, PL_SIZE(5, 9));
    pl_ink = 6; pl_show("mark_mono_old_gray_dots", m, NULL, NULL); pl_ink = 7; for (k = 4; k <= 16; k += 12) { pl_spot = k; sprintf(name, "mark_mono_old_gray_at_%d", k); pl_show(name, m, NULL, NULL); } DestroyMenu(m); DeleteObject(mono); pl_colored = 1;
    /* 黑白的：灰、选中、旧样式 */
    pl_colored = 0; mono = mk_mono(16, 16); pl_ink = 6;
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L" "); mk_marks(m, 0, mono, NULL); pl_show("mark_mono_dots", m, NULL, NULL);
    pl_ink = 7; for (k = 6; k <= 20; k += 14) { pl_spot = k; sprintf(name, "mark_mono_at_%d", k); pl_show(name, m, NULL, NULL); }
    EnableMenuItem(m, 0, MF_BYPOSITION | MF_GRAYED); pl_spot = 6; pl_show("mark_mono_gray", m, NULL, NULL); EnableMenuItem(m, 0, MF_BYPOSITION | MF_ENABLED);
    mk_marks(m, 0, NULL, NULL); pl_with(m, 0, mono); pl_ink = 6; pl_show("mark_mono_item_dots", m, NULL, NULL); /* 黑白的 hbmpItem */
    pl_ink = 7; for (k = 6; k <= 20; k += 14) { pl_spot = k; sprintf(name, "mark_mono_item_at_%d", k); pl_show(name, m, NULL, NULL); }
    pl_with(m, 0, NULL); mk_marks(m, 0, mono, NULL);
    AppendMenuW(m, MF_OWNERDRAW, 9, PL_SIZE(5, 9)); pl_ink = 6; pl_show("mark_mono_old_dots", m, NULL, NULL);
    pl_ink = 7; for (k = 4; k <= 18; k += 14) { pl_spot = k; sprintf(name, "mark_mono_old_at_%d", k); pl_show(name, m, NULL, NULL); }
    pl_ink = 0; DestroyMenu(m); DeleteObject(mono);
    /* 分栏的竖线 */
    m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); AppendMenuW(m, MF_STRING, 2, L"HHHH"); AppendMenuW(m, MF_STRING | MF_MENUBARBREAK, 3, L"HHHH"); mk_split("bar", m);
    pl_show("mark_columns_bar", m, NULL, NULL); ModifyMenuW(m, 2, MF_BYPOSITION | MF_STRING | MF_MENUBREAK, 3, L"HHHH"); mk_split("plain", m); DestroyMenu(m);
    /* 只要有分栏的就是旧样式吗；头一项写了分栏的；分隔线、快捷键那一栏 */
    pl_ink = 0; m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); AppendMenuW(m, MF_STRING | MF_MENUBREAK, 2, L"HHHH"); mk_split("break", m); mk_two("columns_break", m, NULL); DestroyMenu(m);
    pl_ink = 0; m = CreatePopupMenu(); AppendMenuW(m, MF_STRING | MF_MENUBARBREAK, 1, L"HHHH"); AppendMenuW(m, MF_STRING, 2, L"HHHH"); mk_two("columns_first", m, NULL); DestroyMenu(m);
    m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(50, 23)); AppendMenuW(m, MF_OWNERDRAW, 2, PL_SIZE(50, 23)); AppendMenuW(m, MF_OWNERDRAW | MF_MENUBARBREAK, 3, PL_SIZE(50, 23)); mk_split("own_bar", m);
    AppendMenuW(m, MF_STRING | MF_MENUBREAK, 4, L"HH"); AppendMenuW(m, MF_STRING | MF_MENUBARBREAK, 5, L"HH"); mk_menu = m; mk_split("own_mixed", m); DestroyMenu(m);
    /* 自己画的项带子菜单的：箭头还是系统画，在 WM_DRAWITEM 以后、用同一个 DC？ */
    mk_arrow("plain", 0, 0, 0, 23); mk_arrow("fill", 0, 1, 0, 23); mk_arrow("clip", 0, 2, 0, 23); mk_arrow("colors", 0, 3, 0, 23); mk_arrow("origin", 0, 4, 0, 23);
    mk_arrow("gray", MF_GRAYED, 1, 0, 23); mk_arrow("selected", 0, 1, 1, 23); mk_arrow("tall", 0, 1, 0, 40); mk_arrow("low", 0, 1, 0, 14);
    /* 什么时候重新问多大：换成自己画的图、再给一次、拿掉再给、给张位图再换回来、改成平常的项再改回自己画的 */
    {
        static const char *steps[] = {"own", "callback", "same", "off", "back", "picture", "back2", "string", "own2"};
        MENUITEMINFOW i = {0};
        i.cbSize = sizeof(i); m = CreatePopupMenu(); AppendMenuW(m, MF_OWNERDRAW, 1, PL_SIZE(50, 23));
        for (k = 0; k < 9; k++) {
            if (k && k < 7) { i.fMask = MIIM_BITMAP; i.hbmpItem = k == 3 ? NULL : k == 5 ? other : HBMMENU_CALLBACK; SetMenuItemInfoW(m, 0, TRUE, &i); }
            if (k == 7) ModifyMenuW(m, 0, MF_BYPOSITION | MF_STRING, 1, L"HHHH");
            if (k == 8) ModifyMenuW(m, 0, MF_BYPOSITION | MF_OWNERDRAW, 1, PL_SIZE(60, 25));
            sprintf(name, "mark_ask_%s", steps[k]); pl_show(name, m, NULL, NULL);
        }
        DestroyMenu(m);
    }
    DestroyWindow(pl_window); DeleteObject(other); pl_colored = 0; om_text[0] = 0;
    /* 自己画的默认项、勾上的默认项、变灰的默认项；菜单栏上的 */
    {
        MENUITEMINFOW i = {0};
        HMENU bar = CreateMenu();
        WNDCLASSW wc = {0};
        wc.lpfnWndProc = om_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieMenuMark"; wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); RegisterClassW(&wc);
        i.cbSize = sizeof(i); i.fMask = MIIM_BITMAP; i.hbmpItem = HBMMENU_CALLBACK;
        om_sub = m = CreatePopupMenu(); om_bar = bar;
        for (k = 1; k <= 3; k++) AppendMenuW(m, MF_OWNERDRAW, (UINT_PTR)k, (LPCWSTR)1);
        AppendMenuW(bar, MF_OWNERDRAW, 7, (LPCWSTR)1); SetMenuDefaultItem(bar, 7, FALSE);
        om_window = CreateWindowW(wc.lpszClassName, L"mark", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 70, 400, 260, NULL, bar, wc.hInstance, NULL);
        SetForegroundWindow(om_window); om_pump(200); om_on = 1; RedrawWindow(om_window, NULL, NULL, RDW_INVALIDATE | RDW_FRAME | RDW_UPDATENOW); om_pump(50); om_on = 0;
        printf("Window/menumark_default_bar\t%s\n", om_text); om_text[0] = 0;
        for (k = 0; k < 4; k++) {
            static const char *kinds[] = {"plain", "checked", "gray", "callback"};
            SetMenuDefaultItem(m, 0, TRUE); if (k == 1) CheckMenuItem(m, 0, MF_BYPOSITION | MF_CHECKED); if (k == 2) EnableMenuItem(m, 0, MF_BYPOSITION | MF_GRAYED);
            if (k == 3) { ModifyMenuW(m, 0, MF_BYPOSITION | MF_STRING, 1, L"H"); SetMenuItemInfoW(m, 0, TRUE, &i); SetMenuDefaultItem(m, 0, TRUE); }
            om_on = 1; om_step = 4; SetTimer(om_window, 5, 150, om_timer); TrackPopupMenu(m, TPM_LEFTALIGN, 200, 200, 0, om_window, NULL); KillTimer(om_window, 5); om_on = 0;
            printf("Window/menumark_default_%s\t%s\n", kinds[k], om_text); om_text[0] = 0;
        }
        DestroyMenu(m);
        /* 带子菜单又自己给了 ID 的：问大小、叫画的时候说的是哪个 */
        {
            HMENU inner = CreatePopupMenu();
            AppendMenuW(inner, MF_STRING, 5, L"In"); om_sub = inner; m = CreatePopupMenu();
            i.fMask = MIIM_FTYPE | MIIM_ID | MIIM_SUBMENU | MIIM_DATA; i.fType = MFT_OWNERDRAW; i.wID = 77; i.hSubMenu = inner; i.dwItemData = 1; InsertMenuItemW(m, 0, TRUE, &i);
            AppendMenuW(m, MF_POPUP | MF_OWNERDRAW, (UINT_PTR)CreatePopupMenu(), (LPCWSTR)1); i.fMask = MIIM_ID; i.wID = 78; SetMenuItemInfoW(m, 1, TRUE, &i);
            om_on = 1; om_step = 4; SetTimer(om_window, 5, 150, om_timer); TrackPopupMenu(m, TPM_LEFTALIGN, 200, 200, 0, om_window, NULL); KillTimer(om_window, 5);
            printf("Window/menumark_sub_id\t%s\n", om_text); om_text[0] = 0;
            i.fMask = MIIM_FTYPE | MIIM_ID | MIIM_SUBMENU | MIIM_DATA; i.wID = 79; i.hSubMenu = inner; InsertMenuItemW(bar, 0, TRUE, &i); DrawMenuBar(om_window); om_pump(50); om_on = 0;
            printf("Window/menumark_sub_id_bar\t%s\n", om_text); om_text[0] = 0;
            RemoveMenu(bar, 0, MF_BYPOSITION); DestroyMenu(m);
        }
        DestroyWindow(om_window); om_sub = om_bar = NULL;
    }
}
