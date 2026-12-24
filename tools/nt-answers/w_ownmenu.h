/* SPDX-License-Identifier: MIT
 * 自己画的菜单项、带图的菜单项（文档「MENUITEMINFOW」「ModifyMenuW」「WM_MEASUREITEM」「WM_DRAWITEM」「MEASUREITEMSTRUCT」「DRAWITEMSTRUCT」
 * 「GetMenuItemRect」）。老式界面库把菜单项改成 MFT_OWNERDRAW，再用 GetMenuString 要原来的字。
 * 先问字、数据、类型怎么互相影响；再问菜单栏、弹出菜单上发的消息和次序。window.c 在 probe_redraw() 以后调 probe_ownmenu()。 */
static HWND om_window;
static HMENU om_bar, om_sub;
static char om_text[6000];
static int om_on;

/* 子菜单的句柄每次不一样，写成 sub */
static const char *om_id(UINT id)
{
    static char text[20];
    if (om_sub && id == (UINT)(UINT_PTR)om_sub) return "sub";
    sprintf(text, "%u", id);
    return text;
}

static void om_log(const char *format, ...)
{
    char one[200];
    va_list args;
    va_start(args, format);
    vsnprintf(one, sizeof(one), format, args);
    va_end(args);
    if (strlen(om_text) + strlen(one) + 2 > sizeof(om_text)) return;
    strcat(om_text, " ");
    strcat(om_text, one);
}

static LRESULT CALLBACK om_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (om_on && m == WM_MEASUREITEM) {
        MEASUREITEMSTRUCT *i = (MEASUREITEMSTRUCT *)lp;
        om_log("measure(%llx):t%u c%u i%s w%u h%u d%llx", (unsigned long long)wp, i->CtlType, i->CtlID, om_id(i->itemID), i->itemWidth, i->itemHeight,
               (unsigned long long)i->itemData);
        i->itemWidth = 40 + (UINT)(i->itemData & 0xff); i->itemHeight = 23;
        return TRUE;
    }
    if (om_on && m == WM_DRAWITEM) {
        DRAWITEMSTRUCT *i = (DRAWITEMSTRUCT *)lp;
        RECT win;
        POINT org;
        GetWindowRect(w, &win); GetViewportOrgEx(i->hDC, &org);
        om_log("draw(%llx):t%u c%u i%s a%x s%x m=%s r=%ld,%ld,%ld,%ld d%llx o=%ld,%ld dc=%s", (unsigned long long)wp, i->CtlType, i->CtlID, om_id(i->itemID),
               i->itemAction, i->itemState, i->hwndItem == (HWND)om_bar ? "bar" : i->hwndItem == (HWND)om_sub ? "sub" : "x", i->rcItem.left, i->rcItem.top,
               i->rcItem.right, i->rcItem.bottom, (unsigned long long)i->itemData, org.x, org.y,
               WindowFromDC(i->hDC) == w ? "w" : WindowFromDC(i->hDC) ? "x" : "0");
        return TRUE;
    }
    if (om_on && (m == WM_INITMENU || m == WM_INITMENUPOPUP || m == WM_UNINITMENUPOPUP || m == WM_EXITMENULOOP || m == WM_ENTERMENULOOP || m == WM_COMMAND))
        om_log("%x", m);
    if (om_on && m == WM_MENUCHAR) om_log("char:%llx", (unsigned long long)wp);
    if (om_on && m == WM_MENUSELECT) om_log("select:%llx", (unsigned long long)wp);
    return DefWindowProcW(w, m, wp, lp);
}

static void om_item(const char *name, HMENU m, UINT pos)
{
    WCHAR text[40] = L"##", old[40] = L"##";
    MENUITEMINFOW a = {0}, b = {0};
    int count = GetMenuStringW(m, pos, text, 40, MF_BYPOSITION), len = GetMenuStringW(m, pos, NULL, 0, MF_BYPOSITION);
    a.cbSize = sizeof(a); a.fMask = MIIM_FTYPE | MIIM_DATA | MIIM_BITMAP | MIIM_STRING | MIIM_STATE | MIIM_ID; a.dwTypeData = NULL;
    GetMenuItemInfoW(m, pos, TRUE, &a);
    b.cbSize = sizeof(b); b.fMask = MIIM_TYPE; b.dwTypeData = old; b.cch = 40;
    GetMenuItemInfoW(m, pos, TRUE, &b);
    printf("Window/ownmenu_%s\tstring=%d,%d,%ls type=%x data=%llx cch=%u bmp=%llx state=%x id=%s old=%x,%u,%s\n", name, count, len, text, a.fType,
           (unsigned long long)a.dwItemData, a.cch, (unsigned long long)(ULONG_PTR)a.hbmpItem, a.fState, om_id(a.wID), b.fType, b.cch,
           b.dwTypeData == old ? (old[0] == L'#' ? "untouched" : "text") : b.dwTypeData == NULL ? "null" : "value");
}

static void om_keep(void)
{
    HMENU m = CreatePopupMenu();
    MENUITEMINFOW i = {0};
    i.cbSize = sizeof(i);
    AppendMenuW(m, MF_STRING, 11, L"&File\tF1");
    om_item("plain", m, 0);
    /* 只改类型 */
    i.fMask = MIIM_FTYPE; i.fType = MFT_OWNERDRAW; SetMenuItemInfoW(m, 0, TRUE, &i); om_item("ftype", m, 0);
    i.fMask = MIIM_DATA; i.dwItemData = 0x77; SetMenuItemInfoW(m, 0, TRUE, &i); om_item("ftype_data", m, 0);
    i.fMask = MIIM_FTYPE; i.fType = MFT_STRING; SetMenuItemInfoW(m, 0, TRUE, &i); om_item("ftype_back", m, 0);
    /* ModifyMenu 换成自己画的：第五个参数是数据 */
    AppendMenuW(m, MF_STRING, 12, L"Two"); ModifyMenuW(m, 1, MF_BYPOSITION | MF_OWNERDRAW, 12, (LPCWSTR)(ULONG_PTR)0x55); om_item("modify", m, 1);
    ModifyMenuW(m, 1, MF_BYPOSITION | MF_STRING, 12, L"Again"); om_item("modify_back", m, 1);
    /* 旧的 MIIM_TYPE */
    AppendMenuW(m, MF_STRING, 13, L"Three"); i.fMask = MIIM_TYPE; i.fType = MFT_OWNERDRAW; i.dwTypeData = (LPWSTR)(ULONG_PTR)0x66; SetMenuItemInfoW(m, 2, TRUE, &i);
    om_item("type", m, 2);
    i.fMask = MIIM_TYPE | MIIM_DATA; i.dwItemData = 0x88; SetMenuItemInfoW(m, 2, TRUE, &i); om_item("type_data", m, 2);
    /* 一开始就是自己画的 */
    AppendMenuW(m, MF_OWNERDRAW, 14, (LPCWSTR)(ULONG_PTR)0x99); om_item("append", m, 3);
    i.fMask = MIIM_STRING; i.dwTypeData = (LPWSTR)L"Late"; SetMenuItemInfoW(m, 3, TRUE, &i); om_item("append_string", m, 3);
    AppendMenuW(m, MF_SEPARATOR, 0, NULL); i.fMask = MIIM_FTYPE; i.fType = MFT_OWNERDRAW | MFT_SEPARATOR; SetMenuItemInfoW(m, 4, TRUE, &i); om_item("separator", m, 4);
    /* 带图的 */
    AppendMenuW(m, MF_STRING, 15, L"Pic"); i.fMask = MIIM_BITMAP; i.hbmpItem = HBMMENU_CALLBACK; SetMenuItemInfoW(m, 5, TRUE, &i); om_item("bitmap", m, 5);
    i.fMask = MIIM_BITMAP; i.hbmpItem = NULL; SetMenuItemInfoW(m, 5, TRUE, &i); om_item("bitmap_off", m, 5);
    AppendMenuW(m, MF_BITMAP, 16, (LPCWSTR)HBMMENU_MBAR_CLOSE); om_item("append_bitmap", m, 6);
    AppendMenuW(m, MF_STRING, 17, NULL); om_item("no_text", m, 7);
    AppendMenuW(m, MF_STRING, 18, L""); om_item("empty_text", m, 8);
    AppendMenuW(m, MF_STRING, 19, L"Null"); i.fMask = MIIM_STRING; i.dwTypeData = NULL; SetMenuItemInfoW(m, 9, TRUE, &i); om_item("text_to_null", m, 9);
    InsertMenuW(m, 0, MF_BYPOSITION | MF_OWNERDRAW | MF_GRAYED, 20, (LPCWSTR)L"Data as text"); 
    {
        MENUITEMINFOW a = {0};
        WCHAR text[20] = L"##";
        a.cbSize = sizeof(a); a.fMask = MIIM_STATE | MIIM_FTYPE; GetMenuItemInfoW(m, 0, TRUE, &a);
        printf("Window/ownmenu_insert\ttype=%x state=%x string=%d,%ls state2=%x\n", a.fType, a.fState, GetMenuStringW(m, 0, text, 20, MF_BYPOSITION), text,
               GetMenuState(m, 0, MF_BYPOSITION));
    }
    /* 子菜单换成自己画的：子菜单还在不在 */
    {
        HMENU sub = CreatePopupMenu(), bar = CreateMenu();
        MENUITEMINFOW a = {0};
        AppendMenuW(sub, MF_STRING, 21, L"in"); AppendMenuW(bar, MF_POPUP, (UINT_PTR)sub, L"&Sub");
        ModifyMenuW(bar, 0, MF_BYPOSITION | MF_OWNERDRAW | MF_POPUP, (UINT_PTR)sub, (LPCWSTR)(ULONG_PTR)0x33);
        a.cbSize = sizeof(a); a.fMask = MIIM_SUBMENU; GetMenuItemInfoW(bar, 0, TRUE, &a);
        om_sub = sub; om_item("popup", bar, 0); om_sub = NULL;
        printf("Window/ownmenu_popup_sub\t%d %d alive=%d\n", GetSubMenu(bar, 0) == sub, a.hSubMenu == sub, IsMenu(sub));
        /* 少了 MF_POPUP：变成普通项 */
        ModifyMenuW(bar, 0, MF_BYPOSITION | MF_OWNERDRAW, 5, (LPCWSTR)(ULONG_PTR)0x34);
        om_item("popup_gone", bar, 0);
        printf("Window/ownmenu_popup_gone_sub\t%d alive=%d\n", GetSubMenu(bar, 0) == NULL, IsMenu(sub));
        DestroyMenu(bar);
    }
    DestroyMenu(m);
}

static void om_print(const char *name)
{
    printf("Window/ownmenu_%s\t%s\n", name, om_text);
    om_text[0] = 0;
}

static void om_pump(int ms)
{
    MSG m;
    DWORD start = GetTickCount();
    while (GetTickCount() - start < (DWORD)ms) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
        Sleep(5);
    }
}

static void om_rects(const char *name, HMENU m, HWND w)
{
    RECT r, win = {0};
    int i;
    GetWindowRect(om_window, &win);
    for (i = 0; i < 2; i++) { /* 头两项是自己画的，宽不看字体 */
        BOOL done = GetMenuItemRect(w, m, i, &r);
        om_log("%d:%ld,%ld,%ld,%ld", done, r.left - win.left, r.top - win.top, r.right - win.left, r.bottom - win.top);
    }
    om_print(name);
}

/* 弹出菜单开着的时候：计时器里往菜单里发键，最后 Esc */
static int om_step;
static void CALLBACK om_timer(HWND w, UINT m, UINT_PTR id, DWORD t)
{
    static const WORD keys[] = {VK_DOWN, VK_DOWN, VK_DOWN, VK_ESCAPE, VK_ESCAPE};
    (void)m; (void)t;
    if (om_step < (int)(sizeof(keys) / sizeof(keys[0]))) {
        om_log("| key %x", keys[om_step]);
        PostMessageW(w, WM_KEYDOWN, keys[om_step], 1);
        om_step++;
    } else { KillTimer(w, id); EndMenu(); }
}

static void probe_ownmenu(void)
{
    WNDCLASSW wc = {0};
    MENUITEMINFOW i = {0};
    om_keep();
    wc.lpfnWndProc = om_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieOwnMenu"; wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassW(&wc);
    om_bar = CreateMenu(); om_sub = CreatePopupMenu();
    AppendMenuW(om_sub, MF_OWNERDRAW, 31, (LPCWSTR)(ULONG_PTR)0x10);
    AppendMenuW(om_sub, MF_STRING, 32, L"Plain");
    AppendMenuW(om_sub, MF_OWNERDRAW | MF_GRAYED, 33, (LPCWSTR)(ULONG_PTR)0x50);
    AppendMenuW(om_sub, MF_OWNERDRAW | MF_CHECKED, 34, (LPCWSTR)(ULONG_PTR)0x20);
    AppendMenuW(om_sub, MF_OWNERDRAW | MF_SEPARATOR, 0, (LPCWSTR)(ULONG_PTR)0x21);
    AppendMenuW(om_bar, MF_POPUP | MF_OWNERDRAW, (UINT_PTR)om_sub, (LPCWSTR)(ULONG_PTR)0x05);
    AppendMenuW(om_bar, MF_OWNERDRAW, 36, (LPCWSTR)(ULONG_PTR)0x06);
    AppendMenuW(om_bar, MF_STRING, 35, L"Mid");
    om_on = 1;
    om_window = CreateWindowW(wc.lpszClassName, L"own", WS_OVERLAPPEDWINDOW, 60, 70, 400, 260, NULL, om_bar, wc.hInstance, NULL);
    om_print("create");
    ShowWindow(om_window, SW_SHOWNORMAL); UpdateWindow(om_window); om_pump(200); om_text[0] = 0; /* 真 Windows 显示的时候菜单栏画两遍，我们一遍 */
    om_rects("bar_rects", om_bar, om_window);
    DrawMenuBar(om_window); om_pump(50); om_print("draw_bar");
    EnableMenuItem(om_bar, 36, MF_GRAYED); DrawMenuBar(om_window); om_pump(50); om_print("draw_bar_gray");
    RedrawWindow(om_window, NULL, NULL, RDW_INVALIDATE | RDW_FRAME | RDW_UPDATENOW); om_pump(50); om_print("redraw_frame");
    SetForegroundWindow(om_window); om_pump(100); om_text[0] = 0;
    om_step = 0; SetTimer(om_window, 5, 150, om_timer);
    {
        BOOL r = TrackPopupMenu(om_sub, TPM_LEFTALIGN, 200, 200, 0, om_window, NULL);
        om_log("r=%d", r);
    }
    KillTimer(om_window, 5); om_print("popup_track");
    om_step = 0; SetTimer(om_window, 5, 150, om_timer);
    TrackPopupMenu(om_sub, TPM_LEFTALIGN | TPM_NONOTIFY, 200, 200, 0, om_window, NULL);
    KillTimer(om_window, 5); om_print("popup_again");
    /* 带图的项：HBMMENU_CALLBACK 只画图那一块 */
    DeleteMenu(om_sub, 0, MF_BYPOSITION); DeleteMenu(om_sub, 1, MF_BYPOSITION); DeleteMenu(om_sub, 1, MF_BYPOSITION); DeleteMenu(om_sub, 1, MF_BYPOSITION);
    i.cbSize = sizeof(i); i.fMask = MIIM_BITMAP | MIIM_DATA; i.hbmpItem = HBMMENU_CALLBACK; i.dwItemData = 0x12; SetMenuItemInfoW(om_sub, 0, TRUE, &i);
    om_step = 1; SetTimer(om_window, 5, 150, om_timer);
    TrackPopupMenu(om_sub, TPM_LEFTALIGN, 200, 200, 0, om_window, NULL);
    KillTimer(om_window, 5); om_print("popup_callback_bitmap");
    om_on = 0;
    DestroyWindow(om_window);
}
