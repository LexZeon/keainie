/* SPDX-License-Identifier: MIT
 * 窗口和它的线程（里程碑 M9）：线程没了，它的窗口、没答的消息、没调的回调怎么办；画到一半窗口被挪走；对面闲了很久算不算没响应。
 * 文档「DestroyWindow」（线程结束时系统收它的窗口）「ExitThread」「SendMessageCallbackW」「SendMessageTimeoutW」「BeginPaint」。
 * 后一半（`Window/xact_*`）：别的线程摆、显示、换父窗口、改样式，窗口过程收到什么、活动窗口换不换（文档「WM_SYNCPAINT」）。
 * window.c 在 probe_send() 以后调 probe_owner()。 */
#define XO_EXIT (WM_APP + 0x381)
#define XO_SLOW (WM_APP + 0x382)
#define XO_NEST (WM_APP + 0x383)

static HWND xo_main, xo_other;
static HANDLE xo_ready, xo_done;
static char xo_line[600];
static volatile LONG xo_called;

static void xo_note(const char *format, ...)
{
    size_t n = strlen(xo_line);
    va_list args;
    va_start(args, format);
    if (n < sizeof(xo_line)) vsnprintf(xo_line + n, sizeof(xo_line) - n, format, args);
    va_end(args);
}

static void xo_print(const char *name)
{
    printf("Window/xowner_%s\t%s\n", name, xo_line);
    xo_line[0] = 0;
}

static LRESULT CALLBACK xo_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    switch (m) {
    case XO_EXIT: ExitThread(9);
    case XO_SLOW: Sleep((DWORD)wp); return 6;
    case XO_NEST: return SendMessageW((HWND)lp, XO_EXIT, 0, 0) + 100;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static HWND xo_window(DWORD style, HWND parent)
{
    return CreateWindowExW(0, L"probe owner", L"", style, 10, 10, 120, 90, parent, NULL, GetModuleHandleW(NULL), NULL);
}

static void xo_pump(DWORD ms)
{
    DWORD end = GetTickCount() + ms;
    MSG m;
    for (;;) {
        DWORD now;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        now = GetTickCount();
        if ((LONG)(end - now) <= 0) return;
        MsgWaitForMultipleObjects(0, NULL, FALSE, end - now, QS_ALLINPUT);
    }
}

/* 在主线程的窗口里建一个子窗口，不收就回去 */
static DWORD WINAPI xo_leaves_child(void *unused)
{
    (void)unused;
    xo_other = xo_window(WS_CHILD | WS_VISIBLE, xo_main);
    return 0;
}

static DWORD WINAPI xo_loops(void *style)
{
    MSG m;
    xo_other = xo_window((DWORD)(ULONG_PTR)style, NULL);
    SetEvent(xo_ready);
    while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
    if (IsWindow(xo_other)) DestroyWindow(xo_other);
    return 7;
}

static VOID CALLBACK xo_back(HWND w, UINT m, ULONG_PTR data, LRESULT result)
{
    (void)w;
    (void)m;
    xo_called = (LONG)(data * 100 + result);
}

/* 没有窗口、没取过消息的线程发一条要回调的 */
static DWORD WINAPI xo_wants_callback(void *unused)
{
    BOOL sent;
    (void)unused;
    sent = SendMessageCallbackW(xo_main, XO_SLOW, 0, 0, xo_back, 4);
    WaitForSingleObject(xo_done, 3000);
    xo_note("sent=%d before=%ld", sent, xo_called);
    xo_pump(50);
    xo_note(" after=%ld", xo_called);
    return 0;
}

static void xo_join(HANDLE thread)
{
    DWORD code = 0, waited = WaitForSingleObject(thread, 3000);
    GetExitCodeThread(thread, &code);
    xo_note(" waited=%lu code=%lu", waited, waited == WAIT_OBJECT_0 ? code : 0);
    CloseHandle(thread);
}

static HWND xa_one, xa_two, xa_child;
static HANDLE xa_go, xa_done;
static volatile LONG xa_on, xa_which;

/* 投递的消息、WM_PAINT 和这些谁先看两条线程的快慢，不记 */
static LRESULT CALLBACK xa_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    static const UINT kept[] = {WM_MOVE, WM_SIZE, WM_ACTIVATE, WM_SETFOCUS, WM_KILLFOCUS, WM_ENABLE, WM_SETTEXT,
        WM_SHOWWINDOW, WM_ACTIVATEAPP, WM_CANCELMODE, WM_CHILDACTIVATE, WM_GETMINMAXINFO, WM_WINDOWPOSCHANGING,
        WM_WINDOWPOSCHANGED, WM_STYLECHANGING, WM_STYLECHANGED, WM_NCCALCSIZE, WM_NCACTIVATE, WM_SYNCPAINT};
    unsigned i;
    for (i = 0; xa_on && i < sizeof(kept) / sizeof(kept[0]); i++) {
        if (kept[i] != m) continue;
        xo_note(" %s:%x/%lx", w == xa_one ? "1" : w == xa_two ? "2" : "c", m, InSendMessageEx(NULL));
        if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) xo_note("(%x)", ((WINDOWPOS *)lp)->flags);
        if (m == WM_SHOWWINDOW || m == WM_ACTIVATE || m == WM_ENABLE) xo_note("=%x", (unsigned)LOWORD(wp));
    }
    return DefWindowProcW(w, m, wp, lp);
}

static DWORD WINAPI xa_other(void *unused)
{
    const UINT still = SWP_NOZORDER | SWP_NOACTIVATE;
    (void)unused;
    for (;;) {
        LONG_PTR r = 0;
        HDWP d;
        WaitForSingleObject(xa_go, INFINITE);
        SetLastError(0xBEEF);
        switch (xa_which) {
        case 0: return 0;
        case 1: r = SetWindowPos(xa_two, HWND_TOP, 40, 50, 300, 200, 0); break;
        case 2: r = SetWindowPos(xa_two, NULL, 60, 70, 0, 0, SWP_NOSIZE | still); break;
        case 3: r = ShowWindow(xa_two, SW_HIDE); break;
        case 4: r = ShowWindow(xa_two, SW_SHOW); break;
        case 5: r = ShowWindow(xa_two, SW_SHOWNA); break;
        case 6: r = SetWindowLongW(xa_two, GWL_STYLE, GetWindowLongW(xa_two, GWL_STYLE) ^ WS_THICKFRAME) != 0; break;
        case 7: r = SetParent(xa_child, xa_one) == xa_two; break;
        case 8: r = SetFocus(xa_two) != NULL; break;
        case 9: r = EnableWindow(xa_two, FALSE); break;
        case 10: r = EnableWindow(xa_two, TRUE); break;
        case 11: r = MoveWindow(xa_child, 5, 6, 70, 30, TRUE); break;
        case 12:
            d = BeginDeferWindowPos(2);
            d = DeferWindowPos(d, xa_one, NULL, 10, 10, 0, 0, SWP_NOSIZE | still);
            d = DeferWindowPos(d, xa_two, NULL, 90, 90, 0, 0, SWP_NOSIZE | still);
            r = EndDeferWindowPos(d);
            break;
        case 13: r = SetWindowTextW(xa_two, L"t"); break;
        case 14: r = SetActiveWindow(xa_two) != NULL; break;
        case 15: r = BringWindowToTop(xa_one); break;
        }
        xo_note(" answer=%d error=%lx", (int)r, GetLastError());
        SetEvent(xa_done);
    }
}

static const char *xa_name(HWND w)
{
    return w == xa_one ? "1" : w == xa_two ? "2" : w == xa_child ? "c" : w ? "?" : "0";
}

/* 哪个在上面 */
static const char *xa_top(void)
{
    HWND w = xa_one;
    while (w && w != xa_two) w = GetWindow(w, GW_HWNDNEXT);
    return w ? "1" : "2";
}

static void xa_print(const char *name)
{
    xo_note(" active=%s top=%s", xa_name(GetActiveWindow()), xa_top());
    printf("Window/xact_%s\t%s\n", name, xo_line);
    xo_line[0] = 0;
    xo_pump(20);
}

/* 自己这条线程换活动窗口 */
static void xa_activate(const char *name, HWND w)
{
    HWND old;
    SetLastError(0xBEEF);
    xa_on = 1;
    old = SetActiveWindow(w);
    xa_on = 0;
    xo_note(" old=%s error=%lx", xa_name(old), GetLastError());
    xa_print(name);
}

static void xa_ask(const char *name, LONG which)
{
    xa_which = which;
    xa_on = 1;
    SetEvent(xa_go);
    while (WaitForSingleObject(xa_done, 0) == WAIT_TIMEOUT) xo_pump(5);
    xa_on = 0;
    xa_print(name);
}

static void probe_act(void)
{
    WNDCLASSW c = {0};
    HANDLE t;
    c.lpfnWndProc = xa_proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"probe act";
    RegisterClassW(&c);
    xa_go = CreateEventW(NULL, FALSE, FALSE, NULL);
    xa_done = CreateEventW(NULL, FALSE, FALSE, NULL);
    xa_one = CreateWindowW(L"probe act", L"1", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 200, NULL, NULL, c.hInstance, NULL);
    xa_two = CreateWindowW(L"probe act", L"2", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 0, 200, 200, NULL, NULL, c.hInstance, NULL);
    xa_child = CreateWindowW(L"probe act", L"c", WS_CHILD | WS_VISIBLE, 0, 0, 50, 20, xa_two, NULL, c.hInstance, NULL);
    t = CreateThread(NULL, 0, xa_other, NULL, 0, NULL);
    SetActiveWindow(xa_one);
    xo_pump(50);
    xa_ask("place", 1);
    xa_ask("move", 2);
    xa_ask("move_child", 11);
    xa_ask("hide_other", 3);
    xa_ask("show_other", 4);
    SetActiveWindow(xa_two);
    xo_pump(20);
    xa_ask("hide_active", 3);
    xa_ask("show_active", 4);
    xa_ask("hide_again", 3);
    xa_ask("show_na", 5);
    xa_ask("style", 6);
    xa_ask("set_parent", 7);
    SetActiveWindow(xa_one);
    xo_pump(20);
    xa_ask("focus", 8);
    xa_ask("set_active", 14);
    xa_ask("disable", 9);
    xa_ask("enable", 10);
    xa_ask("defer", 12);
    xa_ask("text", 13);
    SetActiveWindow(xa_two);
    xo_pump(20);
    xa_ask("bring_to_top", 15);
    xa_activate("own_one", xa_one);
    xa_activate("own_same", xa_one);
    xa_activate("own_two", xa_two);
    xa_activate("own_child", xa_child);
    xa_activate("own_bad", (HWND)(ULONG_PTR)0x7770);
    xa_activate("own_null", NULL);
    xa_which = 0;
    SetEvent(xa_go);
    WaitForSingleObject(t, 3000);
    CloseHandle(t);
    DestroyWindow(xa_one);
    DestroyWindow(xa_two);
    UnregisterClassW(L"probe act", NULL);
    CloseHandle(xa_go);
    CloseHandle(xa_done);
}

static void probe_owner(void)
{
    WNDCLASSW c = {0};
    HANDLE t;
    DWORD_PTR out;
    DWORD error, began;
    LRESULT r;
    RECT box;
    PAINTSTRUCT ps;
    HDC dc;
    c.lpfnWndProc = xo_proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"probe owner";
    RegisterClassW(&c);
    xo_ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    xo_done = CreateEventW(NULL, FALSE, FALSE, NULL);

    /* 线程没了，它建在别人窗口里的子窗口也没了；父窗口照样摆得动、收得掉 */
    xo_main = xo_window(WS_POPUP | WS_VISIBLE, NULL);
    t = CreateThread(NULL, 0, xo_leaves_child, NULL, 0, NULL);
    while (WaitForSingleObject(t, 0) == WAIT_TIMEOUT) xo_pump(10);
    CloseHandle(t);
    SetLastError(0);
    r = IsWindow(xo_other);
    xo_note("child=%d error=%lu first=%d", (int)r, GetLastError(), GetWindow(xo_main, GW_CHILD) != NULL);
    r = SetWindowPos(xo_main, NULL, 30, 30, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    xo_note(" move=%d", (int)r);
    r = DestroyWindow(xo_main);
    xo_note(" destroy=%d", (int)r);
    xo_print("child_left");

    /* 窗口过程里结束自己的线程：发的人、等线程的人都回得来 */
    t = CreateThread(NULL, 0, xo_loops, (void *)(ULONG_PTR)WS_POPUP, 0, NULL);
    WaitForSingleObject(xo_ready, 5000);
    SetLastError(0xBEEF);
    r = SendMessageW(xo_other, XO_EXIT, 0, 0);
    error = GetLastError();
    xo_note("answer=%d error=%lx window=%d", (int)r, error, IsWindow(xo_other));
    xo_join(t);
    xo_print("exit_in_proc");

    /* 回调要回到一条还没有消息队列的线程 */
    xo_main = xo_window(WS_POPUP, NULL);
    t = CreateThread(NULL, 0, xo_wants_callback, NULL, 0, NULL);
    xo_pump(80);
    SetEvent(xo_done);
    xo_join(t);
    xo_print("callback_no_queue");

    /* 画到一半自己把窗口挪走：能画的那块跟着窗口走 */
    ShowWindow(xo_main, SW_SHOWNA);
    xo_pump(30);
    SetRect(&box, 20, 10, 60, 50);
    InvalidateRect(xo_main, &box, FALSE);
    dc = BeginPaint(xo_main, &ps);
    r = GetClipBox(dc, &box);
    xo_note("paint=%ld,%ld,%ld,%ld box=%d:%ld,%ld,%ld,%ld", ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right,
            ps.rcPaint.bottom, (int)r, box.left, box.top, box.right, box.bottom);
    SetWindowPos(xo_main, NULL, 200, 150, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    r = GetClipBox(dc, &box);
    xo_note(" moved=%d:%ld,%ld,%ld,%ld", (int)r, box.left, box.top, box.right, box.bottom);
    EndPaint(xo_main, &ps);
    DestroyWindow(xo_main);
    xo_print("moved_while_painting");

    /* 对面在 GetMessage 里闲了 5 秒多：不算没响应 */
    t = CreateThread(NULL, 0, xo_loops, (void *)(ULONG_PTR)WS_POPUP, 0, NULL);
    WaitForSingleObject(xo_ready, 5000);
    Sleep(5400);
    out = 0x99;
    SetLastError(0xBEEF);
    r = SendMessageTimeoutW(xo_other, XO_SLOW, 0, 0, SMTO_ABORTIFHUNG, 2000, &out);
    error = GetLastError();
    xo_note("abort=%d out=%llx error=%lx", (int)r, (unsigned long long)out, error);
    out = 0x99;
    began = GetTickCount();
    SetLastError(0xBEEF);
    r = SendMessageTimeoutW(xo_other, XO_SLOW, 300, 0, SMTO_NOTIMEOUTIFNOTHUNG, 60, &out);
    error = GetLastError();
    xo_note(" keep=%d out=%llx error=%lx long=%d hung=%d", (int)r, (unsigned long long)out, error,
            GetTickCount() - began >= 250, IsHungAppWindow(xo_other));
    PostThreadMessageW(GetWindowThreadProcessId(xo_other, NULL), WM_QUIT, 0, 0);
    xo_join(t);
    xo_print("idle_is_not_hung");

    UnregisterClassW(L"probe owner", NULL);
    CloseHandle(xo_ready);
    CloseHandle(xo_done);
    probe_act();
}
