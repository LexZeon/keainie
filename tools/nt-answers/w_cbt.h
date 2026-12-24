/* SPDX-License-Identifier: MIT
 * WH_CBT 钩子（文档「CBTProc」「SetWindowsHookExW」「CBT_CREATEWNDW」「CBTACTIVATESTRUCT」）：用 MFC 写的程序全靠它，
 * 建窗口时在 HCBT_CREATEWND 里把窗口过程换成自己的，不叫它就一个消息也收不到。
 * 记两样混在一起的先后：钩子（h:代号:…）和窗口过程收到的几种消息（代号:消息）。a 是窗口过程自己的，b 是钩子里换上去的。
 * window.c 在 probe_send() 以后调 probe_cbt()。 */
static HWND ct_a, ct_b, ct_new;      /* 两个顶层窗口；正在建的那个 */
static char ct_text[2048];
static int ct_block = -1;             /* 钩子答 1 的那种 code */
static int ct_swap, ct_move, ct_look; /* 建窗口时：换窗口过程；改 lpcs 里的位置大小；看窗口现在什么样 */

static void ct_log(const char *format, ...)
{
    char one[160];
    va_list args;
    va_start(args, format);
    vsnprintf(one, sizeof(one), format, args);
    va_end(args);
    if (strlen(ct_text) + strlen(one) + 2 > sizeof(ct_text)) return;
    strcat(ct_text, " ");
    strcat(ct_text, one);
}

static void ct_print(const char *name)
{
    printf("Window/cbt_%s\t%s\n", name, ct_text);
    ct_text[0] = 0;
}

static const char *ct_who(HWND w)
{
    return w == NULL ? "0" : w == ct_a ? "A" : w == ct_b ? "B" : w == ct_new ? "N" : IsWindow(w) ? "x" : "gone";
}

static int ct_kept(UINT m)
{
    return m == WM_GETMINMAXINFO || m == WM_NCCREATE || m == WM_NCCALCSIZE || m == WM_CREATE || m == WM_DESTROY || m == WM_NCDESTROY
        || m == WM_SETFOCUS || m == WM_KILLFOCUS || m == WM_ACTIVATE || m == WM_NCACTIVATE || m == WM_WINDOWPOSCHANGING || m == WM_SHOWWINDOW
        || m == WM_SYSCOMMAND || m == WM_CLOSE || m == WM_SIZE || m == WM_ENTERSIZEMOVE;
}

static LRESULT CALLBACK ct_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (ct_kept(m)) ct_log("a%s:%x", ct_who(w), m);
    if (m == WM_CREATE && ((CREATESTRUCTW *)lp)->lpCreateParams == (void *)1) return -1;
    return DefWindowProcW(w, m, wp, lp);
}

static LRESULT CALLBACK ct_other(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (ct_kept(m)) ct_log("b%s:%x", ct_who(w), m);
    return CallWindowProcW(ct_proc, w, m, wp, lp);
}

/* 输入法自己的窗口（IME、MSCTFIME UI）什么时候建看线程以前做过什么，不记 */
static int ct_input_method(HWND w)
{
    WCHAR name[32] = L"";
    GetClassNameW(w, name, 32);
    return !wcscmp(name, L"IME") || !wcsncmp(name, L"MSCTFIME", 8) || !wcsncmp(name, L"CicMarshal", 10) || !wcsncmp(name, L"CiceroUI", 8);
}

static LRESULT CALLBACK ct_hook(int code, WPARAM wp, LPARAM lp)
{
    HWND w = (HWND)wp;
    if ((code == HCBT_CREATEWND || code == HCBT_DESTROYWND) && ct_input_method(w)) return CallNextHookEx(NULL, code, wp, lp);
    if (code == HCBT_CREATEWND) {
        CBT_CREATEWNDW *c = (CBT_CREATEWNDW *)lp;
        ct_new = w;
        ct_log("h:create");
        if (ct_look) {
            RECT r = {-1, -1, -1, -1};
            GetWindowRect(w, &r);
            ct_log("cs=%d,%d,%d,%d,%lx,%lx parent=%s menu=%d inst=%d name=%ls class=%ls after=%ld", c->lpcs->x, c->lpcs->y, c->lpcs->cx, c->lpcs->cy,
                   (unsigned long)c->lpcs->style, (unsigned long)c->lpcs->dwExStyle, ct_who(c->lpcs->hwndParent), c->lpcs->hMenu != NULL,
                   c->lpcs->hInstance != NULL, c->lpcs->lpszName ? c->lpcs->lpszName : L"(null)",
                   IS_INTRESOURCE(c->lpcs->lpszClass) ? L"(atom)" : c->lpcs->lpszClass, (long)(LONG_PTR)c->hwndInsertAfter);
            ct_log("win=%d style=%lx ex=%lx rect=%ld,%ld,%ld,%ld parent=%s owner=%s vis=%d proc=%d text=%d", IsWindow(w), GetWindowLongW(w, GWL_STYLE),
                   GetWindowLongW(w, GWL_EXSTYLE), r.left, r.top, r.right, r.bottom, ct_who(GetParent(w)), ct_who(GetWindow(w, GW_OWNER)),
                   IsWindowVisible(w), (WNDPROC)GetWindowLongPtrW(w, GWLP_WNDPROC) == ct_proc, GetWindowTextLengthW(w));
        }
        if (ct_swap) SetWindowLongPtrW(w, GWLP_WNDPROC, (LONG_PTR)ct_other);
        if (ct_move) { c->lpcs->x += 11; c->lpcs->y += 12; c->lpcs->cx += 13; c->lpcs->cy += 14; c->lpcs->style |= WS_VSCROLL; }
    } else if (code == HCBT_DESTROYWND) ct_log("h:destroy:%s", ct_who(w));
    else if (code == HCBT_ACTIVATE) {
        CBTACTIVATESTRUCT *c = (CBTACTIVATESTRUCT *)lp;
        ct_log("h:activate:%s:mouse=%d:from=%s", ct_who(w), c->fMouse, ct_who(c->hWndActive));
    } else if (code == HCBT_SETFOCUS) ct_log("h:focus:%s:from=%s", ct_who(w), ct_who((HWND)lp));
    else if (code == HCBT_MINMAX) ct_log("h:minmax:%s:%lx", ct_who(w), (unsigned long)lp);
    else if (code == HCBT_MOVESIZE) ct_log("h:movesize:%s:%ld,%ld,%ld,%ld", ct_who(w), ((RECT *)lp)->left, ((RECT *)lp)->top, ((RECT *)lp)->right, ((RECT *)lp)->bottom);
    else if (code == HCBT_SYSCOMMAND) ct_log("h:syscommand:%lx:%lx", (unsigned long)wp, (unsigned long)lp);
    else if (code == HCBT_KEYSKIPPED) ct_log("h:key:%lx", (unsigned long)wp);
    else if (code == HCBT_CLICKSKIPPED) ct_log("h:click:%lx:%s:%x", (unsigned long)wp, ct_who(((MOUSEHOOKSTRUCT *)lp)->hwnd), ((MOUSEHOOKSTRUCT *)lp)->wHitTestCode);
    else ct_log("h:%d", code);
    if (code == ct_block) return 1;
    return CallNextHookEx(NULL, code, wp, lp);
}

static HWND ct_make(const WCHAR *name, DWORD style, HWND parent, void *param)
{
    return CreateWindowExW(0, L"KeainieCbt", name, style, 50, 60, 300, 200, parent, NULL, GetModuleHandleW(NULL), param);
}

static void ct_pump(void)
{
    MSG m;
    DWORD start = GetTickCount();
    while (GetTickCount() - start < 200) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
        Sleep(5);
    }
}

/* A 版的钩子：类名、标题换成 ANSI 的 */
static LRESULT CALLBACK ct_hook_a(int code, WPARAM wp, LPARAM lp)
{
    if (code == HCBT_CREATEWND) {
        CBT_CREATEWNDA *c = (CBT_CREATEWNDA *)lp;
        ct_log("ha:create name=%s class=%s", c->lpcs->lpszName, IS_INTRESOURCE(c->lpcs->lpszClass) ? "(atom)" : c->lpcs->lpszClass);
        c->lpcs->cx += 5;
    }
    return CallNextHookEx(NULL, code, wp, lp);
}

static INT_PTR CALLBACK ct_dialog(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    (void)wp; (void)lp;
    if (m == WM_INITDIALOG) { ct_log("d:init"); PostMessageW(w, WM_APP, 0, 0); return TRUE; }
    if (m == WM_APP) { ct_log("d:end"); EndDialog(w, 3); return TRUE; }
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
    wc.cbSize = sizeof(wc); wc.lpfnWndProc = ct_proc; wc.hInstance = inst; wc.lpszClassName = L"KeainieCbt";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassExW(&wc);
    hook = SetWindowsHookExW(WH_CBT, ct_hook, NULL, GetCurrentThreadId());
    printf("Window/cbt_install\t%d\n", hook != NULL);

    /* 建一个看不见的：钩子排在哪、里面看得见什么 */
    ct_look = 1;
    w = ct_make(L"top", WS_OVERLAPPEDWINDOW, NULL, NULL);
    ct_print("create_top");
    DestroyWindow(w); ct_print("destroy_top");
    ct_a = ct_make(L"A", WS_OVERLAPPEDWINDOW, NULL, NULL); ct_text[0] = 0;
    child = ct_make(L"kid", WS_CHILD, ct_a, NULL); ct_print("create_child");
    w = ct_make(NULL, WS_CHILD, child, NULL); ct_text[0] = 0;
    DestroyWindow(child); ct_print("destroy_child"); /* 里面还有一个孙子 */
    w = ct_make(L"owned", WS_POPUP, ct_a, NULL); ct_print("create_owned");
    DestroyWindow(w); ct_text[0] = 0;
    w = ct_make(L"msg", 0, HWND_MESSAGE, NULL); ct_print("create_message_only");
    DestroyWindow(w); ct_text[0] = 0;
    ct_look = 0;

    /* 换窗口过程：头一条消息起就到新的那个 */
    ct_swap = 1;
    w = ct_make(L"swap", WS_OVERLAPPEDWINDOW, NULL, NULL); ct_print("swap");
    ct_swap = 0;
    DestroyWindow(w); ct_text[0] = 0;

    /* 改 lpcs：窗口照改过的建 */
    ct_move = 1;
    w = ct_make(L"move", WS_OVERLAPPEDWINDOW, NULL, NULL);
    GetWindowRect(w, &r);
    printf("Window/cbt_changed\t%ld,%ld,%ld,%ld style=%lx\n", r.left, r.top, r.right, r.bottom, GetWindowLongW(w, GWL_STYLE));
    ct_move = 0;
    DestroyWindow(w); ct_text[0] = 0;

    /* 不让建 */
    ct_block = HCBT_CREATEWND;
    SetLastError(0xdead);
    w = ct_make(L"no", WS_OVERLAPPEDWINDOW, NULL, NULL); error = GetLastError();
    printf("Window/cbt_create_block\t%d error=%lu alive=%d%s\n", w != NULL, error, IsWindow(ct_new), ct_text); ct_text[0] = 0;
    ct_block = -1;
    /* WM_CREATE 答 -1：有没有 HCBT_DESTROYWND */
    w = ct_make(L"fail", WS_OVERLAPPEDWINDOW, NULL, (void *)1); ct_print("create_fails");

    /* 显示、激活、焦点 */
    ShowWindow(ct_a, SW_SHOWNORMAL); ct_print("show_a");
    w = ct_make(L"B", WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL, NULL); ct_b = w; ct_print("create_visible_b");
    SetActiveWindow(ct_a); ct_print("active_a");
    SetForegroundWindow(ct_b); ct_print("foreground_b");
    child = ct_make(NULL, WS_CHILD | WS_VISIBLE, ct_b, NULL); ct_text[0] = 0; ct_new = child;
    SetFocus(child); ct_print("focus_child");
    SetFocus(child); ct_print("focus_again");
    SetFocus(NULL); ct_print("focus_null");
    SetFocus(ct_a); ct_print("focus_a");
    /* 拦住 */
    ct_block = HCBT_SETFOCUS;
    SetLastError(0xdead);
    w = SetFocus(child); error = GetLastError();
    printf("Window/cbt_focus_block\t%s error=%lu now=%s active=%s%s\n", ct_who(w), error, ct_who(GetFocus()), ct_who(GetActiveWindow()), ct_text); ct_text[0] = 0;
    ct_block = -1; SetFocus(ct_a); ct_text[0] = 0;
    ct_block = HCBT_ACTIVATE;
    SetLastError(0xdead);
    w = SetActiveWindow(ct_b); error = GetLastError();
    printf("Window/cbt_active_block\t%s error=%lu now=%s focus=%s%s\n", ct_who(w), error, ct_who(GetActiveWindow()), ct_who(GetFocus()), ct_text); ct_text[0] = 0;
    SetLastError(0xdead);
    done = SetForegroundWindow(ct_b); error = GetLastError();
    printf("Window/cbt_foreground_block\t%d error=%lu now=%s front=%s%s\n", done, error, ct_who(GetActiveWindow()), ct_who(GetForegroundWindow()), ct_text); ct_text[0] = 0;
    ct_block = -1;
    SetForegroundWindow(ct_b); ct_pump(); ct_text[0] = 0;

    /* 最大、最小、还原：ShowWindow 的几种 */
    ShowWindow(ct_b, SW_SHOWMAXIMIZED); ct_print("maximize");
    ShowWindow(ct_b, SW_SHOWMAXIMIZED); ct_print("maximize_again");
    ShowWindow(ct_b, SW_RESTORE); ct_print("restore");
    ShowWindow(ct_b, SW_SHOWNORMAL); ct_print("normal_again");
    ShowWindow(ct_b, SW_MINIMIZE); ct_print("minimize");
    ct_pump(); ct_text[0] = 0;
    ShowWindow(ct_b, SW_SHOWNOACTIVATE); ct_print("restore_quiet");
    ShowWindow(ct_b, SW_HIDE); ct_print("hide");
    ShowWindow(ct_b, SW_SHOW); ct_print("show");
    ct_block = HCBT_MINMAX;
    done = ShowWindow(ct_b, SW_SHOWMAXIMIZED);
    printf("Window/cbt_minmax_block\t%d zoomed=%d%s\n", done, IsZoomed(ct_b), ct_text); ct_text[0] = 0;
    ct_block = -1;
    SetWindowPos(ct_b, NULL, 70, 80, 310, 210, SWP_NOZORDER); ct_print("setpos");
    MoveWindow(ct_b, 71, 81, 311, 211, TRUE); ct_print("movewindow");
    {
        WINDOWPLACEMENT p = {sizeof(p), 0, SW_SHOWNORMAL, {-1, -1}, {-1, -1}, {60, 60, 400, 300}};
        SetWindowPlacement(ct_b, &p); ct_print("placement");
    }

    /* 系统命令 */
    SendMessageW(ct_b, WM_SYSCOMMAND, SC_MAXIMIZE, 0x12345); ct_print("sys_maximize");
    SendMessageW(ct_b, WM_SYSCOMMAND, SC_RESTORE, 0); ct_print("sys_restore");
    ct_block = HCBT_SYSCOMMAND;
    SendMessageW(ct_b, WM_SYSCOMMAND, SC_CLOSE, 0);
    printf("Window/cbt_sys_block\talive=%d%s\n", IsWindow(ct_b), ct_text); ct_text[0] = 0;
    ct_block = -1;

    /* 销毁：拦住；换成下一个激活 */
    ct_block = HCBT_DESTROYWND;
    SetLastError(0xdead);
    done = DestroyWindow(ct_b); error = GetLastError();
    printf("Window/cbt_destroy_block\t%d error=%lu alive=%d%s\n", done, error, IsWindow(ct_b), ct_text); ct_text[0] = 0;
    ct_block = -1;
    SetForegroundWindow(ct_b); ct_pump(); ct_text[0] = 0;
    DestroyWindow(ct_b); ct_print("destroy_active");

    /* 对话框 */
    ct_print("before_dialog");
    done = (BOOL)DialogBoxIndirectParamW(inst, &dialog.t, ct_a, ct_dialog, 0);
    ct_log("got=%d", done); ct_print("dialog");
    UnhookWindowsHookEx(hook);

    /* A 版、两个一起装、在自己里面再建 */
    ct_text[0] = 0;
    hook = SetWindowsHookExA(WH_CBT, ct_hook_a, NULL, GetCurrentThreadId());
    w = ct_make(L"ansi", WS_OVERLAPPEDWINDOW, NULL, NULL);
    GetWindowRect(w, &r);
    ct_log("width=%ld", r.right - r.left); ct_print("ansi");
    DestroyWindow(w); ct_text[0] = 0;
    second = SetWindowsHookExW(WH_CBT, ct_hook, NULL, GetCurrentThreadId());
    w = ct_make(L"two", WS_OVERLAPPEDWINDOW, NULL, NULL);
    GetWindowRect(w, &r);
    ct_log("width=%ld", r.right - r.left); ct_print("chain");
    DestroyWindow(w); ct_text[0] = 0;
    UnhookWindowsHookEx(second);
    UnhookWindowsHookEx(hook);
    DestroyWindow(ct_a);
    ct_text[0] = 0;
}
