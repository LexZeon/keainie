/* SPDX-License-Identifier: MIT
 * 两条线程之间的细处（里程碑 M9）：头一个窗口调用就投给自己；一批窗口里头一个没了；线程没了、子窗口留下的那块；
 * 别的线程摆、显示、改样式时窗口过程调 ReplyMessage；SendMessageTimeout 等的时候对面没了、时间给 0；什么时候算没响应。
 * 文档「PostMessageW」「DeferWindowPos」「ExitThread」「ReplyMessage」「SendMessageTimeoutW」「IsHungAppWindow」。
 * window.c 在 probe_owner() 以后调 probe_threads()。 */
#define XT_SLOW (WM_APP + 0x391)  /* 忙 wp 毫秒，答 6 */
#define XT_EXIT (WM_APP + 0x392)  /* 结束自己的线程 */
#define XT_DROP (WM_APP + 0x393)  /* 忙 500 毫秒，毁掉 xt_drop 里的，再忙 wp 毫秒 */
#define XT_COUNT (WM_APP + 0x394) /* wp 不是 0 的记一笔，答 6 */
#define XT_WAIT (WM_APP + 0x395)  /* MsgWait 只等 lp 说的，wp 毫秒 */

typedef struct { char text[900]; } XT_LINE;
typedef struct { HWND w[2]; HANDLE ready, thread; DWORD id; } XT_FAR;

static XT_FAR xt_far;
static XT_LINE xt_line;
static HWND xt_main, xt_child, xt_drop[2];
static HANDLE xt_busy, xt_done;
static volatile LONG xt_on, xt_holding, xt_count;
static UINT xt_reply_at, xt_edit; /* 在哪条消息里调 ReplyMessage；1 答以前改 lParam 指着的，2 答以后改，3 不答、结束线程 */
static DWORD xt_hold;

static void xt_note(XT_LINE *line, const char *format, ...)
{
    size_t n = strlen(line->text);
    va_list args;
    va_start(args, format);
    if (n < sizeof(line->text)) vsnprintf(line->text + n, sizeof(line->text) - n, format, args);
    va_end(args);
}

static void xt_print(const char *name)
{
    printf("Window/thr_%s\t%s\n", name, xt_line.text);
    xt_line.text[0] = 0;
}

static void xt_change(UINT m, LPARAM lp)
{
    if (m == WM_WINDOWPOSCHANGING) ((WINDOWPOS *)lp)->x = 77;
    if (m == WM_STYLECHANGING) ((STYLESTRUCT *)lp)->styleNew |= WS_DISABLED;
}

static LRESULT CALLBACK xt_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    static const UINT kept[] = {WM_MOVE, WM_SIZE, WM_SHOWWINDOW, WM_WINDOWPOSCHANGING, WM_WINDOWPOSCHANGED, WM_STYLECHANGING,
        WM_STYLECHANGED, WM_NCCALCSIZE};
    int first;
    unsigned i;
    switch (m) {
    case XT_SLOW: Sleep((DWORD)wp); return 6;
    case XT_EXIT: ExitThread(9);
    case XT_COUNT: if (wp) InterlockedIncrement(&xt_count); return 6;
    case XT_WAIT: MsgWaitForMultipleObjects(0, NULL, FALSE, (DWORD)wp, (DWORD)lp); return 0;
    case XT_DROP:
        SetEvent(xt_busy);
        Sleep(500);
        for (i = 0; i < 2; i++) if (xt_drop[i]) DestroyWindow(xt_drop[i]);
        Sleep((DWORD)wp);
        return 7;
    }
    if (xt_on && w == xt_main && (m == WM_NCPAINT || m == WM_ERASEBKGND || m == WM_PAINT)) xt_note(&xt_line, " %x", m);
    for (i = 0; xt_on && w == xt_far.w[0] && i < sizeof(kept) / sizeof(kept[0]); i++) {
        if (kept[i] != m) continue;
        xt_note(&xt_line, " %x/%lx", m, InSendMessageEx(NULL));
        if (m != xt_reply_at) continue;
        if (xt_edit == 3) ExitThread(9);
        if (xt_edit == 1) xt_change(m, lp);
        xt_reply_at = 0;
        xt_holding = 1;
        first = ReplyMessage(7);
        xt_note(&xt_line, "{%d,%lx,%d", first, InSendMessageEx(NULL), ReplyMessage(8));
        if (xt_edit == 2) xt_change(m, lp);
        Sleep(xt_hold);
        xt_note(&xt_line, "}");
        xt_holding = 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static HWND xt_window(DWORD style, int x, int y, int cx, int cy, HWND parent)
{
    return CreateWindowExW(0, L"probe threads", L"", style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
}

static DWORD WINAPI xt_loops(void *arg)
{
    XT_FAR *f = arg;
    MSG m;
    int i;
    for (i = 0; i < 2; i++) f->w[i] = xt_window(WS_POPUP | (i ? 0 : WS_BORDER), 10 + 50 * i, 20, 120, 90, NULL);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    SetEvent(f->ready);
    while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
    for (i = 0; i < 2; i++) if (IsWindow(f->w[i])) DestroyWindow(f->w[i]);
    return 0;
}

static void xt_start(XT_FAR *f)
{
    f->ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    f->thread = CreateThread(NULL, 0, xt_loops, f, 0, &f->id);
    WaitForSingleObject(f->ready, 5000);
}

static void xt_stop(XT_FAR *f)
{
    PostThreadMessageW(f->id, WM_QUIT, 0, 0);
    if (WaitForSingleObject(f->thread, 12000)) xt_note(&xt_line, " stuck");
    CloseHandle(f->thread);
    CloseHandle(f->ready);
}

static void xt_pump(DWORD ms)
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

/* ---- 头一个窗口调用 ---- */

static DWORD WINAPI xt_first(void *which)
{
    MSG m;
    BOOL r = FALSE;
    DWORD e;
    memset(&m, 0, sizeof(m));
    SetLastError(0xBEEF);
    if (which == (void *)0) r = PostMessageW(NULL, WM_APP + 5, 6, 7);
    if (which == (void *)1) r = PostThreadMessageW(GetCurrentThreadId(), WM_APP + 6, 8, 9);
    if (which == (void *)2) PostQuitMessage(3);
    e = GetLastError();
    xt_note(&xt_line, "r=%d error=%lx", r, e);
    r = PeekMessageW(&m, NULL, 0, 0, PM_REMOVE);
    xt_note(&xt_line, " peek=%d %x,%d,%d", r, r ? m.message : 0, r ? (int)m.wParam : 0, r ? (int)m.lParam : 0);
    return 0;
}

static void xt_first_call(const char *name, int which)
{
    HANDLE t = CreateThread(NULL, 0, xt_first, (void *)(INT_PTR)which, 0, NULL);
    if (WaitForSingleObject(t, 5000)) xt_note(&xt_line, " stuck");
    CloseHandle(t);
    xt_print(name);
}

/* ---- 一批窗口 ---- */

/* 对面正忙，先毁掉这一批里的一个（或者两个），才来得及取消息 */
static void xt_batch(const char *name, int both)
{
    const UINT still = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    DWORD began, error, took;
    HDWP d;
    RECT r = {0};
    BOOL ok;
    xt_start(&xt_far);
    xt_drop[0] = xt_far.w[0];
    xt_drop[1] = both ? xt_far.w[1] : NULL;
    PostMessageW(xt_far.w[0], XT_DROP, both ? 500 : 0, 0);
    WaitForSingleObject(xt_busy, 5000);
    d = BeginDeferWindowPos(2);
    d = DeferWindowPos(d, xt_far.w[0], NULL, 60, 70, 0, 0, still);
    d = DeferWindowPos(d, xt_far.w[1], NULL, 170, 180, 0, 0, still);
    began = GetTickCount();
    SetLastError(0xBEEF);
    ok = EndDeferWindowPos(d);
    error = GetLastError();
    took = GetTickCount() - began;
    GetWindowRect(xt_far.w[1], &r);
    xt_note(&xt_line, "end=%d error=%lx early=%d first=%d second=%d:%ld,%ld", ok, error, took < 750, IsWindow(xt_far.w[0]),
            IsWindow(xt_far.w[1]), r.left, r.top);
    xt_stop(&xt_far);
    xt_print(name);
}

/* ---- 线程没了，它的子窗口 ---- */

/* 在主窗口里建一个子窗口，看得见的涂黑，不收就回去 */
static DWORD WINAPI xt_leaves(void *style)
{
    RECT r;
    HDC dc;
    xt_child = xt_window((DWORD)(ULONG_PTR)style, 10, 20, 160, 120, xt_main);
    if ((DWORD)(ULONG_PTR)style & WS_VISIBLE) {
        dc = GetDC(xt_child);
        GetClientRect(xt_child, &r);
        FillRect(dc, &r, GetStockObject(BLACK_BRUSH));
        ReleaseDC(xt_child, dc);
        GdiFlush();
    }
    SetEvent(xt_busy);
    WaitForSingleObject(xt_done, 5000);
    return 0;
}

static COLORREF xt_pixel(int x, int y)
{
    HDC dc = GetDC(xt_main);
    COLORREF c = GetPixel(dc, x, y);
    ReleaseDC(xt_main, dc);
    return c;
}

static void xt_child_left(const char *name, DWORD style)
{
    HANDLE t;
    RECT r = {0};
    BOOL update;
    xt_main = xt_window(WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, 10, 10, 200, 180, NULL);
    xt_pump(50);
    t = CreateThread(NULL, 0, xt_leaves, (void *)(ULONG_PTR)style, 0, NULL);
    while (WaitForSingleObject(xt_busy, 0) == WAIT_TIMEOUT) xt_pump(5);
    xt_pump(50);
    xt_on = 1;
    SetEvent(xt_done);
    xt_note(&xt_line, "waited=%lu", WaitForSingleObject(t, 1000));
    update = GetUpdateRect(xt_main, &r, FALSE);
    xt_note(&xt_line, " update=%d:%ld,%ld,%ld,%ld window=%d", update, r.left, r.top, r.right, r.bottom, IsWindow(xt_child));
    xt_pump(50);
    xt_on = 0;
    xt_note(&xt_line, " after=%lx", xt_pixel(50, 50));
    CloseHandle(t);
    DestroyWindow(xt_main);
    xt_print(name);
}

/* ---- ReplyMessage ---- */

/* 请对面的窗口做一件事，它在 `at` 那条消息里先答；early：对面还没从那条消息回来，这边就接着走了 */
static void xt_reply(const char *name, int what, UINT at, UINT edit)
{
    HWND w = xt_far.w[0];
    LONG_PTR r = 0, old = GetWindowLongW(w, GWL_STYLE);
    LONG early;
    DWORD error;
    RECT box, inside;
    xt_reply_at = at;
    xt_edit = edit;
    xt_hold = 150;
    xt_holding = 0;
    xt_on = 1;
    SetLastError(0xBEEF);
    switch (what) {
    case 0: r = SetWindowPos(w, NULL, 40, 50, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); break;
    case 1: r = SetWindowPos(w, NULL, 10, 20, 130, 110, SWP_NOZORDER | SWP_NOACTIVATE); break;
    case 5: r = SetWindowPos(w, NULL, 10, 20, 150, 140, SWP_NOZORDER | SWP_NOACTIVATE); break;
    case 2: r = ShowWindow(w, SW_SHOWNA); break;
    case 3: r = ShowWindow(w, SW_HIDE); break;
    case 4: r = SetWindowLongW(w, GWL_STYLE, (LONG)old ^ WS_CLIPCHILDREN) == old; break;
    }
    error = GetLastError();
    early = xt_holding;
    Sleep(250);
    xt_on = 0;
    xt_reply_at = 0;
    GetWindowRect(w, &box);
    GetClientRect(w, &inside);
    xt_note(&xt_line, " answer=%d error=%lx early=%ld at=%ld,%ld client=%ld,%ld visible=%d style=%lx", (int)r, error, early,
            box.left, box.top, inside.right, inside.bottom, IsWindowVisible(w), GetWindowLongW(w, GWL_STYLE) ^ old);
    xt_print(name);
}

/* 窗口过程做到一半结束自己的线程：发的人看到什么；线程没了以后它的队列也没了，投不进去 */
static void xt_exits(const char *name, UINT at)
{
    LRESULT r;
    DWORD error;
    BOOL posted;
    xt_start(&xt_far);
    xt_edit = 3;
    xt_reply_at = at;
    xt_on = 1;
    SetLastError(0xBEEF);
    if (at) r = SetWindowPos(xt_far.w[0], NULL, 40, 50, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    else r = SendMessageW(xt_far.w[0], XT_EXIT, 0, 0);
    error = GetLastError();
    xt_on = 0;
    WaitForSingleObject(xt_far.thread, 5000);
    xt_note(&xt_line, " answer=%d error=%lx window=%d", (int)r, error, IsWindow(xt_far.w[0]));
    SetLastError(0xBEEF);
    posted = PostThreadMessageW(xt_far.id, XT_COUNT, 0, 0);
    xt_note(&xt_line, " posted=%d error=%lx", posted, GetLastError());
    xt_stop(&xt_far);
    xt_print(name);
}

static void xt_replies(void)
{
    /* 前面收掉的窗口留给这条线程的都做完，不然错误码会被清成 0 */
    xt_pump(100);
    xt_start(&xt_far);
    xt_reply("reply_moving", 0, WM_WINDOWPOSCHANGING, 0);
    xt_reply("reply_nested", 1, WM_MOVE, 0);
    xt_reply("reply_moved", 0, WM_WINDOWPOSCHANGED, 0);
    xt_reply("reply_calc", 5, WM_NCCALCSIZE, 0);
    xt_reply("reply_move_edited", 0, WM_WINDOWPOSCHANGING, 1);
    xt_reply("reply_move_edits", 0, WM_WINDOWPOSCHANGING, 2);
    xt_reply("reply_show", 2, WM_SHOWWINDOW, 0);
    xt_reply("reply_hide", 3, WM_SHOWWINDOW, 0);
    xt_reply("reply_styling", 4, WM_STYLECHANGING, 0);
    xt_reply("reply_styled", 4, WM_STYLECHANGED, 0);
    xt_reply("reply_style_edited", 4, WM_STYLECHANGING, 1);
    xt_reply("reply_style_edits", 4, WM_STYLECHANGING, 2);
    xt_stop(&xt_far);
    xt_line.text[0] = 0;
    xt_exits("exit_sent", 0);
    xt_exits("exit_moving", WM_WINDOWPOSCHANGING);
    xt_exits("exit_moved", WM_WINDOWPOSCHANGED);
    xt_edit = 0;
}

/* ---- SendMessageTimeout 等的时候 ---- */

/* 时间照半秒四舍五入 */
static void xt_timed(XT_LINE *line, HWND w, UINT m, WPARAM wp, UINT flags, UINT ms)
{
    DWORD_PTR out = 0x99;
    DWORD began = GetTickCount(), error, took;
    LRESULT r;
    SetLastError(0xBEEF);
    r = SendMessageTimeoutW(w, m, wp, 0, flags, ms, &out);
    error = GetLastError();
    took = (GetTickCount() - began + 250) / 500 * 500;
    xt_note(line, " r=%d error=%lx out=%llx ms=%lu", (int)r, error, (unsigned long long)out, took);
}

static void xt_lost(const char *name, int how, UINT flags, UINT ms)
{
    xt_start(&xt_far);
    if (how == 1) { /* 排在前面的把线程结束了 */
        SendNotifyMessageW(xt_far.w[0], XT_SLOW, 400, 0);
        SendNotifyMessageW(xt_far.w[0], XT_EXIT, 0, 0);
    }
    if (how == 2) { /* 还没做到这一条，窗口先没了，线程还在忙 */
        xt_drop[0] = xt_far.w[0];
        xt_drop[1] = NULL;
        PostMessageW(xt_far.w[1], XT_DROP, 300, 0);
        WaitForSingleObject(xt_busy, 5000);
    }
    if (how == 3) SendNotifyMessageW(xt_far.w[1], XT_SLOW, 500, 0);
    if (how == 2 || how == 3) Sleep(20);
    xt_timed(&xt_line, xt_far.w[0], how == 0 ? XT_EXIT : XT_COUNT, 0, flags, ms);
    xt_note(&xt_line, " window=%d", IsWindow(xt_far.w[0]));
    xt_stop(&xt_far);
    xt_print(name);
}

/* 等的时候每 100 毫秒来一条别的线程发来的，来 10 条 */
static DWORD WINAPI xt_keeps_coming(void *unused)
{
    int i;
    (void)unused;
    for (i = 0; i < 10; i++) {
        Sleep(100);
        SendMessageW(xt_main, XT_COUNT, 0, 0);
    }
    return 0;
}

static void xt_waiting(void)
{
    HANDLE t;
    xt_lost("timeout_exit", 0, SMTO_NORMAL, 3000);
    xt_lost("timeout_exit_error", 0, 0x20 /* SMTO_ERRORONEXIT */, 3000);
    xt_lost("timeout_exit_before", 1, SMTO_NORMAL, 3000);
    xt_lost("timeout_exit_before_error", 1, 0x20, 3000);
    xt_lost("timeout_gone", 2, SMTO_NORMAL, 3000);
    xt_lost("timeout_gone_error", 2, 0x20, 3000);
    xt_lost("timeout_zero", 3, SMTO_NORMAL, 0);
    xt_lost("timeout_zero_abort", 3, SMTO_ABORTIFHUNG, 0);
    xt_main = xt_window(WS_POPUP, 0, 0, 50, 50, NULL);
    xt_pump(20);
    xt_start(&xt_far);
    t = CreateThread(NULL, 0, xt_keeps_coming, NULL, 0, NULL);
    xt_timed(&xt_line, xt_far.w[0], XT_SLOW, 2000, SMTO_NORMAL, 500);
    while (WaitForSingleObject(t, 0) == WAIT_TIMEOUT) xt_pump(5);
    CloseHandle(t);
    xt_stop(&xt_far);
    DestroyWindow(xt_main);
    xt_print("timeout_while_busy");
}

/* ---- 没响应 ---- */

/* 一起问：`busy` 是对面先忙多久（0 是一直闲着；负的是在 MsgWait 里只等这一种），`before` 毫秒以后发 */
typedef struct {
    const char *name;
    int busy;
    DWORD before;
    UINT m;
    WPARAM wp;
    UINT flags, ms;
    XT_FAR f;
    XT_LINE line;
    HANDLE thread;
} XT_HUNG;

static DWORD WINAPI xt_hung_one(void *arg)
{
    XT_HUNG *q = arg;
    if (q->busy) PostMessageW(q->f.w[0], q->busy < 0 ? XT_WAIT : XT_SLOW, q->busy < 0 ? 7000 : q->busy, q->busy < 0 ? -q->busy : 0);
    Sleep(q->before);
    xt_note(&q->line, "hung=%d", IsHungAppWindow(q->f.w[0]));
    xt_timed(&q->line, q->f.w[0], q->m, q->wp, q->flags, q->ms);
    Sleep(100); /* 答完了的回去接着等 */
    xt_note(&q->line, " hung=%d", IsHungAppWindow(q->f.w[0]));
    return 0;
}

static XT_HUNG xt_quiet[] = {
    {.name = "hung_abort", .busy = 7000, .before = 6000, .m = XT_COUNT, .wp = 1, .flags = SMTO_ABORTIFHUNG, .ms = 2000},
    {.name = "hung_keep", .busy = 7000, .before = 5500, .m = XT_COUNT, .wp = 1, .flags = SMTO_NOTIMEOUTIFNOTHUNG, .ms = 500},
    {.name = "hung_soon_keep", .busy = 7000, .before = 2000, .m = XT_COUNT, .wp = 1, .flags = SMTO_NOTIMEOUTIFNOTHUNG, .ms = 900},
    {.name = "hung_soon_abort", .busy = 7000, .before = 2000, .m = XT_COUNT, .wp = 1, .flags = SMTO_ABORTIFHUNG, .ms = 4500},
    {.name = "hung_answering_keep", .busy = 0, .before = 0, .m = XT_SLOW, .wp = 7000, .flags = SMTO_NOTIMEOUTIFNOTHUNG, .ms = 800},
    {.name = "hung_answering_abort", .busy = 0, .before = 0, .m = XT_SLOW, .wp = 6000, .flags = SMTO_ABORTIFHUNG, .ms = 9000},
    {.name = "hung_waiting_posted", .busy = -QS_POSTMESSAGE, .before = 6000, .m = XT_COUNT, .wp = 1, .flags = SMTO_ABORTIFHUNG, .ms = 2000},
    {.name = "hung_waiting_keys", .busy = -QS_KEY, .before = 6000, .m = XT_COUNT, .wp = 1, .flags = SMTO_ABORTIFHUNG, .ms = 500},
    {.name = "hung_idle", .busy = 0, .before = 6000, .m = XT_COUNT, .wp = 1, .flags = SMTO_ABORTIFHUNG, .ms = 2000},
    {.name = "hung_abort_zero", .busy = 7000, .before = 6000, .m = XT_COUNT, .wp = 1, .flags = SMTO_ABORTIFHUNG, .ms = 0},
};
#define XT_QUIET (sizeof(xt_quiet) / sizeof(xt_quiet[0]))

/* 要等好几秒，和别的题一起跑 */
static void xt_hung_begin(void)
{
    unsigned i;
    xt_count = 0;
    for (i = 0; i < XT_QUIET; i++) xt_start(&xt_quiet[i].f);
    for (i = 0; i < XT_QUIET; i++) xt_quiet[i].thread = CreateThread(NULL, 0, xt_hung_one, &xt_quiet[i], 0, NULL);
}

static void xt_hung_end(void)
{
    unsigned i;
    for (i = 0; i < XT_QUIET; i++) {
        while (WaitForSingleObject(xt_quiet[i].thread, 0) == WAIT_TIMEOUT) xt_pump(20);
        CloseHandle(xt_quiet[i].thread);
    }
    for (i = 0; i < XT_QUIET; i++) xt_stop(&xt_quiet[i].f);
    for (i = 0; i < XT_QUIET; i++) {
        xt_note(&xt_line, "%s", xt_quiet[i].line.text);
        xt_print(xt_quiet[i].name);
    }
    xt_note(&xt_line, "%ld", xt_count);
    xt_print("hung_delivered");
}

static void probe_threads(void)
{
    WNDCLASSW c = {0};
    c.lpfnWndProc = xt_proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"probe threads";
    c.hbrBackground = (HBRUSH)GetStockObject(WHITE_BRUSH);
    RegisterClassW(&c);
    xt_busy = CreateEventW(NULL, FALSE, FALSE, NULL);
    xt_done = CreateEventW(NULL, FALSE, FALSE, NULL);
    xt_first_call("first_post", 0);
    xt_first_call("first_post_thread", 1);
    xt_first_call("first_quit", 2);
    xt_batch("batch_first_gone", 0);
    xt_batch("batch_all_gone", 1);
    xt_child_left("child_left", WS_CHILD | WS_VISIBLE);
    xt_child_left("child_left_hidden", WS_CHILD);
    xt_hung_begin();
    xt_replies();
    xt_waiting();
    xt_hung_end();
    UnregisterClassW(L"probe threads", NULL);
    CloseHandle(xt_busy);
    CloseHandle(xt_done);
}
