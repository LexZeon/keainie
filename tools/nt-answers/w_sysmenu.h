/* SPDX-License-Identifier: MIT
 * 窗口菜单、图案画刷和几样零碎（里程碑 M9：VLC 开窗口时要的）。文档「GetSystemMenu」「WM_INITMENU」「CreatePatternBrush」
 * 「SetBrushOrgEx」「LOGBRUSH」「FlashWindowEx」「GetCaretBlinkTime」「SetThreadExecutionState」「GetUserDefaultUILanguage」。
 * 菜单上的字跟系统语言走，只打号、样子和有几项。window.c 在 probe_fontlist() 以后调 probe_sysmenu()。 */
static void sm_items(const char *name, HMENU m)
{
    int i, n = m ? GetMenuItemCount(m) : -2;
    printf("Window/sysmenu_%s\tmenu=%d n=%d", name, m != NULL, n);
    for (i = 0; i < n && i < 12; i++) {
        MENUITEMINFOW mi;
        WCHAR text[80];
        memset(&mi, 0, sizeof mi);
        mi.cbSize = sizeof mi;
        mi.fMask = MIIM_ID | MIIM_STATE | MIIM_FTYPE | MIIM_BITMAP | MIIM_STRING;
        mi.dwTypeData = text;
        mi.cch = 80;
        GetMenuItemInfoW(m, i, TRUE, &mi);
        printf(" %x:t%x:s%x:b%ld:%d", mi.wID, mi.fType, mi.fState, (long)(LONG_PTR)mi.hbmpItem, mi.cch > 0);
    }
    printf("\n");
}

static HWND sm_make(DWORD style, DWORD ex)
{
    return CreateWindowExW(ex, L"KeainieSysMenu", L"m", style, 100, 100, 300, 200, NULL, NULL, GetModuleHandleW(NULL), NULL);
}

static void sm_pixels(const char *name, HDC mem, DWORD *bits)
{
    int x, y;
    GdiFlush();
    printf("Window/pattern_%s\t", name);
    for (y = 0; y < 6; y++) {
        for (x = 0; x < 12; x++) printf("%c", (bits[y * 16 + x] & 0xffffff) == 0xff0000 ? 'r' : (bits[y * 16 + x] & 0xffffff) == 0x00ff00 ? 'g'
                                        : (bits[y * 16 + x] & 0xffffff) == 0x0000ff ? 'b' : (bits[y * 16 + x] & 0xffffff) == 0xffffff ? 'w'
                                        : (bits[y * 16 + x] & 0xffffff) == 0 ? '.' : '?');
        printf(y < 5 ? "/" : "\n");
    }
    (void)mem;
}

static void probe_sysmenu(void)
{
    WNDCLASSW wc;
    HWND w, plain, child;
    HMENU m, again;
    RECT all = {0, 0, 16, 16}, part = {3, 1, 9, 5};
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieSysMenu";
    RegisterClassW(&wc);

    w = sm_make(WS_OVERLAPPEDWINDOW, 0);
    m = GetSystemMenu(w, FALSE);
    sm_items("overlapped", m);
    again = GetSystemMenu(w, FALSE);
    printf("Window/sysmenu_handle\tsame=%d is=%d bar=%d default=%d\n", m == again, IsMenu(m), GetMenu(w) == NULL, (int)GetMenuDefaultItem(m, FALSE, 0));
    printf("Window/sysmenu_change\tdelete=%d enable=%d append=%d", DeleteMenu(m, SC_CLOSE, MF_BYCOMMAND), EnableMenuItem(m, SC_SIZE, MF_BYCOMMAND | MF_GRAYED),
           AppendMenuW(m, MF_STRING, 0x1230, L"x"));
    printf(" n=%d\n", GetMenuItemCount(GetSystemMenu(w, FALSE)));
    SetLastError(0xdead);
    again = GetSystemMenu(w, TRUE);
    printf("Window/sysmenu_revert\tanswer=%d e%lx old=%d", again != NULL, GetLastError(), IsMenu(m));
    m = GetSystemMenu(w, FALSE);
    printf(" n=%d\n", GetMenuItemCount(m));
    /* 初始化窗口菜单时照窗口的样子把不能用的变灰 */
    SendMessageW(w, WM_INITMENU, (WPARAM)m, 0);
    SendMessageW(w, WM_INITMENUPOPUP, (WPARAM)m, MAKELPARAM(0, 1));
    sm_items("after_init", m);
    DestroyWindow(w);
    printf("Window/sysmenu_gone\tis=%d\n", IsMenu(m));

    plain = sm_make(WS_POPUP, 0);
    SetLastError(0xdead);
    m = GetSystemMenu(plain, FALSE);
    printf("Window/sysmenu_popup\tmenu=%d e%lx\n", m != NULL, GetLastError());
    DestroyWindow(plain);
    w = sm_make(WS_POPUP | WS_SYSMENU, 0);
    sm_items("popup_sysmenu", GetSystemMenu(w, FALSE));
    child = CreateWindowExW(0, L"KeainieSysMenu", L"c", WS_CHILD | WS_SYSMENU, 0, 0, 50, 50, w, NULL, wc.hInstance, NULL);
    sm_items("child_sysmenu", GetSystemMenu(child, FALSE));
    DestroyWindow(w);
    wc.style = CS_NOCLOSE;
    wc.lpszClassName = L"KeainieNoClose";
    RegisterClassW(&wc);
    w = CreateWindowExW(0, L"KeainieNoClose", L"m", WS_OVERLAPPEDWINDOW, 100, 100, 300, 200, NULL, NULL, wc.hInstance, NULL);
    sm_items("noclose", GetSystemMenu(w, FALSE));
    DestroyWindow(w);
    SetLastError(0xdead);
    m = GetSystemMenu((HWND)(ULONG_PTR)0x12345678, FALSE);
    printf("Window/sysmenu_bad\tmenu=%d e%lx\n", m != NULL, GetLastError());

    /* 图案画刷：3 乘 2 的彩色图、8 乘 8 的黑白图，起点在哪，GetObject 读回来什么 */
    {
        HDC screen = GetDC(NULL), mem = CreateCompatibleDC(screen), from = CreateCompatibleDC(screen);
        BITMAPINFO bi;
        DWORD *bits = NULL;
        HBITMAP dib, small, mono;
        HGDIOBJ old, old_from;
        HBRUSH brush, colour;
        LOGBRUSH lb;
        POINT was = {-9, -9};
        static const WORD rows[8] = {0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa};
        memset(&bi, 0, sizeof bi);
        bi.bmiHeader.biSize = sizeof bi.bmiHeader;
        bi.bmiHeader.biWidth = 16;
        bi.bmiHeader.biHeight = -16;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        dib = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
        old = SelectObject(mem, dib);
        small = CreateCompatibleBitmap(screen, 3, 2);
        old_from = SelectObject(from, small);
        SetPixel(from, 0, 0, RGB(255, 0, 0));
        SetPixel(from, 1, 0, RGB(0, 255, 0));
        SetPixel(from, 2, 0, RGB(0, 0, 255));
        SetPixel(from, 0, 1, RGB(255, 255, 255));
        SetPixel(from, 1, 1, RGB(0, 0, 0));
        SetPixel(from, 2, 1, RGB(255, 255, 255));
        SelectObject(from, old_from);
        brush = CreatePatternBrush(small);
        FillRect(mem, &all, brush);
        sm_pixels("whole", mem, bits);
        PatBlt(mem, 0, 0, 16, 16, BLACKNESS);
        FillRect(mem, &part, brush);
        sm_pixels("part", mem, bits);
        printf("Window/pattern_origin\tset=%d", SetBrushOrgEx(mem, 1, 1, &was));
        printf(" was=%ld,%ld\n", was.x, was.y);
        FillRect(mem, &all, brush);
        sm_pixels("moved", mem, bits);
        SetBrushOrgEx(mem, 0, 0, NULL);
        /* 建好以后改原来的图，画刷不变；删了原来的图也还能画 */
        old_from = SelectObject(from, small);
        PatBlt(from, 0, 0, 3, 2, BLACKNESS);
        SelectObject(from, old_from);
        DeleteObject(small);
        FillRect(mem, &all, brush);
        sm_pixels("copied", mem, bits);
        memset(&lb, 0x5a, sizeof lb);
        printf("Window/pattern_object\tn=%d", GetObjectW(brush, sizeof lb, &lb));
        printf(" style=%u color=%lx hatch=%d type=%lu\n", lb.lbStyle, lb.lbColor, lb.lbHatch != 0, GetObjectType(brush));
        /* 异或着画 */
        PatBlt(mem, 0, 0, 16, 16, WHITENESS);
        SelectObject(mem, brush);
        PatBlt(mem, 0, 0, 12, 6, PATINVERT);
        sm_pixels("invert", mem, bits);
        SelectObject(mem, GetStockObject(WHITE_BRUSH));
        mono = CreateBitmap(8, 8, 1, 1, rows);
        colour = CreatePatternBrush(mono);
        SetTextColor(mem, RGB(255, 0, 0));
        SetBkColor(mem, RGB(0, 0, 255));
        FillRect(mem, &all, colour);
        sm_pixels("mono", mem, bits);
        SetTextColor(mem, RGB(0, 0, 0));
        SetBkColor(mem, RGB(0, 255, 0));
        FillRect(mem, &all, colour);
        sm_pixels("mono_other_colours", mem, bits);
        SetLastError(0xdead);
        printf("Window/pattern_bad\tnull=%d", CreatePatternBrush(NULL) != NULL);
        printf(" deleted=%d\n", CreatePatternBrush(small) != NULL);
        DeleteObject(brush);
        DeleteObject(colour);
        DeleteObject(mono);
        SelectObject(mem, old);
        DeleteObject(dib);
        DeleteDC(mem);
        DeleteDC(from);
        ReleaseDC(NULL, screen);
    }

    /* 闪窗口、插入符闪多快、别睡、界面语言 */
    {
        FLASHWINFO f = {sizeof f, NULL, FLASHW_TRAY, 1, 0};
        int first, second, bad;
        w = sm_make(WS_OVERLAPPEDWINDOW, 0);
        f.hwnd = w;
        first = FlashWindowEx(&f);
        f.dwFlags = FLASHW_STOP;
        second = FlashWindowEx(&f);
        f.hwnd = (HWND)(ULONG_PTR)0x12345678;
        SetLastError(0xdead);
        bad = FlashWindowEx(&f);
        printf("Window/flash\tinactive=%d stop=%d bad=%d e%lx\n", first, second, bad, GetLastError());
        DestroyWindow(w);
        printf("Window/caret_blink\t%u\n", GetCaretBlinkTime());
    }
    {
        EXECUTION_STATE a = SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        EXECUTION_STATE b = SetThreadExecutionState(ES_SYSTEM_REQUIRED);
        EXECUTION_STATE c = SetThreadExecutionState(ES_CONTINUOUS);
        EXECUTION_STATE d, e;
        SetLastError(0xdead);
        d = SetThreadExecutionState(0x12345);
        e = SetThreadExecutionState(ES_CONTINUOUS);
        printf("Window/execution_state\t%lx %lx %lx bad=%lx after=%lx\n", a, b, c, d, e);
    }
    printf("Window/ui_language\tuser=%04x system=%04x locale=%04lx\n", GetUserDefaultUILanguage(), GetSystemDefaultUILanguage(), GetUserDefaultLCID());
}
