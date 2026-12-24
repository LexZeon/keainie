/* SPDX-License-Identifier: MIT
 * 老式界面程序启动时顺手问的几样：照 DPI 算的度量（文档「GetSystemMetricsForDpi」「AdjustWindowRectExForDpi」「SystemParametersInfoForDpi」）、
 * 最后激活的弹出窗口（「GetLastActivePopup」）、一组单选的菜单项（「CheckMenuRadioItem」）、程序在任务栏上的名字
 * （「SetCurrentProcessExplicitAppUserModelID」）。window.c 在 probe_defproc() 以后调 probe_bits()。 */

/* 和屏幕多大没关系的那些 */
static const int bi_metrics[] = {2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 20, 21, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 71, 72, 92};

static void bi_dpi(void)
{
    static const UINT dpis[] = {96, 120, 144, 168, 192, 240, 288, 0, 97};
    static const DWORD styles[] = {WS_OVERLAPPEDWINDOW, WS_CAPTION, WS_BORDER, WS_DLGFRAME, WS_THICKFRAME, WS_CHILD, WS_POPUP};
    int (WINAPI *metric)(int, UINT) = (void *)GetProcAddress(GetModuleHandleW(L"user32.dll"), "GetSystemMetricsForDpi");
    BOOL (WINAPI *adjust)(RECT *, DWORD, BOOL, DWORD, UINT) = (void *)GetProcAddress(GetModuleHandleW(L"user32.dll"), "AdjustWindowRectExForDpi");
    BOOL (WINAPI *info)(UINT, UINT, void *, UINT, UINT) = (void *)GetProcAddress(GetModuleHandleW(L"user32.dll"), "SystemParametersInfoForDpi");
    size_t i, k;
    if (!metric || !adjust || !info) { printf("Window/bits_dpi\tmissing\n"); return; }
    for (i = 0; i < sizeof(dpis) / sizeof(dpis[0]); i++) {
        printf("Window/bits_metric_%u\t", dpis[i]);
        SetLastError(0xdead);
        for (k = 0; k < sizeof(bi_metrics) / sizeof(bi_metrics[0]); k++) {
            int v = metric(bi_metrics[k], dpis[i]), plain = GetSystemMetrics(bi_metrics[k]);
            if (dpis[i] == 96 ? v != plain : 1) printf(" %d=%d", bi_metrics[k], v);
        }
        k = GetLastError(); /* 做成了的动不动错误码不管 */
        printf(" screen=%d error=%d\n", metric(SM_CXSCREEN, dpis[i]) == GetSystemMetrics(SM_CXSCREEN), dpis[i] ? 0 : (int)k);
    }
    for (i = 0; i < 5; i++) {
        printf("Window/bits_adjust_%u\t", dpis[i]);
        for (k = 0; k < sizeof(styles) / sizeof(styles[0]) * 4; k++) {
            RECT r = {100, 100, 200, 200};
            BOOL done = adjust(&r, styles[k / 4], (k & 1) && !(styles[k / 4] & WS_CHILD), (k & 2) ? WS_EX_CLIENTEDGE | WS_EX_TOOLWINDOW : 0, dpis[i]);
            printf(" %d:%ld,%ld,%ld,%ld", done, r.left, r.top, r.right, r.bottom);
        }
        printf("\n");
    }
    {
        RECT r = {100, 100, 200, 200};
        BOOL done;
        SetLastError(0xdead);
        done = adjust(&r, WS_OVERLAPPEDWINDOW, TRUE, 0, 0);
        printf("Window/bits_adjust_0\t%d:%ld,%ld,%ld,%ld error=%lu\n", done, r.left, r.top, r.right, r.bottom, GetLastError());
    }
    for (i = 0; i < 5; i++) {
        NONCLIENTMETRICSW n;
        LOGFONTW f;
        ICONMETRICSW ic;
        BOOL a, b, c;
        ZeroMemory(&n, sizeof(n)); n.cbSize = sizeof(n);
        ZeroMemory(&f, sizeof(f));
        ZeroMemory(&ic, sizeof(ic)); ic.cbSize = sizeof(ic);
        a = info(SPI_GETNONCLIENTMETRICS, sizeof(n), &n, 0, dpis[i]);
        b = info(SPI_GETICONTITLELOGFONT, sizeof(f), &f, 0, dpis[i]);
        c = info(SPI_GETICONMETRICS, sizeof(ic), &ic, 0, dpis[i]);
        printf("Window/bits_spi_%u\t%d border=%d scroll=%d,%d caption=%d,%d small=%d,%d menu=%d,%d fonts=%ld,%ld,%ld,%ld,%ld pad=%d icon=%d:%ld:%ls metrics=%d:%d,%d\n", dpis[i], a,
               n.iBorderWidth, n.iScrollWidth, n.iScrollHeight, n.iCaptionWidth, n.iCaptionHeight, n.iSmCaptionWidth, n.iSmCaptionHeight,
               n.iMenuWidth, n.iMenuHeight, n.lfCaptionFont.lfHeight, n.lfSmCaptionFont.lfHeight, n.lfMenuFont.lfHeight, n.lfStatusFont.lfHeight,
               n.lfMessageFont.lfHeight, n.iPaddedBorderWidth, b, f.lfHeight, f.lfFaceName, c, ic.iHorzSpacing, ic.iVertSpacing);
    }
}

static HWND bi_owner, bi_one, bi_two;
static const char *bi_who(HWND w)
{
    return w == NULL ? "0" : w == bi_owner ? "O" : w == bi_one ? "1" : w == bi_two ? "2" : "x";
}

static void bi_popup(void)
{
    WNDCLASSW wc = {0};
    HWND child;
    DWORD error;
    HWND w;
    wc.lpfnWndProc = DefWindowProcW; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieBits";
    RegisterClassW(&wc);
    bi_owner = CreateWindowW(wc.lpszClassName, L"O", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 30, 30, 200, 160, NULL, NULL, wc.hInstance, NULL);
    child = CreateWindowW(wc.lpszClassName, L"c", WS_CHILD | WS_VISIBLE, 0, 0, 20, 20, bi_owner, NULL, wc.hInstance, NULL);
    printf("Window/bits_popup\tnone=%s child=%d", bi_who(GetLastActivePopup(bi_owner)), GetLastActivePopup(child) == child);
    bi_one = CreateWindowW(wc.lpszClassName, L"1", WS_POPUP | WS_CAPTION, 40, 40, 100, 80, bi_owner, NULL, wc.hInstance, NULL);
    printf(" made=%s", bi_who(GetLastActivePopup(bi_owner)));
    ShowWindow(bi_one, SW_SHOWNOACTIVATE); printf(" shown=%s", bi_who(GetLastActivePopup(bi_owner)));
    SetActiveWindow(bi_one); printf(" active=%s", bi_who(GetLastActivePopup(bi_owner)));
    SetActiveWindow(bi_owner); printf(" back=%s", bi_who(GetLastActivePopup(bi_owner)));
    SetActiveWindow(bi_one);
    bi_two = CreateWindowW(wc.lpszClassName, L"2", WS_POPUP | WS_CAPTION | WS_VISIBLE, 50, 50, 100, 80, bi_one, NULL, wc.hInstance, NULL);
    printf(" nested=%s,%s,%s", bi_who(GetLastActivePopup(bi_owner)), bi_who(GetLastActivePopup(bi_one)), bi_who(GetLastActivePopup(bi_two)));
    ShowWindow(bi_two, SW_HIDE); printf(" hidden=%s,%s", bi_who(GetLastActivePopup(bi_owner)), bi_who(GetLastActivePopup(bi_one)));
    printf(" now=%s", bi_who(GetActiveWindow()));
    DestroyWindow(bi_two); printf(" gone=%s,%s", bi_who(GetLastActivePopup(bi_owner)), bi_who(GetLastActivePopup(bi_one)));
    DestroyWindow(bi_one); printf(" all=%s", bi_who(GetLastActivePopup(bi_owner)));
    SetLastError(0xdead);
    w = GetLastActivePopup((HWND)(ULONG_PTR)0x7ffe1234); error = GetLastError();
    printf(" bad=%s,%lu\n", bi_who(w), error);
    DestroyWindow(bi_owner);
}

static void bi_items(HMENU m)
{
    int i, count = GetMenuItemCount(m);
    for (i = 0; i < count; i++) {
        MENUITEMINFOW it = {0};
        it.cbSize = sizeof(it); it.fMask = MIIM_FTYPE | MIIM_STATE;
        GetMenuItemInfoW(m, i, TRUE, &it);
        printf(" %x/%x", it.fType, it.fState);
    }
}

static void bi_radio(void)
{
    static const struct { const char *name; UINT first, last, check, flags; } asks[] = {
        {"command", 101, 104, 102, MF_BYCOMMAND}, {"command_move", 101, 104, 104, MF_BYCOMMAND}, {"position", 0, 3, 1, MF_BYPOSITION},
        {"position_part", 1, 2, 2, MF_BYPOSITION}, {"outside", 0, 2, 5, MF_BYPOSITION}, {"missing", 201, 204, 203, MF_BYCOMMAND},
        {"backwards", 3, 0, 1, MF_BYPOSITION}, {"past_end", 0, 99, 1, MF_BYPOSITION}, {"with_separator", 0, 6, 4, MF_BYPOSITION},
        {"submenu", 0, 7, 7, MF_BYPOSITION}, {"inside_submenu", 301, 302, 302, MF_BYCOMMAND}};
    size_t i;
    BOOL done;
    DWORD error;
    for (i = 0; i < sizeof(asks) / sizeof(asks[0]); i++) {
        HMENU m = CreatePopupMenu(), sub = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, 101, L"a"); AppendMenuW(m, MF_STRING, 102, L"b"); AppendMenuW(m, MF_STRING | MF_CHECKED, 103, L"c");
        AppendMenuW(m, MF_STRING, 104, L"d"); AppendMenuW(m, MF_SEPARATOR, 0, NULL); AppendMenuW(m, MF_STRING | MF_GRAYED, 105, L"e");
        AppendMenuW(m, MF_STRING | MF_CHECKED, 106, L"f");
        AppendMenuW(sub, MF_STRING, 301, L"s"); AppendMenuW(sub, MF_STRING, 302, L"t"); AppendMenuW(m, MF_POPUP, (UINT_PTR)sub, L"g");
        SetLastError(0xdead);
        done = CheckMenuRadioItem(m, asks[i].first, asks[i].last, asks[i].check, asks[i].flags); error = GetLastError();
        printf("Window/bits_radio_%s\t%d error=%lu", asks[i].name, done, error);
        bi_items(m); printf(" |"); bi_items(sub);
        /* 再选一次别的：原来那个的圆点样式还在不在 */
        if (i == 0) { CheckMenuRadioItem(m, 101, 104, 101, MF_BYCOMMAND); printf(" then"); bi_items(m); }
        printf("\n");
        DestroyMenu(m);
    }
    {
        /* 命令的号不挨着：范围按号算还是按位置算 */
        HMENU m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, 104, L"a"); AppendMenuW(m, MF_STRING | MF_CHECKED, 101, L"b"); AppendMenuW(m, MF_STRING | MF_CHECKED, 109, L"c");
        AppendMenuW(m, MF_STRING | MF_CHECKED, 103, L"d"); AppendMenuW(m, MF_STRING | MF_CHECKED, 102, L"e");
        done = CheckMenuRadioItem(m, 101, 103, 102, MF_BYCOMMAND);
        printf("Window/bits_radio_mixed\t%d", done); bi_items(m);
        done = CheckMenuRadioItem(m, 101, 103, 109, MF_BYCOMMAND);
        printf(" then %d", done); bi_items(m);
        done = CheckMenuRadioItem(m, 101, 110, 103, MF_BYCOMMAND); error = GetLastError();
        printf(" then %d error=%lu", done, error); bi_items(m);
        printf("\n");
        DestroyMenu(m);
    }
    SetLastError(0xdead);
    done = CheckMenuRadioItem((HMENU)(ULONG_PTR)0x1234, 0, 1, 0, MF_BYPOSITION); error = GetLastError();
    printf("Window/bits_radio_bad\t%d error=%lu\n", done, error);
}

static void bi_app_id(void)
{
    HMODULE shell = LoadLibraryW(L"shell32.dll");
    HRESULT (WINAPI *set)(LPCWSTR) = (void *)GetProcAddress(shell, "SetCurrentProcessExplicitAppUserModelID");
    HRESULT (WINAPI *get)(LPWSTR *) = (void *)GetProcAddress(shell, "GetCurrentProcessExplicitAppUserModelID");
    HRESULT a, b;
    LPWSTR text = (LPWSTR)(ULONG_PTR)1;
    WCHAR name[200];
    int i;
    if (!set || !get) { printf("Window/bits_app_id\tmissing\n"); return; }
    a = get(&text); printf("Window/bits_app_id\tnone=%lx,%d", (unsigned long)a, text != NULL);
    a = set(L"Keainie.Probe.One"); text = NULL; b = get(&text);
    printf(" set=%lx get=%lx,%ls", (unsigned long)a, (unsigned long)b, text ? text : L"(null)");
    for (i = 0; i < 199; i++) name[i] = L'a' + i % 26;
    for (i = 126; i <= 130; i++) {
        WCHAR kept = name[i];
        name[i] = 0; a = set(name); name[i] = kept;
        text = NULL; b = get(&text);
        printf(" %d=%lx,%d", i, (unsigned long)a, text ? (int)lstrlenW(text) : -1);
    }
    a = set(L""); text = NULL; b = get(&text); printf(" empty=%lx,%lx,%d", (unsigned long)a, (unsigned long)b, text ? (int)lstrlenW(text) : -1);
    a = set(L"with space"); printf(" space=%lx", (unsigned long)a);
    a = set(NULL); text = NULL; b = get(&text); printf(" null=%lx,%lx\n", (unsigned long)a, (unsigned long)b);
}

static void probe_bits(void)
{
    bi_dpi();
    bi_popup();
    bi_radio();
    bi_app_id();
}
