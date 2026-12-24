/* SPDX-License-Identifier: MIT
 * 界面库开门时问窗口的那些（文档「GetWindowInfo」「WINDOWINFO」「GetWindowTextLengthW」「GetDialogBaseUnits」「RealGetWindowClassW」
 * 「SetSysColors」「WM_SYSCOLORCHANGE」「SetKeyboardState」「ChangeDisplaySettingsExW」「DragDetect」「Input Method Manager」
 * 「ImmGetContext」「ImmAssociateContext」「ImmAssociateContextEx」「ImmDisableIME」「ImmGetDefaultIMEWnd」「DrawCaption」「WindowFromPhysicalPoint」
 * 「GetGUIThreadInfo」「ArrangeIconicWindows」「TileWindows」「CascadeWindows」「WaitForInputIdle」「GetMouseMovePointsEx」）。
 * 错误码先放 57005，没动的打 dead。window.c 在 main 前包含这个文件，probe_dcs() 以后调 probe_ask()。 */

typedef void *AS_IMC;
typedef AS_IMC (WINAPI *AS_GET)(HWND);
typedef BOOL (WINAPI *AS_REL)(HWND, AS_IMC);
typedef AS_IMC (WINAPI *AS_ASSOC)(HWND, AS_IMC);
typedef BOOL (WINAPI *AS_ASSOCEX)(HWND, AS_IMC, DWORD);
typedef AS_IMC (WINAPI *AS_NEW)(void);
typedef BOOL (WINAPI *AS_DEL)(AS_IMC);
typedef BOOL (WINAPI *AS_OPEN)(AS_IMC);
typedef BOOL (WINAPI *AS_SETOPEN)(AS_IMC, BOOL);
typedef HWND (WINAPI *AS_WND)(HWND);
typedef BOOL (WINAPI *AS_OFF)(DWORD);
typedef LONG (WINAPI *AS_STR)(AS_IMC, DWORD, LPVOID, DWORD);
typedef BOOL (WINAPI *AS_CONV)(AS_IMC, LPDWORD, LPDWORD);

static HWND as_top, as_kid;
static char as_log[2000];
static int as_on;

static const char *as_err(void)
{
    static char at[8][16];
    static int i;
    DWORD e = GetLastError();
    char *b = at[i++ & 7];
    if (e == 57005) return "dead";
    snprintf(b, 16, "%lu", (unsigned long)e);
    return b;
}
#define AS_ERR(call) (SetLastError(57005), (call))

static LRESULT CALLBACK as_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    size_t at = strlen(as_log);
    if (as_on && at + 40 < sizeof as_log && (m == WM_SYSCOLORCHANGE || m == WM_IME_SETCONTEXT || m == WM_IME_NOTIFY || m == WM_DISPLAYCHANGE || m == WM_SETTINGCHANGE || m == WM_GETTEXTLENGTH || m == WM_GETTEXT || m == WM_ERASEBKGND || m == WM_NCPAINT))
        snprintf(as_log + at, sizeof as_log - at, " %s:%04x", w == as_top ? "t" : "k", m);
    if (m == WM_GETTEXTLENGTH && w == as_kid) return 77;
    return DefWindowProcW(w, m, wp, lp);
}
static void as_info(const char *name, HWND w)
{
    WINDOWINFO wi;
    RECT r;
    BOOL ok;
    memset(&wi, 0x22, sizeof wi);
    wi.cbSize = sizeof wi;
    ok = AS_ERR(GetWindowInfo(w, &wi));
    GetWindowRect(w, &r);
    printf(" %s=%d,%s size=%lu same=%d client=%ld,%ld,%ld,%ld style=%lx,%lx status=%lx border=%u,%u atom=%d version=%x", name, ok, as_err(), (unsigned long)wi.cbSize, EqualRect(&wi.rcWindow, &r), wi.rcClient.left - r.left, wi.rcClient.top - r.top, r.right - wi.rcClient.right, r.bottom - wi.rcClient.bottom,
           (unsigned long)wi.dwStyle, (unsigned long)wi.dwExStyle & 0x0fffffff, (unsigned long)wi.dwWindowStatus, wi.cxWindowBorders, wi.cyWindowBorders, wi.atomWindowType == GetClassWord(w, GCW_ATOM), wi.wCreatorVersion);
}

static void probe_ask(void)
{
    static const WCHAR name[] = L"KeainieAsk";
    WNDCLASSW wc = {0};
    WINDOWINFO wi;
    HWND w, w2;
    HMODULE imm;
    MSG m;
    int i, a, b;
    WCHAR text[64];

    wc.lpfnWndProc = as_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.lpszClassName = name;
    RegisterClassW(&wc);
    as_top = CreateWindowExW(0, name, L"ask me", WS_OVERLAPPEDWINDOW, 150, 120, 340, 260, NULL, NULL, wc.hInstance, NULL);
    as_kid = CreateWindowExW(WS_EX_CLIENTEDGE, name, L"kid", WS_CHILD | WS_VISIBLE | WS_BORDER, 10, 10, 100, 80, as_top, (HMENU)5, wc.hInstance, NULL);
    printf("Window/as_info\t");
    as_info("hidden", as_top);
    ShowWindow(as_top, SW_SHOWNORMAL);
    SetForegroundWindow(as_top);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    as_info("top", as_top);
    as_info("kid", as_kid);
    w = CreateWindowExW(WS_EX_DLGMODALFRAME, name, NULL, WS_POPUP | WS_CAPTION | WS_SYSMENU, 0, 0, 200, 100, as_top, NULL, wc.hInstance, NULL);
    as_info("dialog", w);
    SetWindowLongW(w, GWL_STYLE, WS_POPUP);
    SetWindowLongW(w, GWL_EXSTYLE, 0);
    SetWindowPos(w, NULL, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    as_info("popup", w);
    DestroyWindow(w);
    wi.cbSize = 0;
    a = AS_ERR(GetWindowInfo(as_top, &wi));
    printf(" size0=%d,%s,%lu", a, as_err(), (unsigned long)wi.cbSize);
    printf(",%lx", (unsigned long)wi.dwStyle);
    wi.dwStyle = 7;
    wi.cbSize = 5;
    a = AS_ERR(GetWindowInfo(as_top, &wi));
    printf(" size5=%d,%s,%lx", a, as_err(), (unsigned long)wi.dwStyle);
    wi.cbSize = sizeof wi;
    a = AS_ERR(GetWindowInfo((HWND)0x1234, &wi));
    printf(" bad=%d,%s\n", a, as_err());

    as_log[0] = 0;
    as_on = 1;
    a = GetWindowTextLengthW(as_top);
    b = GetWindowTextLengthW(as_kid);
    as_on = 0;
    printf("Window/as_text\tlen=%d,%d log=%s", a, b, as_log);
    a = AS_ERR(GetWindowTextLengthW((HWND)0x1234));
    printf(" bad=%d,%s", a, as_err());
    a = (int)AS_ERR(GetWindowWord(as_kid, GWLP_ID));
    printf(" word=%d,%s", a, as_err());
    a = (int)SetWindowWord(as_kid, GWLP_ID, 9);
    printf(",%d,%d", a, GetDlgCtrlID(as_kid));
    a = (int)AS_ERR(GetWindowWord(as_kid, GWL_STYLE));
    printf(",%d,%s", a, as_err());
    printf(" units=%lx", (unsigned long)GetDialogBaseUnits());
    a = (int)RealGetWindowClassW(as_kid, text, 64);
    printf(" real=%d,%ls", a, a ? text : L"");
    w = CreateWindowExW(0, L"EDIT", L"xx", WS_CHILD, 0, 0, 10, 10, as_top, NULL, NULL, NULL);
    a = (int)RealGetWindowClassW(w, text, 64);
    printf(",%d,%ls", a, a ? text : L"");
    printf(" edit=%d\n", GetWindowTextLengthW(w));
    DestroyWindow(w);

    /* 输入法上下文 */
    imm = LoadLibraryW(L"imm32.dll");
    if (imm) {
#define AS_FN(t, n) t n = (t)(void *)GetProcAddress(imm, "Imm" #n)
        AS_FN(AS_GET, GetContext);
        AS_FN(AS_REL, ReleaseContext);
        AS_FN(AS_ASSOC, AssociateContext);
        AS_FN(AS_ASSOCEX, AssociateContextEx);
        AS_FN(AS_NEW, CreateContext);
        AS_FN(AS_DEL, DestroyContext);
        AS_FN(AS_OPEN, GetOpenStatus);
        AS_FN(AS_SETOPEN, SetOpenStatus);
        AS_FN(AS_WND, GetDefaultIMEWnd);
        AS_FN(AS_OFF, DisableIME);
        AS_FN(AS_STR, GetCompositionStringW);
        AS_FN(AS_CONV, GetConversionStatus);
        AS_IMC first = GetContext(as_top), kid = GetContext(as_kid), made, old;
        DWORD c = 0x55, s = 0x66;
        printf("Window/as_imc\ttop=%d kid_same=%d", first != NULL, kid == first);
        printf(" release=%d", ReleaseContext(as_top, first));
        printf(" open=%d", GetOpenStatus(first));
        a = GetConversionStatus(first, &c, &s);
        printf(" conv=%d,%lx,%lx", a, (unsigned long)c, (unsigned long)s);
        printf(" comp=%ld", (long)GetCompositionStringW(first, 8, text, sizeof text));
        a = SetOpenStatus(first, TRUE);
        printf(" setopen=%d,%d", a, GetOpenStatus(first));
        SetOpenStatus(first, FALSE);
        made = CreateContext();
        printf(" made=%d", made != NULL && made != first);
        old = AssociateContext(as_kid, made);
        printf(" assoc=%d now=%d top=%d", old == first, GetContext(as_kid) == made, GetContext(as_top) == first);
        old = AssociateContext(as_kid, NULL);
        printf(" null=%d now=%d", old == made, GetContext(as_kid) == NULL);
        a = AssociateContextEx(as_kid, NULL, 0x10);
        printf(" default=%d now=%d", a, GetContext(as_kid) == first);
        a = AssociateContextEx(as_top, made, 1);
        printf(" children=%d now=%d,%d", a, GetContext(as_top) == made, GetContext(as_kid) == made);
        a = AssociateContextEx(as_top, NULL, 1);
        printf(" children0=%d now=%d,%d", a, GetContext(as_top) == NULL, GetContext(as_kid) == NULL);
        AssociateContextEx(as_top, NULL, 0x11);
        AssociateContextEx(as_kid, NULL, 0x10);
        a = AssociateContextEx(as_top, NULL, 0x20);
        printf(" ignore=%d", a);
        AssociateContextEx(as_kid, made, 0);
        printf(" destroy=%d", DestroyContext(made));
        printf(" after=%d,%d", GetContext(as_kid) == NULL, GetContext(as_kid) == first);
        a = AS_ERR(DestroyContext(made));
        printf(" again=%d,%s", a, as_err());
        a = AS_ERR(DestroyContext(first));
        printf(" default_del=%d,%s", a, as_err());
        AssociateContextEx(as_kid, NULL, 0x10);
        a = AS_ERR(GetContext((HWND)0x1234) != NULL);
        printf(" bad=%d,%s", a, as_err());
        old = AS_ERR(AssociateContext((HWND)0x1234, NULL));
        printf(",%d,%s", old != NULL, as_err());
        old = AS_ERR(AssociateContext(as_kid, (AS_IMC)0x1234));
        printf(",%d,%s", old != NULL, as_err());
        w = GetDefaultIMEWnd(as_top);
        w2 = GetDefaultIMEWnd(as_kid);
        printf(" ime=%d,%d,%d", w != NULL, w == w2, w ? IsWindowVisible(w) : -1);
        printf(" ime_owner=%d", w ? GetWindow(w, GW_OWNER) == as_top : -1);
        printf(" ime_null=%d", GetDefaultIMEWnd(NULL) == w);
        a = DisableIME(0);
        printf(" disable=%d now=%d\n", a, GetContext(as_top) != NULL);
    }

    /* 换系统颜色：谁收到、读回来、画刷跟不跟着变 */
    {
        INT which[2] = {COLOR_WINDOW, COLOR_WINDOWTEXT};
        COLORREF was[2] = {GetSysColor(COLOR_WINDOW), GetSysColor(COLOR_WINDOWTEXT)}, now[2] = {RGB(1, 2, 3), RGB(4, 5, 6)};
        HBRUSH br = GetSysColorBrush(COLOR_WINDOW);
        LOGBRUSH lb;
        as_log[0] = 0;
        as_on = 1;
        a = AS_ERR(SetSysColors(2, which, now));
        printf("Window/as_colors\tset=%d,%s", a, as_err());
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        as_on = 0;
        GetObjectW(br, sizeof lb, &lb);
        printf(" now=%06lx,%06lx brush=%d,%06lx log=%s", (unsigned long)GetSysColor(COLOR_WINDOW), (unsigned long)GetSysColor(COLOR_WINDOWTEXT), br == GetSysColorBrush(COLOR_WINDOW), (unsigned long)lb.lbColor, as_log);
        SetSysColors(2, which, was);
        which[0] = 99;
        a = AS_ERR(SetSysColors(1, which, was));
        printf(" bad=%d,%s", a, as_err());
        a = AS_ERR(SetSysColors(0, which, was));
        printf(" none=%d,%s\n", a, as_err());
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    }

    /* 换显示方式：只试、照现在的、不认识的 */
    {
        DEVMODEW dm;
        memset(&dm, 0, sizeof dm);
        dm.dmSize = sizeof dm;
        EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &dm);
        as_log[0] = 0;
        as_on = 1;
        printf("Window/as_mode\ttest=%ld", (long)ChangeDisplaySettingsW(&dm, CDS_TEST));
        printf(" reset=%ld", (long)ChangeDisplaySettingsW(NULL, 0));
        dm.dmPelsWidth = 12345;
        dm.dmFields = DM_PELSWIDTH;
        printf(" bad=%ld", (long)ChangeDisplaySettingsW(&dm, CDS_TEST));
        dm.dmSize = 3;
        printf(" size=%ld", (long)ChangeDisplaySettingsW(&dm, CDS_TEST));
        dm.dmSize = sizeof dm;
        printf(" name=%ld", (long)ChangeDisplaySettingsExW(L"\\\\.\\NOTHING", &dm, NULL, CDS_TEST, NULL));
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        as_on = 0;
        printf(" log=%s\n", as_log);
    }

    /* 键盘状态设回去、标题栏自己画、别的 */
    {
        BYTE k[256], q[256];
        HDC dc;
        RECT r = {0, 0, 120, 30};
        memset(k, 0, sizeof k);
        k[VK_CAPITAL] = 1;
        k['Q'] = 0x80;
        a = SetKeyboardState(k);
        b = GetKeyboardState(q);
        printf("Window/as_misc\tkeys=%d,%d,%x,%x,%d", a, b, q[VK_CAPITAL], q['Q'], GetKeyState('Q') < 0);
        k[VK_CAPITAL] = 0;
        k['Q'] = 0;
        SetKeyboardState(k);
        dc = GetDC(as_top);
        a = AS_ERR(DrawCaption(as_top, dc, &r, DC_ACTIVE | DC_TEXT));
        printf(" caption=%d,%s", a, as_err());
        ReleaseDC(as_top, dc);
        a = AS_ERR((int)WaitForInputIdle(GetCurrentProcess(), 0));
        printf(" idle=%d,%s", a, as_err());
        a = AS_ERR((int)ArrangeIconicWindows(as_top));
        printf(" icons=%d,%s", a, as_err());
        printf(" pointer=%d", IsMouseInPointerEnabled());
        printf(" ctx=%d", (int)SetWindowContextHelpId(as_kid, 5) * 100 + (int)GetWindowContextHelpId(as_kid));
        a = AS_ERR((int)SwitchToThread());
        a = AS_ERR(SetForegroundWindow((HWND)0x1234));
        printf(" fg=%d,%s", a, as_err());
        a = AS_ERR(SetForegroundWindow(as_kid));
        printf(",%d,%d", a, GetForegroundWindow() == as_top);
        printf(" shell=%d\n", GetShellWindow() != NULL);
        (void)i;
    }
    DestroyWindow(as_top);
    as_top = as_kid = NULL;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}
