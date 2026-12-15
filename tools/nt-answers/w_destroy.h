/* SPDX-License-Identifier: MIT
 * 销毁、隐藏窗口（ADR 0275；文档「DestroyWindow」「WM_DESTROY」「WM_NCDESTROY」「WM_PARENTNOTIFY」「ShowWindow」「WM_SHOWWINDOW」
 * 「WM_WINDOWPOSCHANGING」「WM_ACTIVATE」「WM_ACTIVATEAPP」「IsWindow」）。
 * destroy_tree：前台的顶层窗口 p 带一个子窗口 c、一个被它拥有的弹出窗口 o，后面还有一个顶层窗口 q；销毁 p，
 * 记每个窗口按什么次序收到哪些消息、前台交给谁。另外几问：销毁看不见的窗口、别的线程的窗口、不在的窗口、销毁两次、
 * 销毁以后它的投递消息和计时器还在不在、SW_HIDE 隐藏活动窗口；五种窗口（普通的、没主人的弹出窗口、有主人的、工具窗口、
 * 有主人但 WS_EX_APPWINDOW 的）刚显示、刚隐藏时 WM_WINDOWPOSCHANGED 多给的那一位和 ShowWindow 答几（hide_flags）。
 * window.c 在 main 前包含这个文件，probe_focus() 以后调 probe_destroy()。 */
#define DESTROY_LOG 64

static HWND destroy_p, destroy_c, destroy_o, destroy_q, destroy_h;
static char destroy_log[DESTROY_LOG][28];
static int destroy_logged, destroy_recording;
static DWORD destroy_other_thread_id;

static const char *destroy_name(UINT_PTR h)
{
    if (!h) return "0";
    if ((HWND)h == destroy_p) return "p";
    if ((HWND)h == destroy_c) return "c";
    if ((HWND)h == destroy_o) return "o";
    if ((HWND)h == destroy_q) return "q";
    if ((HWND)h == destroy_h) return "h";
    return "x";
}

static const char *destroy_thread_name(DWORD t)
{
    if (!t) return "0";
    if (t == GetCurrentThreadId()) return "me";
    return "tx";
}

/* 记下销毁、隐藏、激活、焦点有关的消息：哪个窗口、消息号、参数（窗口换成名字，位置变化只记标志） */
static void destroy_note(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char *at;
    if (!destroy_recording || destroy_logged >= DESTROY_LOG) return;
    at = destroy_log[destroy_logged];
    switch (m) {
    case 0x0090:
        snprintf(at, 28, "%s:90(%lx,%lx)", destroy_name((UINT_PTR)w), (unsigned long)wp, (unsigned long)lp);
        break;
    case WM_DESTROY:
    case WM_NCDESTROY:
        snprintf(at, 28, "%s:%02x", destroy_name((UINT_PTR)w), m);
        break;
    case WM_SHOWWINDOW:
        snprintf(at, 28, "%s:18(%u,%lx)", destroy_name((UINT_PTR)w), (unsigned)wp, (unsigned long)lp);
        break;
    case WM_WINDOWPOSCHANGING:
    case WM_WINDOWPOSCHANGED:
        snprintf(at, 28, "%s:%02x(%x)", destroy_name((UINT_PTR)w), m, ((WINDOWPOS *)lp)->flags);
        break;
    case WM_PARENTNOTIFY:
        snprintf(at, 28, "%s:210(%x,%s)", destroy_name((UINT_PTR)w), LOWORD(wp), destroy_name((UINT_PTR)lp));
        break;
    case WM_ACTIVATE:
        snprintf(at, 28, "%s:06(%u,%s)", destroy_name((UINT_PTR)w), (unsigned)LOWORD(wp), destroy_name((UINT_PTR)lp));
        break;
    case WM_NCACTIVATE:
        snprintf(at, 28, "%s:86(%u)", destroy_name((UINT_PTR)w), (unsigned)wp);
        break;
    case WM_ACTIVATEAPP:
        snprintf(at, 28, "%s:1c(%u,%s)", destroy_name((UINT_PTR)w), (unsigned)wp, destroy_thread_name((DWORD)lp));
        break;
    case WM_SETFOCUS:
    case WM_KILLFOCUS:
        snprintf(at, 28, "%s:%02x(%s)", destroy_name((UINT_PTR)w), m, destroy_name(wp));
        break;
    default:
        return;
    }
    ++destroy_logged;
}

/* hide_flags：只记这一扇窗口最近一次 WM_WINDOWPOSCHANGED 的标志 */
static HWND destroy_target;
static UINT destroy_changed;

static LRESULT CALLBACK destroy_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_WINDOWPOSCHANGED && w == destroy_target) destroy_changed = ((WINDOWPOS *)lp)->flags;
    destroy_note(w, m, wp, lp);
    return DefWindowProcW(w, m, wp, lp);
}

static void destroy_start(void)
{
    MSG msg;
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    destroy_logged = 0;
    destroy_recording = 1;
}

static void destroy_print(const char *name, const char *tail)
{
    int i;
    destroy_recording = 0;
    printf("Window/%s\t", name);
    for (i = 0; i < destroy_logged; i++) printf("%s%s", i ? " " : "", destroy_log[i]);
    printf("%s%s\n", destroy_logged ? " " : "", tail);
}

static HWND destroy_make(const wchar_t *title, DWORD style, HWND parent, int x)
{
    return CreateWindowExW(0, L"KeainieDestroy", title, style, x, 80, 240, 160, parent, NULL, GetModuleHandleW(NULL), NULL);
}

/* 另一条线程建一扇窗口，等主线程试过销毁它，再自己销毁、退出 */
static HWND destroy_other_window;
static HANDLE destroy_made, destroy_go;

static DWORD WINAPI destroy_other_main(void *unused)
{
    MSG msg;
    (void)unused;
    destroy_other_window = destroy_make(L"other", WS_OVERLAPPEDWINDOW, NULL, 600);
    SetEvent(destroy_made);
    while (MsgWaitForMultipleObjects(1, &destroy_go, FALSE, 5000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1)
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    DestroyWindow(destroy_other_window);
    return 0;
}

/* 一扇没激活的窗口 SW_SHOWNA 显示、再 SW_SHOWNA、SW_HIDE 隐藏：显示、隐藏那两次 WM_WINDOWPOSCHANGED 的标志，后两次 ShowWindow 答几 */
static int hide_flags_one(char *out, size_t n, const char *name, DWORD ex, DWORD style, HWND owner)
{
    HWND w = CreateWindowExW(ex, L"KeainieDestroy", L"f", style, 600, 80, 200, 120, owner, NULL, GetModuleHandleW(NULL), NULL);
    UINT shown, hidden;
    BOOL again, hide;
    destroy_target = w;
    destroy_changed = 0;
    ShowWindow(w, SW_SHOWNA);
    shown = destroy_changed;
    again = ShowWindow(w, SW_SHOWNA);
    destroy_changed = 0;
    hide = ShowWindow(w, SW_HIDE);
    hidden = destroy_changed;
    destroy_target = NULL;
    DestroyWindow(w);
    return snprintf(out, n, " %s=%x/%x/%d/%d", name, shown, hidden, again, hide);
}

static void probe_destroy(void)
{
    WNDCLASSW wc = {0};
    char tail[96];
    MSG msg;
    BOOL ret;
    DWORD error;
    int posted, timers;
    HANDLE thread;

    wc.lpfnWndProc = destroy_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieDestroy";
    RegisterClassW(&wc);

    /* 前台的 p：子窗口 c、被拥有的 o；后面一扇不相干的 q */
    destroy_q = destroy_make(L"q", WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL, 300);
    destroy_p = destroy_make(L"p", WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL, 40);
    destroy_c = destroy_make(L"c", WS_CHILD | WS_VISIBLE, destroy_p, 10);
    destroy_o = destroy_make(L"o", WS_POPUP | WS_VISIBLE, destroy_p, 120);
    SetForegroundWindow(destroy_p);
    SetFocus(destroy_p);
    destroy_start();
    ret = DestroyWindow(destroy_p);
    snprintf(tail, sizeof tail, "| ret=%d foreground=%s active=%s focus=%s alive=%d%d%d%d", ret,
             destroy_name((UINT_PTR)GetForegroundWindow()), destroy_name((UINT_PTR)GetActiveWindow()),
             destroy_name((UINT_PTR)GetFocus()), IsWindow(destroy_p) != 0, IsWindow(destroy_c) != 0, IsWindow(destroy_o) != 0,
             IsWindow(destroy_q) != 0);
    destroy_print("destroy_tree", tail);

    /* 看不见的窗口 */
    destroy_h = destroy_make(L"h", WS_OVERLAPPEDWINDOW, NULL, 500);
    destroy_start();
    ret = DestroyWindow(destroy_h);
    snprintf(tail, sizeof tail, "| ret=%d foreground=%s", ret, destroy_name((UINT_PTR)GetForegroundWindow()));
    destroy_print("destroy_hidden", tail);

    /* 销毁两次、不在的窗口 */
    SetLastError(0xdeadbeef);
    ret = DestroyWindow(destroy_h);
    error = GetLastError();
    printf("Window/destroy_twice\tret=%d error=%lu\n", ret, (unsigned long)error);
    SetLastError(0xdeadbeef);
    ret = DestroyWindow((HWND)(UINT_PTR)0x12345678);
    error = GetLastError();
    printf("Window/destroy_bad\tret=%d error=%lu\n", ret, (unsigned long)error);

    /* 别的线程的窗口 */
    destroy_made = CreateEventW(NULL, TRUE, FALSE, NULL);
    destroy_go = CreateEventW(NULL, TRUE, FALSE, NULL);
    thread = CreateThread(NULL, 0, destroy_other_main, NULL, 0, &destroy_other_thread_id);
    WaitForSingleObject(destroy_made, 5000);
    SetLastError(0xdeadbeef);
    ret = DestroyWindow(destroy_other_window);
    error = GetLastError();
    printf("Window/destroy_other_thread\tret=%d error=%lu alive=%d\n", ret, (unsigned long)error, IsWindow(destroy_other_window) != 0);
    SetEvent(destroy_go);
    WaitForSingleObject(thread, 5000);
    CloseHandle(thread);
    CloseHandle(destroy_made);
    CloseHandle(destroy_go);

    /* 销毁以后，它的投递消息、计时器还取不取得到 */
    destroy_h = destroy_make(L"h", WS_OVERLAPPEDWINDOW, NULL, 500);
    PostMessageW(destroy_h, WM_APP + 0x382, 1, 2);
    SetTimer(destroy_h, 9, 10, NULL);
    Sleep(40);
    DestroyWindow(destroy_h);
    posted = timers = 0;
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
        if (msg.message == WM_APP + 0x382) ++posted;
        if (msg.message == WM_TIMER && msg.wParam == 9) ++timers;
        DispatchMessageW(&msg);
    }
    printf("Window/destroy_queue\tposted=%d timer=%d\n", posted, timers);

    /* SW_HIDE 隐藏活动窗口：消息、前台交给谁 */
    destroy_p = destroy_make(L"p", WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL, 40);
    SetForegroundWindow(destroy_p);
    SetFocus(destroy_p);
    destroy_start();
    ret = ShowWindow(destroy_p, SW_HIDE);
    snprintf(tail, sizeof tail, "| ret=%d visible=%d foreground=%s active=%s focus=%s", ret, IsWindowVisible(destroy_p) != 0,
             destroy_name((UINT_PTR)GetForegroundWindow()), destroy_name((UINT_PTR)GetActiveWindow()),
             destroy_name((UINT_PTR)GetFocus()));
    destroy_print("hide_active", tail);
    /* 刚隐藏、刚显示时 WM_WINDOWPOSCHANGED 多出来的那一位（0x20000000、0x10000000）跟着什么：p 是前台，这几扇都不激活。
     * 普通的、没主人的弹出窗口、有主人的、工具窗口、有主人但 WS_EX_APPWINDOW 的 */
    ShowWindow(destroy_p, SW_SHOW);
    SetForegroundWindow(destroy_p);
    {
        char line[200];
        int at = 0;
        at += hide_flags_one(line + at, sizeof line - at, "overlapped", 0, WS_OVERLAPPEDWINDOW, NULL);
        at += hide_flags_one(line + at, sizeof line - at, "popup", 0, WS_POPUP, NULL);
        at += hide_flags_one(line + at, sizeof line - at, "owned", 0, WS_OVERLAPPEDWINDOW, destroy_p);
        at += hide_flags_one(line + at, sizeof line - at, "tool", WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW, NULL);
        hide_flags_one(line + at, sizeof line - at, "appwindow", WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW, destroy_p);
        printf("Window/hide_flags\t%s | foreground=%s\n", line + 1, destroy_name((UINT_PTR)GetForegroundWindow()));
    }
    DestroyWindow(destroy_p);
    DestroyWindow(destroy_q);
}
