/* SPDX-License-Identifier: MIT
 * WH_CBT 钩子（文档「CBTProc」「SetWindowsHookExW」「CBT_CREATEWNDW」「CBTACTIVATESTRUCT」）：用 MFC 写的程序全靠它，
 * 建窗口时在 HCBT_CREATEWND 里把窗口过程换成自己的，不叫它就一个消息也收不到。
 * 记两样混在一起的先后：钩子（h:代号:…）和窗口过程收到的几种消息（代号:消息）。a 是窗口过程自己的，b 是钩子里换上去的。
 * window.c 在 probe_send() 以后调 probe_cbt()。 */
static HWND cb_a, cb_b, cb_new;      /* 两个顶层窗口；正在建的那个 */
static char cb_text[2048];
static int cb_block = -1;             /* 钩子答 1 的那种 code */
static int cb_swap, cb_move, cb_look; /* 建窗口时：换窗口过程；改 lpcs 里的位置大小；看窗口现在什么样 */

static void cb_log(const char *format, ...)
{
    char one[160];
    va_list args;
    va_start(args, format);
    vsnprintf(one, sizeof(one), format, args);
    va_end(args);
    if (strlen(cb_text) + strlen(one) + 2 > sizeof(cb_text)) return;
    strcat(cb_text, " ");
    strcat(cb_text, one);
}

static void cb_print(const char *name)
{
    printf("Window/cbt_%s\t%s\n", name, cb_text);
    cb_text[0] = 0;
}

static const char *cb_who(HWND w)
{
    return w == NULL ? "0" : w == cb_a ? "A" : w == cb_b ? "B" : w == cb_new ? "N" : IsWindow(w) ? "x" : "gone";
}

static int cb_kept(UINT m)
{
    return m == WM_GETMINMAXINFO || m == WM_NCCREATE || m == WM_NCCALCSIZE || m == WM_CREATE || m == WM_DESTROY || m == WM_NCDESTROY
        || m == WM_SETFOCUS || m == WM_KILLFOCUS || m == WM_ACTIVATE || m == WM_NCACTIVATE || m == WM_WINDOWPOSCHANGING || m == WM_SHOWWINDOW
        || m == WM_SYSCOMMAND || m == WM_CLOSE || m == WM_SIZE || m == WM_ENTERSIZEMOVE;
}

static LRESULT CALLBACK cb_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (cb_kept(m)) cb_log("a%s:%x", cb_who(w), m);
    if (m == WM_CREATE && ((CREATESTRUCTW *)lp)->lpCreateParams == (void *)1) return -1;
    return DefWindowProcW(w, m, wp, lp);
}

static LRESULT CALLBACK cb_other(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (cb_kept(m)) cb_log("b%s:%x", cb_who(w), m);
    return CallWindowProcW(cb_proc, w, m, wp, lp);
}

/* 输入法自己的窗口（IME、MSCTFIME UI）什么时候建看线程以前做过什么，不记 */
static int cb_input_method(HWND w)
{
    WCHAR name[32] = L"";
    GetClassNameW(w, name, 32);
    return !wcscmp(name, L"IME") || !wcsncmp(name, L"MSCTFIME", 8) || !wcsncmp(name, L"CicMarshal", 10) || !wcsncmp(name, L"CiceroUI", 8);
}

static LRESULT CALLBACK cb_hook(int code, WPARAM wp, LPARAM lp)
{
    HWND w = (HWND)wp;
    if ((code == HCBT_CREATEWND || code == HCBT_DESTROYWND) && cb_input_method(w)) return CallNextHookEx(NULL, code, wp, lp);
    if (code == HCBT_CREATEWND) {
        CBT_CREATEWNDW *c = (CBT_CREATEWNDW *)lp;
        cb_new = w;
        cb_log("h:create");
        if (cb_look) {
            RECT r = {-1, -1, -1, -1};
            GetWindowRect(w, &r);
            cb_log("cs=%d,%d,%d,%d,%lx,%lx parent=%s menu=%d inst=%d name=%ls class=%ls after=%ld", c->lpcs->x, c->lpcs->y, c->lpcs->cx, c->lpcs->cy,
                   (unsigned long)c->lpcs->style, (unsigned long)c->lpcs->dwExStyle, cb_who(c->lpcs->hwndParent), c->lpcs->hMenu != NULL,
                   c->lpcs->hInstance != NULL, c->lpcs->lpszName ? c->lpcs->lpszName : L"(null)",
                   IS_INTRESOURCE(c->lpcs->lpszClass) ? L"(atom)" : c->lpcs->lpszClass, (long)(LONG_PTR)c->hwndInsertAfter);
            cb_log("win=%d style=%lx ex=%lx rect=%ld,%ld,%ld,%ld parent=%s owner=%s vis=%d proc=%d text=%d", IsWindow(w), GetWindowLongW(w, GWL_STYLE),
                   GetWindowLongW(w, GWL_EXSTYLE), r.left, r.top, r.right, r.bottom, cb_who(GetParent(w)), cb_who(GetWindow(w, GW_OWNER)),
                   IsWindowVisible(w), (WNDPROC)GetWindowLongPtrW(w, GWLP_WNDPROC) == cb_proc, GetWindowTextLengthW(w));
        }
        if (cb_swap) SetWindowLongPtrW(w, GWLP_WNDPROC, (LONG_PTR)cb_other);
        if (cb_move) { c->lpcs->x += 11; c->lpcs->y += 12; c->lpcs->cx += 13; c->lpcs->cy += 14; c->lpcs->style |= WS_VSCROLL; }
    } else if (code == HCBT_DESTROYWND) cb_log("h:destroy:%s", cb_who(w));
    else if (code == HCBT_ACTIVATE) {
        CBTACTIVATESTRUCT *c = (CBTACTIVATESTRUCT *)lp;
        cb_log("h:activate:%s:mouse=%d:from=%s", cb_who(w), c->fMouse, cb_who(c->hWndActive));
    } else if (code == HCBT_SETFOCUS) cb_log("h:focus:%s:from=%s", cb_who(w), cb_who((HWND)lp));
    else if (code == HCBT_MINMAX) cb_log("h:minmax:%s:%lx", cb_who(w), (unsigned long)lp);
    else if (code == HCBT_MOVESIZE) cb_log("h:movesize:%s:%ld,%ld,%ld,%ld", cb_who(w), ((RECT *)lp)->left, ((RECT *)lp)->top, ((RECT *)lp)->right, ((RECT *)lp)->bottom);
    else if (code == HCBT_SYSCOMMAND) cb_log("h:syscommand:%lx:%lx", (unsigned long)wp, (unsigned long)lp);
    else if (code == HCBT_KEYSKIPPED) cb_log("h:key:%lx", (unsigned long)wp);
    else if (code == HCBT_CLICKSKIPPED) cb_log("h:click:%lx:%s:%x", (unsigned long)wp, cb_who(((MOUSEHOOKSTRUCT *)lp)->hwnd), ((MOUSEHOOKSTRUCT *)lp)->wHitTestCode);
    else cb_log("h:%d", code);
    if (code == cb_block) return 1;
    return CallNextHookEx(NULL, code, wp, lp);
}

static HWND cb_make(const WCHAR *name, DWORD style, HWND parent, void *param)
{
    return CreateWindowExW(0, L"KeainieCbt", name, style, 50, 60, 300, 200, parent, NULL, GetModuleHandleW(NULL), param);
}

static void cb_pump(void)
{
    MSG m;
    DWORD start = GetTickCount();
    while (GetTickCount() - start < 200) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
        Sleep(5);
    }
}

/* A 版的钩子：类名、标题换成 ANSI 的 */
static LRESULT CALLBACK cb_hook_a(int code, WPARAM wp, LPARAM lp)
{
    if (code == HCBT_CREATEWND) {
        CBT_CREATEWNDA *c = (CBT_CREATEWNDA *)lp;
        cb_log("ha:create name=%s class=%s", c->lpcs->lpszName, IS_INTRESOURCE(c->lpcs->lpszClass) ? "(atom)" : c->lpcs->lpszClass);
        c->lpcs->cx += 5;
    }
    return CallNextHookEx(NULL, code, wp, lp);
}

static INT_PTR CALLBACK cb_dialog(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    (void)wp; (void)lp;
    if (m == WM_INITDIALOG) { cb_log("d:init"); PostMessageW(w, WM_APP, 0, 0); return TRUE; }
    if (m == WM_APP) { cb_log("d:end"); EndDialog(w, 3); return TRUE; }
    return FALSE;
}

static void probe_cbt(void)
{
    WNDCLASSEXW wc = {0};
    HWND w, child;
    HHOOK hook, second;
    RECT r;
    DWORD error;
    BOOL done;
    HINSTANCE inst = GetModuleHandleW(NULL);
    struct { DLGTEMPLATE t; WORD menu, cls, title; } dialog = {{WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE, 0, 0, 10, 10, 100, 60}, 0, 0, 0};
    wc.cbSize = sizeof(wc); wc.lpfnWndProc = cb_proc; wc.hInstance = inst; wc.lpszClassName = L"KeainieCbt";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassExW(&wc);
    hook = SetWindowsHookExW(WH_CBT, cb_hook, NULL, GetCurrentThreadId());
    printf("Window/cbt_install\t%d\n", hook != NULL);

    /* 建一个看不见的：钩子排在哪、里面看得见什么 */
    cb_look = 1;
    w = cb_make(L"top", WS_OVERLAPPEDWINDOW, NULL, NULL);
    cb_print("create_top");
    DestroyWindow(w); cb_print("destroy_top");
    cb_a = cb_make(L"A", WS_OVERLAPPEDWINDOW, NULL, NULL); cb_text[0] = 0;
    child = cb_make(L"kid", WS_CHILD, cb_a, NULL); cb_print("create_child");
    w = cb_make(NULL, WS_CHILD, child, NULL); cb_text[0] = 0;
    DestroyWindow(child); cb_print("destroy_child"); /* 里面还有一个孙子 */
    w = cb_make(L"owned", WS_POPUP, cb_a, NULL); cb_print("create_owned");
    DestroyWindow(w); cb_text[0] = 0;
    w = cb_make(L"msg", 0, HWND_MESSAGE, NULL); cb_print("create_message_only");
    DestroyWindow(w); cb_text[0] = 0;
    cb_look = 0;

    /* 换窗口过程：头一条消息起就到新的那个 */
    cb_swap = 1;
    w = cb_make(L"swap", WS_OVERLAPPEDWINDOW, NULL, NULL); cb_print("swap");
    cb_swap = 0;
    DestroyWindow(w); cb_text[0] = 0;

    /* 改 lpcs：窗口照改过的建 */
    cb_move = 1;
    w = cb_make(L"move", WS_OVERLAPPEDWINDOW, NULL, NULL);
    GetWindowRect(w, &r);
    printf("Window/cbt_changed\t%ld,%ld,%ld,%ld style=%lx\n", r.left, r.top, r.right, r.bottom, GetWindowLongW(w, GWL_STYLE));
    cb_move = 0;
    DestroyWindow(w); cb_text[0] = 0;

    /* 不让建 */
    cb_block = HCBT_CREATEWND;
    SetLastError(0xdead);
    w = cb_make(L"no", WS_OVERLAPPEDWINDOW, NULL, NULL); error = GetLastError();
    printf("Window/cbt_create_block\t%d error=%lu alive=%d%s\n", w != NULL, error, IsWindow(cb_new), cb_text); cb_text[0] = 0;
    cb_block = -1;
    /* WM_CREATE 答 -1：有没有 HCBT_DESTROYWND */
    w = cb_make(L"fail", WS_OVERLAPPEDWINDOW, NULL, (void *)1); cb_print("create_fails");

    /* 显示、激活、焦点 */
    ShowWindow(cb_a, SW_SHOWNORMAL); cb_print("show_a");
    w = cb_make(L"B", WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL, NULL); cb_b = w; cb_print("create_visible_b");
    SetActiveWindow(cb_a); cb_print("active_a");
    SetForegroundWindow(cb_b); cb_print("foreground_b");
    child = cb_make(NULL, WS_CHILD | WS_VISIBLE, cb_b, NULL); cb_text[0] = 0; cb_new = child;
    SetFocus(child); cb_print("focus_child");
    SetFocus(child); cb_print("focus_again");
    SetFocus(NULL); cb_print("focus_null");
    SetFocus(cb_a); cb_print("focus_a");
    /* 拦住 */
    cb_block = HCBT_SETFOCUS;
    SetLastError(0xdead);
    w = SetFocus(child); error = GetLastError();
    printf("Window/cbt_focus_block\t%s error=%lu now=%s active=%s%s\n", cb_who(w), error, cb_who(GetFocus()), cb_who(GetActiveWindow()), cb_text); cb_text[0] = 0;
    cb_block = -1; SetFocus(cb_a); cb_text[0] = 0;
    cb_block = HCBT_ACTIVATE;
    SetLastError(0xdead);
    w = SetActiveWindow(cb_b); error = GetLastError();
    printf("Window/cbt_active_block\t%s error=%lu now=%s focus=%s%s\n", cb_who(w), error, cb_who(GetActiveWindow()), cb_who(GetFocus()), cb_text); cb_text[0] = 0;
    SetLastError(0xdead);
    done = SetForegroundWindow(cb_b); error = GetLastError();
    printf("Window/cbt_foreground_block\t%d error=%lu now=%s front=%s%s\n", done, error, cb_who(GetActiveWindow()), cb_who(GetForegroundWindow()), cb_text); cb_text[0] = 0;
    cb_block = -1;
    SetForegroundWindow(cb_b); cb_pump(); cb_text[0] = 0;

    /* 最大、最小、还原：ShowWindow 的几种 */
    ShowWindow(cb_b, SW_SHOWMAXIMIZED); cb_print("maximize");
    ShowWindow(cb_b, SW_SHOWMAXIMIZED); cb_print("maximize_again");
    ShowWindow(cb_b, SW_RESTORE); cb_print("restore");
    ShowWindow(cb_b, SW_SHOWNORMAL); cb_print("normal_again");
    ShowWindow(cb_b, SW_MINIMIZE); cb_print("minimize");
    cb_pump(); cb_text[0] = 0;
    ShowWindow(cb_b, SW_SHOWNOACTIVATE); cb_print("restore_quiet");
    ShowWindow(cb_b, SW_HIDE); cb_print("hide");
    ShowWindow(cb_b, SW_SHOW); cb_print("show");
    cb_block = HCBT_MINMAX;
    done = ShowWindow(cb_b, SW_SHOWMAXIMIZED);
    printf("Window/cbt_minmax_block\t%d zoomed=%d%s\n", done, IsZoomed(cb_b), cb_text); cb_text[0] = 0;
    cb_block = -1;
    SetWindowPos(cb_b, NULL, 70, 80, 310, 210, SWP_NOZORDER); cb_print("setpos");
    MoveWindow(cb_b, 71, 81, 311, 211, TRUE); cb_print("movewindow");
    {
        WINDOWPLACEMENT p = {sizeof(p), 0, SW_SHOWNORMAL, {-1, -1}, {-1, -1}, {60, 60, 400, 300}};
        SetWindowPlacement(cb_b, &p); cb_print("placement");
    }

    /* 系统命令 */
    SendMessageW(cb_b, WM_SYSCOMMAND, SC_MAXIMIZE, 0x12345); cb_print("sys_maximize");
    SendMessageW(cb_b, WM_SYSCOMMAND, SC_RESTORE, 0); cb_print("sys_restore");
    cb_block = HCBT_SYSCOMMAND;
    SendMessageW(cb_b, WM_SYSCOMMAND, SC_CLOSE, 0);
    printf("Window/cbt_sys_block\talive=%d%s\n", IsWindow(cb_b), cb_text); cb_text[0] = 0;
    cb_block = -1;

    /* 销毁：拦住；换成下一个激活 */
    cb_block = HCBT_DESTROYWND;
    SetLastError(0xdead);
    done = DestroyWindow(cb_b); error = GetLastError();
    printf("Window/cbt_destroy_block\t%d error=%lu alive=%d%s\n", done, error, IsWindow(cb_b), cb_text); cb_text[0] = 0;
    cb_block = -1;
    SetForegroundWindow(cb_b); cb_pump(); cb_text[0] = 0;
    DestroyWindow(cb_b); cb_print("destroy_active");

    /* 对话框 */
    cb_print("before_dialog");
    done = (BOOL)DialogBoxIndirectParamW(inst, &dialog.t, cb_a, cb_dialog, 0);
    cb_log("got=%d", done); cb_print("dialog");
    UnhookWindowsHookEx(hook);

    /* A 版、两个一起装、在自己里面再建 */
    cb_text[0] = 0;
    hook = SetWindowsHookExA(WH_CBT, cb_hook_a, NULL, GetCurrentThreadId());
    w = cb_make(L"ansi", WS_OVERLAPPEDWINDOW, NULL, NULL);
    GetWindowRect(w, &r);
    cb_log("width=%ld", r.right - r.left); cb_print("ansi");
    DestroyWindow(w); cb_text[0] = 0;
    second = SetWindowsHookExW(WH_CBT, cb_hook, NULL, GetCurrentThreadId());
    w = cb_make(L"two", WS_OVERLAPPEDWINDOW, NULL, NULL);
    GetWindowRect(w, &r);
    cb_log("width=%ld", r.right - r.left); cb_print("chain");
    DestroyWindow(w); cb_text[0] = 0;
    UnhookWindowsHookEx(second);
    UnhookWindowsHookEx(hook);
    DestroyWindow(cb_a);
    cb_text[0] = 0;
}
