/* SPDX-License-Identifier: MIT
 * 前台、焦点、计时器（ADR 0273；文档「SetForegroundWindow」「SetFocus」「GetFocus」「GetActiveWindow」「WM_ACTIVATE」「WM_NCACTIVATE」
 * 「WM_SETFOCUS」「WM_KILLFOCUS」「SetTimer」「KillTimer」「WM_TIMER」「TIMERPROC」「GetQueueStatus」「About Messages and Message Queues」）。
 * 自己开两个顶层窗口 a、b（同一条线程）和另一条线程上的 c，看换焦点、换前台时两边按什么次序收到哪些消息、答什么；
 * 计时器：答的号、WM_TIMER 的 hwnd/wParam/lParam、到点前不来、不取时只攒一条、排在投递的后面、换间隔、撤掉、没有窗口的、带回调的、
 * GetMessage 等得到它。时间只打对不对得上（大约几十毫秒以内），不打具体毫秒数。
 * window.c 在 main 前包含这个文件，键盘鼠标几问以后调 probe_focus()。 */
#define FOCUS_LOG 48
#define FOCUS_APP (WM_APP + 0x381)

static HWND focus_a, focus_b, focus_c;
static char focus_log[FOCUS_LOG][24], focus_c_log[FOCUS_LOG][24];
static int focus_logged;
static volatile LONG focus_c_logged;
static DWORD focus_main_thread;
static int focus_proc_calls, focus_proc_id_ok, focus_wndproc_timer;
static DWORD focus_c_thread;

/* 窗口和线程起个名字，打出来和机器无关 */
static const char *focus_name(UINT_PTR h)
{
    if (!h) return "0";
    if ((HWND)h == focus_a) return "a";
    if ((HWND)h == focus_b) return "b";
    if ((HWND)h == focus_c) return "c";
    return "x";
}

static const char *focus_thread_name(DWORD t)
{
    if (!t) return "0";
    if (t == GetCurrentThreadId()) return "me";
    if (t == focus_c_thread) return "tc";
    return "tx";
}

/* 记下跟激活、焦点有关的消息：哪个窗口、消息号、两个参数（窗口换成名字）。两条线程各记各的，不抢同一份 */
static void focus_note(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char *at;
    BOOL mine = GetCurrentThreadId() == focus_main_thread;
    int n = mine ? focus_logged : (int)focus_c_logged;
    if (n >= FOCUS_LOG) return;
    at = mine ? focus_log[n] : focus_c_log[n];
    switch (m) {
    case WM_ACTIVATE:
        snprintf(at, 24, "%s:06(%u,%s)", focus_name((UINT_PTR)w), (unsigned)LOWORD(wp), focus_name((UINT_PTR)lp));
        break;
    case WM_SETFOCUS:
    case WM_KILLFOCUS:
        snprintf(at, 24, "%s:%02x(%s)", focus_name((UINT_PTR)w), m, focus_name(wp));
        break;
    case WM_ACTIVATEAPP:
        snprintf(at, 24, "%s:1c(%u,%s)", focus_name((UINT_PTR)w), (unsigned)wp, focus_thread_name((DWORD)lp));
        break;
    case WM_NCACTIVATE:
        snprintf(at, 24, "%s:86(%u)", focus_name((UINT_PTR)w), (unsigned)wp);
        break;
    case WM_IME_SETCONTEXT:
        snprintf(at, 24, "%s:281(%u)", focus_name((UINT_PTR)w), (unsigned)wp);
        break;
    case WM_IME_NOTIFY:
        snprintf(at, 24, "%s:282(%x)", focus_name((UINT_PTR)w), (unsigned)wp);
        break;
    case WM_WINDOWPOSCHANGING:
    case WM_WINDOWPOSCHANGED:
        snprintf(at, 24, "%s:%02x", focus_name((UINT_PTR)w), m);
        break;
    default:
        return;
    }
    if (mine) ++focus_logged;
    else InterlockedIncrement(&focus_c_logged);
}

static LRESULT CALLBACK focus_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_TIMER) {
        ++focus_wndproc_timer;
        return 0;
    }
    focus_note(w, m, wp, lp);
    return DefWindowProcW(w, m, wp, lp);
}

static void CALLBACK focus_timer_proc(HWND w, UINT m, UINT_PTR id, DWORD time)
{
    ++focus_proc_calls;
    focus_proc_id_ok = w == focus_a && m == WM_TIMER && id == 9 && time - GetTickCount() + 1000 < 2000;
}

/* 记下的消息连成一行打出来（c 那条线程记的跟在 | 后面），打完清空 */
static void focus_print(const char *name, const char *extra)
{
    int i, n = (int)focus_c_logged;
    printf("Window/%s\t%s", name, extra);
    for (i = 0; i < focus_logged; ++i) printf(" %s", focus_log[i]);
    if (n) printf(" |");
    for (i = 0; i < n; ++i) printf(" %s", focus_c_log[i]);
    printf("\n");
    focus_logged = 0;
    focus_c_logged = 0;
}

/* 转 ms 毫秒消息（交给窗口过程），别的线程发来的、换前台时系统给的都在这时候处理 */
static void focus_pump(DWORD ms)
{
    DWORD start = GetTickCount();
    MSG m;
    for (;;) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        if (GetTickCount() - start >= ms) break;
        MsgWaitForMultipleObjects(0, NULL, FALSE, 10, QS_ALLINPUT);
    }
}

/* 把自己队列里的都取掉（交给窗口过程），记下的清空 */
static void focus_drain(void)
{
    focus_pump(0);
    focus_logged = 0;
    focus_c_logged = 0;
}

/* c 那条线程：开窗口、转消息，直到收到 WM_QUIT */
static DWORD WINAPI focus_c_main(void *ready)
{
    MSG m;
    focus_c = CreateWindowExW(0, L"KeainieFocusProbe", L"c", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 300, 260, 200, 150, NULL, NULL,
                              GetModuleHandleW(NULL), NULL);
    SetEvent((HANDLE)ready);
    while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
    return 0;
}

/* 等 ms 毫秒里取 hwnd 的 WM_TIMER（filter 只要 WM_TIMER），取到一条就停；答取到没有，写进 *got */
static BOOL focus_wait_timer(HWND hwnd, DWORD ms, MSG *got)
{
    DWORD start = GetTickCount();
    while (GetTickCount() - start < ms) {
        if (PeekMessageW(got, hwnd, WM_TIMER, WM_TIMER, PM_REMOVE)) return TRUE;
        Sleep(2);
    }
    return FALSE;
}

/* 投一条给自己的，过 1.5 秒还没被取走就说明 GetMessage 没被计时器叫醒（不让题卡死） */
static DWORD WINAPI focus_safety(void *unused)
{
    (void)unused;
    Sleep(1500);
    PostMessageW(focus_a, FOCUS_APP, 0, 0);
    return 0;
}

static void probe_focus(void)
{
    WNDCLASSW wc = {0};
    HANDLE ready, thread;
    HWND r;
    BOOL ok;
    MSG m;
    DWORD start, error;
    UINT_PTR id;
    int count, i;
    char text[96];

    focus_main_thread = GetCurrentThreadId();
    wc.lpfnWndProc = focus_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieFocusProbe";
    if (!RegisterClassW(&wc)) {
        printf("Window/focus_window\tregister=0\n");
        return;
    }
    focus_a = CreateWindowExW(0, wc.lpszClassName, L"a", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, 60, 240, 180, NULL, NULL,
                              wc.hInstance, NULL);
    focus_b = CreateWindowExW(0, wc.lpszClassName, L"b", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 340, 60, 240, 180, NULL, NULL,
                              wc.hInstance, NULL);
    ready = CreateEventW(NULL, TRUE, FALSE, NULL);
    thread = CreateThread(NULL, 0, focus_c_main, ready, 0, &focus_c_thread);
    start = GetTickCount();
    while (MsgWaitForMultipleObjects(1, &ready, FALSE, 100, QS_ALLINPUT) != WAIT_OBJECT_0 && GetTickCount() - start < 5000)
        focus_pump(0);
    ok = SetForegroundWindow(focus_a);
    focus_pump(100);
    focus_drain();
    printf("Window/focus_window\tset=%d foreground=%s active=%s focus=%s c=%d\n", !!ok, focus_name((UINT_PTR)GetForegroundWindow()),
           focus_name((UINT_PTR)GetActiveWindow()), focus_name((UINT_PTR)GetFocus()), focus_c != NULL);

    /* 同一条线程里把焦点给另一个顶层窗口：它所在的顶层窗口跟着激活 */
    r = SetFocus(focus_b);
    snprintf(text, sizeof text, "ret=%s focus=%s active=%s foreground=%s", focus_name((UINT_PTR)r),
             focus_name((UINT_PTR)GetFocus()), focus_name((UINT_PTR)GetActiveWindow()),
             focus_name((UINT_PTR)GetForegroundWindow()));
    focus_print("focus_switch", text);

    r = SetFocus(NULL);
    snprintf(text, sizeof text, "ret=%s focus=%s active=%s", focus_name((UINT_PTR)r), focus_name((UINT_PTR)GetFocus()),
             focus_name((UINT_PTR)GetActiveWindow()));
    focus_print("focus_null", text);

    r = SetFocus(focus_b);
    snprintf(text, sizeof text, "ret=%s focus=%s", focus_name((UINT_PTR)r), focus_name((UINT_PTR)GetFocus()));
    focus_print("focus_again", text);

    r = SetFocus(focus_b);
    snprintf(text, sizeof text, "ret=%s focus=%s", focus_name((UINT_PTR)r), focus_name((UINT_PTR)GetFocus()));
    focus_print("focus_same", text);

    SetLastError(0xdeadbeef);
    r = SetFocus((HWND)(UINT_PTR)0x1234);
    error = GetLastError();
    snprintf(text, sizeof text, "ret=%s error=%lu focus=%s", focus_name((UINT_PTR)r), error, focus_name((UINT_PTR)GetFocus()));
    focus_print("focus_bad", text);

    SetLastError(0xdeadbeef);
    r = SetFocus(focus_c);
    error = GetLastError();
    snprintf(text, sizeof text, "ret=%s error=%lu focus=%s", focus_name((UINT_PTR)r), error, focus_name((UINT_PTR)GetFocus()));
    focus_print("focus_other_thread", text);

    /* 换前台：a 回到前台 */
    ok = SetForegroundWindow(focus_a);
    snprintf(text, sizeof text, "ret=%d foreground=%s active=%s focus=%s", !!ok, focus_name((UINT_PTR)GetForegroundWindow()),
             focus_name((UINT_PTR)GetActiveWindow()), focus_name((UINT_PTR)GetFocus()));
    focus_print("foreground_switch", text);

    ok = SetForegroundWindow(focus_a);
    snprintf(text, sizeof text, "ret=%d", !!ok);
    focus_print("foreground_same", text);

    SetLastError(0xdeadbeef);
    ok = SetForegroundWindow((HWND)(UINT_PTR)0x1234);
    error = GetLastError();
    snprintf(text, sizeof text, "ret=%d error=%lu foreground=%s", !!ok, error, focus_name((UINT_PTR)GetForegroundWindow()));
    focus_print("foreground_bad", text);

    SetLastError(0xdeadbeef);
    ok = SetForegroundWindow(NULL);
    error = GetLastError();
    snprintf(text, sizeof text, "ret=%d error=%lu foreground=%s", !!ok, error, focus_name((UINT_PTR)GetForegroundWindow()));
    focus_print("foreground_null", text);

    /* 另一条线程的窗口当前台：这条线程的活动窗口、焦点怎样；再换回来 */
    ok = SetForegroundWindow(focus_c);
    focus_pump(150);
    snprintf(text, sizeof text, "ret=%d foreground=%s active=%s focus=%s", !!ok, focus_name((UINT_PTR)GetForegroundWindow()),
             focus_name((UINT_PTR)GetActiveWindow()), focus_name((UINT_PTR)GetFocus()));
    focus_print("foreground_other_thread", text);
    ok = SetForegroundWindow(focus_a);
    focus_pump(150);
    snprintf(text, sizeof text, "ret=%d foreground=%s active=%s focus=%s", !!ok, focus_name((UINT_PTR)GetForegroundWindow()),
             focus_name((UINT_PTR)GetActiveWindow()), focus_name((UINT_PTR)GetFocus()));
    focus_print("foreground_back", text);
    focus_drain();

    /* 计时器 */
    id = SetTimer(focus_a, 7, 30, NULL);
    start = GetTickCount();
    i = PeekMessageW(&m, focus_a, WM_TIMER, WM_TIMER, PM_REMOVE);
    m = (MSG){0};
    ok = focus_wait_timer(focus_a, 1000, &m);
    printf("Window/timer_set\tret=%llu immediate=%d got=%d hwnd=%s wparam=%llu lparam=%llu late=%d time_ok=%d\n",
           (unsigned long long)id, i, !!ok, focus_name((UINT_PTR)m.hwnd), (unsigned long long)m.wParam,
           (unsigned long long)m.lParam, !ok || GetTickCount() - start > 500, ok && m.time - start < 1000);
    /* 一直转着取：200 毫秒里来了几次（30 毫秒一次，按 15.6 毫秒一格，至少 3 次） */
    start = GetTickCount();
    count = 0;
    while (GetTickCount() - start < 200) {
        if (PeekMessageW(&m, focus_a, WM_TIMER, WM_TIMER, PM_REMOVE)) ++count;
        else Sleep(2);
    }
    printf("Window/timer_repeat\tat_least_3=%d at_most_10=%d\n", count >= 3, count <= 10);

    /* 不取：过了好几个间隔，队列里也只有一条 */
    Sleep(200);
    count = 0;
    for (i = 0; i < 10 && PeekMessageW(&m, focus_a, WM_TIMER, WM_TIMER, PM_REMOVE); ++i) ++count;
    printf("Window/timer_coalesce\tcount=%d\n", count);

    /* 到点以后 GetQueueStatus 有 QS_TIMER；投递的先取，WM_TIMER 后取 */
    Sleep(60);
    i = (int)GetQueueStatus(QS_TIMER);
    PostMessageW(focus_a, FOCUS_APP, 0, 0);
    {
        MSG first = {0}, second = {0};
        BOOL got1 = PeekMessageW(&first, focus_a, 0, 0, PM_REMOVE);
        BOOL got2 = PeekMessageW(&second, focus_a, 0, 0, PM_REMOVE);
        printf("Window/timer_order\tstatus_now=%d first=%s second=%s\n", (HIWORD(i) & QS_TIMER) != 0,
               got1 && first.message == FOCUS_APP ? "app" : got1 && first.message == WM_TIMER ? "timer" : "other",
               got2 && second.message == FOCUS_APP ? "app" : got2 && second.message == WM_TIMER ? "timer" : "other");
    }

    /* 同一个号再设一次：换成 1 秒，300 毫秒里不来 */
    id = SetTimer(focus_a, 7, 1000, NULL);
    focus_drain();
    ok = focus_wait_timer(focus_a, 300, &m);
    printf("Window/timer_reset\tret=%llu got=%d\n", (unsigned long long)id, !!ok);

    ok = KillTimer(focus_a, 7);
    SetLastError(0xdeadbeef);
    {
        BOOL again = KillTimer(focus_a, 7);
        error = GetLastError();
        printf("Window/timer_kill\tfirst=%d second=%d error=%lu\n", !!ok, !!again, error);
    }

    /* 到点了没取就撤掉：还取得到吗 */
    SetTimer(focus_a, 11, 20, NULL);
    Sleep(100);
    ok = KillTimer(focus_a, 11);
    printf("Window/timer_kill_pending\tkilled=%d still_there=%d\n", !!ok,
           PeekMessageW(&m, focus_a, WM_TIMER, WM_TIMER, PM_REMOVE));

    /* 没有窗口的：答一个新号，WM_TIMER 的 hwnd 是 0，wParam 是那个号 */
    id = SetTimer(NULL, 0, 20, NULL);
    m = (MSG){0};
    ok = focus_wait_timer(NULL, 1000, &m);
    printf("Window/timer_no_window\tnonzero=%d got=%d hwnd=%s wparam_is_id=%d killed=%d\n", id != 0, !!ok,
           focus_name((UINT_PTR)m.hwnd), ok && m.wParam == id, KillTimer(NULL, id));

    /* 带回调的：lParam 是回调，DispatchMessage 调回调、不进窗口过程 */
    focus_proc_calls = focus_wndproc_timer = 0;
    SetTimer(focus_a, 9, 20, focus_timer_proc);
    ok = focus_wait_timer(focus_a, 1000, &m);
    if (ok) DispatchMessageW(&m);
    printf("Window/timer_proc\tgot=%d lparam_is_proc=%d called=%d args=%d wndproc=%d killed=%d\n", !!ok,
           ok && m.lParam == (LPARAM)focus_timer_proc, focus_proc_calls, focus_proc_id_ok, focus_wndproc_timer,
           KillTimer(focus_a, 9));

    /* 别的线程的窗口、不在的窗口设计时器：答什么、错误码 */
    SetLastError(0xdeadbeef);
    id = SetTimer(focus_c, 5, 20, NULL);
    error = GetLastError();
    SetLastError(0xdeadbeef);
    ok = KillTimer(focus_c, 5);
    printf("Window/timer_other_thread\tret=%llu error=%lu kill=%d kill_error=%lu\n", (unsigned long long)id, error, !!ok,
           GetLastError());
    SetLastError(0xdeadbeef);
    id = SetTimer((HWND)(UINT_PTR)0x1234, 5, 20, NULL);
    error = GetLastError();
    SetLastError(0xdeadbeef);
    ok = KillTimer((HWND)(UINT_PTR)0x1234, 5);
    printf("Window/timer_bad_window\tret=%llu error=%lu kill=%d kill_error=%lu\n", (unsigned long long)id, error, !!ok,
           GetLastError());

    /* PM_NOREMOVE 取到的计时器还在，取得走。取走以后马上再取有没有跟时机有关（真 Windows 两次跑答得不一样），不打 */
    SetTimer(focus_a, 13, 20, NULL);
    Sleep(80);
    {
        BOOL first = PeekMessageW(&m, focus_a, WM_TIMER, WM_TIMER, PM_NOREMOVE);
        BOOL second = PeekMessageW(&m, focus_a, WM_TIMER, WM_TIMER, PM_NOREMOVE);
        BOOL removed = PeekMessageW(&m, focus_a, WM_TIMER, WM_TIMER, PM_REMOVE);
        printf("Window/timer_noremove\tfirst=%d second=%d removed=%d killed=%d\n", !!first, !!second, !!removed,
               KillTimer(focus_a, 13));
        focus_drain();
    }

    /* PM_NOREMOVE 看到的 WM_TIMER 是不是变成了一条投递的：撤掉计时器以后还取得到；比它后投的排在它后面
     * （第三次取有没有跟时机有关，2022、2025 答得不一样，不打） */
    SetTimer(focus_a, 15, 20, NULL);
    Sleep(80);
    {
        BOOL seen = PeekMessageW(&m, focus_a, WM_TIMER, WM_TIMER, PM_NOREMOVE);
        BOOL killed = KillTimer(focus_a, 15);
        BOOL got = PeekMessageW(&m, focus_a, WM_TIMER, WM_TIMER, PM_REMOVE);
        BOOL more = PeekMessageW(&m, focus_a, WM_TIMER, WM_TIMER, PM_REMOVE);
        printf("Window/timer_noremove_kill\tseen=%d killed=%d got=%d more=%d\n", !!seen, !!killed, !!got, !!more);
    }
    SetTimer(focus_a, 16, 20, NULL);
    Sleep(80);
    {
        MSG first = {0}, second = {0};
        BOOL seen = PeekMessageW(&m, focus_a, 0, 0, PM_NOREMOVE) && m.message == WM_TIMER;
        PostMessageW(focus_a, FOCUS_APP, 0, 0);
        PeekMessageW(&first, focus_a, 0, 0, PM_REMOVE);
        PeekMessageW(&second, focus_a, 0, 0, PM_REMOVE);
        printf("Window/timer_noremove_order\tseen=%d first=%s second=%s killed=%d\n", !!seen,
               first.message == WM_TIMER ? "timer" : first.message == FOCUS_APP ? "app" : first.message ? "other" : "none",
               second.message == WM_TIMER ? "timer" : second.message == FOCUS_APP ? "app" : second.message ? "other" : "none",
               KillTimer(focus_a, 16));
        focus_drain();
    }

    /* 只要投递的（PM_QS_POSTMESSAGE）取得到计时器；只要输入的（PM_QS_INPUT）取不到 */
    SetTimer(focus_a, 14, 20, NULL);
    Sleep(60);
    {
        BOOL input = PeekMessageW(&m, focus_a, 0, 0, PM_NOREMOVE | PM_QS_INPUT);
        BOOL posted = PeekMessageW(&m, focus_a, 0, 0, PM_REMOVE | PM_QS_POSTMESSAGE) && m.message == WM_TIMER;
        printf("Window/timer_kinds\tinput=%d posted=%d killed=%d\n", !!input, !!posted, KillTimer(focus_a, 14));
    }

    /* GetMessage 一直等，计时器到点叫得醒它（1.5 秒还没醒，另一条线程投一条让它醒，不卡死） */
    focus_drain();
    SetTimer(focus_a, 12, 30, NULL);
    CloseHandle(CreateThread(NULL, 0, focus_safety, NULL, 0, NULL));
    start = GetTickCount();
    ok = GetMessageW(&m, focus_a, 0, 0) > 0;
    printf("Window/timer_get_wakes\tgot_timer=%d quick=%d\n", ok && m.message == WM_TIMER && m.wParam == 12,
           GetTickCount() - start < 1000);
    KillTimer(focus_a, 12);
    Sleep(1600);
    focus_drain();

    PostThreadMessageW(focus_c_thread, WM_QUIT, 0, 0);
    WaitForSingleObject(thread, 2000);
    CloseHandle(thread);
    CloseHandle(ready);
}
