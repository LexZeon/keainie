/* SPDX-License-Identifier: MIT
 * 两条线程之间的细处（里程碑 M9）：头一个窗口调用就投给自己；一批窗口里头一个没了；线程没了、子窗口留下的那块；
 * 前台窗口没了换给谁；别的线程摆、显示、改样式时窗口过程调 ReplyMessage；SendMessageTimeout 等的时候对面没了、时间给 0；什么时候算没响应。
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

/* ---- 哪一条是最后一条，线程没了答什么 ---- */

enum { XL_BOX, XL_BOX2, XL_DAD, XL_DARK, XL_KID, XL_DARK_SEEN, XL_DARK_HIDDEN, XL_FRAME, XL_FRAME_SEEN, XL_TOPMOST, XL_COUNT };
enum { XL_PARENT, XL_UNPARENT, XL_TO_DARK, XL_FIRST, XL_FIRST_HIDE, XL_LIGHT, XL_HIDE, XL_SHOW, XL_TOP, XL_AGAIN, XL_NOT_TOPMOST, XL_BATCH,
    XL_BATCH_MOVES, XL_STILL, XL_MOVES, XL_STYLE, XL_POS };

typedef struct {
    const char *name;
    int what, who; /* 做什么；在哪个窗口收到的 */
    UINT at;       /* 哪条消息的第几条里先答（或者结束线程）；0 是还没轮到做就结束了 */
    int nth;
    int seen;      /* XL_BOX 一开始就看得见 */
    int back;      /* 回来了、对面还没从那条消息回来，接着做什么 */
} XL_CASE;

/* 反着再来一次；反着再来一次，对面在那条消息里照样做别人发来的；把看不见的父窗口显示出来，对面也一样 */
enum { XL_BACK = 1, XL_BACK_IN, XL_LIT_IN };

static HWND xl_w[XL_COUNT];
static HANDLE xl_ready, xl_back;
static int xl_nth, xl_seen, xl_exits, xl_waited, xl_serves, xl_shows, xl_places;
static UINT xl_at;
static HWND xl_who;

static LRESULT CALLBACK xl_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == XT_SLOW) { Sleep((DWORD)wp); return 6; }
    if (m == XT_EXIT) ExitThread(9);
    if (w == xl_who) xl_shows += m == WM_SHOWWINDOW, xl_places += m == WM_WINDOWPOSCHANGING;
    if (xl_at && w == xl_who && m == xl_at && --xl_nth == 0) {
        if (xl_exits) ExitThread(9);
        ReplyMessage(7);
        if (xl_serves) {
            DWORD r;
            MSG in;
            while ((r = MsgWaitForMultipleObjects(1, &xl_back, FALSE, 500, QS_SENDMESSAGE)) == WAIT_OBJECT_0 + 1)
                PeekMessageW(&in, NULL, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            xl_waited = r == WAIT_OBJECT_0;
        } else {
            xl_waited = WaitForSingleObject(xl_back, 500) == WAIT_OBJECT_0;
        }
    }
    return DefWindowProcW(w, m, wp, lp);
}

static DWORD WINAPI xl_loops(void *unused)
{
    MSG m;
    (void)unused;
    xl_w[XL_BOX] = xt_window(WS_POPUP | (xl_seen ? WS_VISIBLE : 0), 10, 20, 120, 90, NULL);
    xl_w[XL_BOX2] = xt_window(WS_POPUP, 60, 20, 120, 90, NULL);
    xl_w[XL_DAD] = xt_window(WS_POPUP | WS_VISIBLE, 200, 200, 200, 150, NULL);
    xl_w[XL_DARK] = xt_window(WS_POPUP, 200, 200, 200, 150, NULL);
    xl_w[XL_KID] = xt_window(WS_CHILD | WS_VISIBLE, 5, 5, 60, 50, xl_w[XL_DAD]);
    xl_w[XL_DARK_SEEN] = xt_window(WS_CHILD | WS_VISIBLE, 5, 5, 60, 50, xl_w[XL_DARK]);
    xl_w[XL_DARK_HIDDEN] = xt_window(WS_CHILD, 5, 5, 60, 50, xl_w[XL_DARK]);
    xl_w[XL_FRAME] = xt_window(WS_OVERLAPPEDWINDOW, 300, 20, 200, 150, NULL);
    xl_w[XL_FRAME_SEEN] = xt_window(WS_OVERLAPPEDWINDOW, 300, 200, 200, 150, NULL);
    SetWindowPos(xl_w[XL_FRAME_SEEN], NULL, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    xl_w[XL_TOPMOST] = CreateWindowExW(WS_EX_TOPMOST, L"probe threads", L"", WS_POPUP, 10, 20, 120, 90, NULL, NULL, GetModuleHandleW(NULL), NULL);
    for (unsigned i = 0; i < XL_COUNT; i++) SetWindowLongPtrW(xl_w[i], GWLP_WNDPROC, (LONG_PTR)xl_proc);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    SetEvent(xl_ready);
    while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
    return 0;
}

static LONG_PTR xl_do(int what)
{
    const UINT stay = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE, still = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    HWND *w = xl_w;
    HDWP d;
    switch (what) {
    case XL_PARENT: return (LONG_PTR)SetParent(w[XL_BOX], w[XL_DAD]);
    case XL_UNPARENT: return (LONG_PTR)SetParent(w[XL_KID], NULL);
    case XL_TO_DARK: return (LONG_PTR)SetParent(w[XL_KID], w[XL_DARK]);
    case XL_FIRST: return ShowWindow(w[XL_FRAME], SW_SHOWNA);
    case XL_FIRST_HIDE: return ShowWindow(w[XL_FRAME_SEEN], SW_HIDE);
    case XL_LIGHT: return ShowWindow(w[XL_DARK_HIDDEN], SW_SHOW);
    case XL_HIDE: return ShowWindow(w[xl_seen ? XL_BOX : XL_DARK_SEEN], SW_HIDE);
    case XL_SHOW: return ShowWindow(w[XL_BOX], SW_SHOWNA);
    case XL_TOP: return SetWindowPos(w[XL_TOPMOST], HWND_TOP, 0, 0, 0, 0, stay);
    case XL_AGAIN: return SetWindowPos(w[XL_TOPMOST], HWND_TOPMOST, 0, 0, 0, 0, stay);
    case XL_NOT_TOPMOST: return SetWindowPos(w[XL_BOX], HWND_NOTOPMOST, 0, 0, 0, 0, stay);
    case XL_STILL: return MoveWindow(w[XL_FRAME], 300, 20, 200, 150, TRUE);
    case XL_MOVES: return MoveWindow(w[XL_FRAME], 310, 20, 220, 150, TRUE);
    case XL_STYLE: return SetWindowLongW(w[XL_BOX], GWL_STYLE, GetWindowLongW(w[XL_BOX], GWL_STYLE) ^ WS_CLIPCHILDREN);
    case XL_POS: return SetWindowPos(w[XL_BOX], NULL, 40, 50, 0, 0, still);
    }
    d = BeginDeferWindowPos(2);
    d = DeferWindowPos(d, w[XL_BOX], NULL, what == XL_BATCH_MOVES ? 30 : 10, 20, 0, 0, still);
    d = DeferWindowPos(d, w[XL_BOX2], NULL, 60, 20, 0, 0, still);
    SetLastError(0xBEEF);
    return EndDeferWindowPos(d);
}

static const char *xl_name(LONG_PTR r)
{
    static char text[30];
    if (r && (HWND)r == GetDesktopWindow()) return "desktop";
    if (r && (HWND)r == xl_w[XL_DAD]) return "dad";
    snprintf(text, sizeof(text), "%llx", (unsigned long long)r);
    return text;
}

static int xl_shown(void) { return (GetWindowLongW(xl_who, GWL_STYLE) & WS_VISIBLE) != 0; }

/* 发的人回来了，对面还在那条消息里：这时的样式；接着再做一样，答什么、样式；对面回来以后的样式；它一共收到几条 WM_SHOWWINDOW、
 * WM_WINDOWPOSCHANGING */
static void xl_go_on(const XL_CASE *c)
{
    LONG_PTR r;
    xt_note(&xt_line, "seen=%d ", xl_shown());
    r = c->back == XL_LIT_IN ? ShowWindow(xl_w[XL_DARK], SW_SHOWNA) : ShowWindow(xl_who, c->what == XL_HIDE ? SW_SHOW : SW_HIDE);
    xt_note(&xt_line, "then=%s seen=%d ", xl_name(r), xl_shown());
    SetEvent(xl_back);
    SendMessageW(xl_w[XL_BOX2], WM_NULL, 0, 0);
    xt_note(&xt_line, "end=%d shows=%d places=%d ", xl_shown(), xl_shows, xl_places);
}

/* `exits`：不是先答，是结束自己的线程。left：对面还没从那条消息回来，发的人就走了 */
static void xl_ask(const XL_CASE *c, int exits)
{
    HANDLE t;
    DWORD id, error;
    LONG_PTR r;
    xl_seen = c->seen;
    xl_at = 0;
    t = CreateThread(NULL, 0, xl_loops, NULL, 0, &id);
    WaitForSingleObject(xl_ready, 5000);
    Sleep(20);
    ResetEvent(xl_back);
    xl_waited = -1;
    xl_exits = exits;
    xl_who = xl_w[c->who];
    xl_serves = c->back >= XL_BACK_IN;
    xl_shows = xl_places = 0;
    xl_nth = c->nth;
    xl_at = c->at;
    if (!c->at) {
        SendNotifyMessageW(xl_w[XL_BOX2], XT_SLOW, 200, 0);
        SendNotifyMessageW(xl_w[XL_BOX2], XT_EXIT, 0, 0);
    }
    SetLastError(0xBEEF);
    r = xl_do(c->what);
    error = GetLastError();
    if (c->back) xl_go_on(c);
    SetEvent(xl_back);
    if (!exits) PostThreadMessageW(id, WM_QUIT, 0, 0);
    if (WaitForSingleObject(t, 5000)) xt_note(&xt_line, " stuck");
    CloseHandle(t);
    xt_note(&xt_line, "answer=%s error=%lx", xl_name(r), error);
    if (!exits) xt_note(&xt_line, " left=%d", xl_waited);
    xt_print(c->name);
}

static void xt_last_ones(void)
{
    static const XL_CASE replies[] = {
        {"last_parent_asked", XL_PARENT, XL_BOX, WM_WINDOWPOSCHANGING, 1, 0},
        {"last_parent", XL_PARENT, XL_BOX, WM_WINDOWPOSCHANGED, 1, 0},
        {"last_parent_hid", XL_PARENT, XL_BOX, WM_WINDOWPOSCHANGED, 1, 1},
        {"last_parent_put", XL_PARENT, XL_BOX, WM_WINDOWPOSCHANGED, 2, 1},
        {"last_parent_shown", XL_PARENT, XL_BOX, WM_WINDOWPOSCHANGED, 3, 1},
        {"last_unparent", XL_UNPARENT, XL_KID, WM_WINDOWPOSCHANGED, 3, 0},
        {"last_parent_dark", XL_TO_DARK, XL_KID, WM_SHOWWINDOW, 2, 0},
        {"last_first_placed", XL_FIRST, XL_FRAME, WM_WINDOWPOSCHANGED, 1, 0},
        {"last_first_size", XL_FIRST, XL_FRAME, WM_SIZE, 1, 0},
        {"last_first_move", XL_FIRST, XL_FRAME, WM_MOVE, 1, 0},
        {"last_first_hide", XL_FIRST_HIDE, XL_FRAME_SEEN, WM_WINDOWPOSCHANGED, 1, 0},
        {"last_first_hide_move", XL_FIRST_HIDE, XL_FRAME_SEEN, WM_MOVE, 1, 0},
        {"last_dark_show", XL_LIGHT, XL_DARK_HIDDEN, WM_SHOWWINDOW, 1, 0},
        {"last_dark_hide", XL_HIDE, XL_DARK_SEEN, WM_SHOWWINDOW, 1, 0},
        {"last_hide", XL_HIDE, XL_BOX, WM_WINDOWPOSCHANGED, 1, 1},
        {"last_top_again", XL_TOP, XL_TOPMOST, WM_WINDOWPOSCHANGING, 1, 0},
        {"last_topmost_again", XL_AGAIN, XL_TOPMOST, WM_WINDOWPOSCHANGING, 1, 0},
        {"last_notopmost_again", XL_NOT_TOPMOST, XL_BOX, WM_WINDOWPOSCHANGING, 1, 0},
        {"last_batch_first", XL_BATCH, XL_BOX, WM_WINDOWPOSCHANGING, 1, 0},
        {"last_batch_second", XL_BATCH, XL_BOX2, WM_WINDOWPOSCHANGING, 1, 0},
        {"last_batch_moves", XL_BATCH_MOVES, XL_BOX2, WM_WINDOWPOSCHANGING, 1, 0},
        {"last_batch_moved", XL_BATCH_MOVES, XL_BOX, WM_WINDOWPOSCHANGED, 1, 0},
        {"last_still_asked", XL_STILL, XL_FRAME, WM_WINDOWPOSCHANGING, 1, 0},
        {"last_still_limits", XL_STILL, XL_FRAME, WM_GETMINMAXINFO, 1, 0},
        {"last_moves_limits", XL_MOVES, XL_FRAME, WM_GETMINMAXINFO, 1, 0},
        {"last_style", XL_STYLE, XL_BOX, WM_STYLECHANGED, 1, 0},
        {"last_dark_show_back", XL_LIGHT, XL_DARK_HIDDEN, WM_SHOWWINDOW, 1, 0, XL_BACK},
        {"last_dark_show_back_in", XL_LIGHT, XL_DARK_HIDDEN, WM_SHOWWINDOW, 1, 0, XL_BACK_IN},
        {"last_dark_show_lit", XL_LIGHT, XL_DARK_HIDDEN, WM_SHOWWINDOW, 1, 0, XL_LIT_IN},
        {"last_dark_hide_back", XL_HIDE, XL_DARK_SEEN, WM_SHOWWINDOW, 1, 0, XL_BACK},
        {"last_dark_hide_back_in", XL_HIDE, XL_DARK_SEEN, WM_SHOWWINDOW, 1, 0, XL_BACK_IN},
        {"last_parent_dark_back", XL_TO_DARK, XL_KID, WM_SHOWWINDOW, 2, 0, XL_BACK},
        {"last_parent_dark_back_in", XL_TO_DARK, XL_KID, WM_SHOWWINDOW, 2, 0, XL_BACK_IN},
    };
    static const XL_CASE ends[] = {
        {"ends_hide", XL_HIDE, XL_BOX, WM_SHOWWINDOW, 1, 1},
        {"ends_hidden", XL_HIDE, XL_BOX, WM_WINDOWPOSCHANGED, 1, 1},
        {"ends_hide_late", XL_HIDE, XL_BOX, 0, 0, 1},
        {"ends_dark_hide", XL_HIDE, XL_DARK_SEEN, WM_SHOWWINDOW, 1, 0},
        {"ends_show", XL_SHOW, XL_BOX, WM_SHOWWINDOW, 1, 0},
        {"ends_shown", XL_SHOW, XL_BOX, WM_WINDOWPOSCHANGED, 1, 0},
        {"ends_show_late", XL_SHOW, XL_BOX, 0, 0, 0},
        {"ends_styling", XL_STYLE, XL_BOX, WM_STYLECHANGING, 1, 0},
        {"ends_styled", XL_STYLE, XL_BOX, WM_STYLECHANGED, 1, 0},
        {"ends_style_late", XL_STYLE, XL_BOX, 0, 0, 0},
        {"ends_parent_asked", XL_PARENT, XL_BOX, WM_WINDOWPOSCHANGING, 1, 0},
        {"ends_parent", XL_PARENT, XL_BOX, WM_WINDOWPOSCHANGED, 1, 0},
        {"ends_parent_late", XL_PARENT, XL_BOX, 0, 0, 0},
        {"ends_parent_hiding", XL_PARENT, XL_BOX, WM_SHOWWINDOW, 1, 1},
        {"ends_parent_hid", XL_PARENT, XL_BOX, WM_WINDOWPOSCHANGED, 1, 1},
        {"ends_parent_put", XL_PARENT, XL_BOX, WM_WINDOWPOSCHANGED, 2, 1},
        {"ends_parent_showing", XL_PARENT, XL_BOX, WM_SHOWWINDOW, 2, 1},
        {"ends_parent_shown", XL_PARENT, XL_BOX, WM_WINDOWPOSCHANGED, 3, 1},
        {"ends_parent_shown_late", XL_PARENT, XL_BOX, 0, 0, 1},
        {"ends_unparent", XL_UNPARENT, XL_KID, WM_WINDOWPOSCHANGED, 2, 0},
        {"ends_pos_late", XL_POS, XL_BOX, 0, 0, 0},
        {"ends_batch", XL_BATCH_MOVES, XL_BOX2, WM_WINDOWPOSCHANGING, 1, 0},
    };
    unsigned i;
    xl_ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    xl_back = CreateEventW(NULL, TRUE, FALSE, NULL);
    xt_pump(100);
    for (i = 0; i < sizeof(replies) / sizeof(replies[0]); i++) xl_ask(&replies[i], 0);
    for (i = 0; i < sizeof(ends) / sizeof(ends[0]); i++) xl_ask(&ends[i], 1);
    CloseHandle(xl_ready);
    CloseHandle(xl_back);
}

/* ---- 线程没了，前台窗口是它的 ---- */

enum { XF_FREE, XF_OWNED, XF_OWNED_BELOW, XF_FREE_TWO, XF_DISABLED, XF_BEHIND, XF_HELD, XF_UP, XF_UP_TOP };

static HWND xf_main, xf_other, xf_pop;
static DWORD xf_gone;

static const char *xf_name(HWND w)
{
    return !w ? "0" : w == xf_main ? "main" : w == xf_other ? "other" : w == xf_pop ? "pop" : "?";
}

static LRESULT CALLBACK xf_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (xt_on && GetWindowThreadProcessId(w, NULL) != xf_gone) switch (m) {
    case WM_NCACTIVATE: case WM_ACTIVATE: case WM_SETFOCUS: case WM_KILLFOCUS:
        xt_note(&xt_line, " %s:%x(%x,%s)", xf_name(w), m, m == WM_SETFOCUS || m == WM_KILLFOCUS ? 0 : (unsigned)wp,
                m == WM_NCACTIVATE ? "" : xf_name(m == WM_ACTIVATE ? (HWND)lp : (HWND)wp));
        break;
    case WM_ACTIVATEAPP:
        xt_note(&xt_line, " %s:%x(%x,%s)", xf_name(w), m, (unsigned)wp, lp == (LPARAM)xf_gone ? "gone" : lp ? "?" : "0");
        break;
    case WM_KEYDOWN: xt_note(&xt_line, " %s:key", xf_name(w)); break;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static DWORD WINAPI xf_leaves(void *how)
{
    int h = (int)(INT_PTR)how;
    MSG m;
    xf_gone = GetCurrentThreadId();
    xf_pop = xt_window(WS_POPUP, 60, 60, 80, 70, h == XF_OWNED || h == XF_OWNED_BELOW ? xf_main : NULL);
    ShowWindow(xf_pop, h == XF_BEHIND ? SW_SHOWNA : SW_SHOW);
    if (h != XF_BEHIND) SetForegroundWindow(xf_pop);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    if (h == XF_HELD) SetCapture(xf_pop);
    SetEvent(xt_busy);
    WaitForSingleObject(xt_done, 5000);
    return 0;
}

/* main 和 other 哪个在上面 */
static const char *xf_upper(void)
{
    HWND w = GetTopWindow(NULL);
    while (w && w != xf_main && w != xf_other) w = GetWindow(w, GW_HWNDNEXT);
    return xf_name(w);
}

static void xf_ask(const char *name, int how)
{
    INPUT in[2] = {{0}};
    HANDLE t;
    xt_on = 0;
    xf_other = NULL;
    xf_main = xt_window(WS_POPUP, 10, 10, 200, 180, NULL);
    SetWindowLongPtrW(xf_main, GWLP_WNDPROC, (LONG_PTR)xf_proc);
    if (how == XF_OWNED_BELOW || how == XF_FREE_TWO || how == XF_DISABLED) {
        xf_other = xt_window(WS_POPUP, 40, 40, 200, 180, NULL);
        SetWindowLongPtrW(xf_other, GWLP_WNDPROC, (LONG_PTR)xf_proc);
    }
    if (how == XF_DISABLED && xf_other) ShowWindow(xf_other, SW_SHOW);
    ShowWindow(xf_main, SW_SHOW);
    if (how != XF_DISABLED && xf_other) ShowWindow(xf_other, SW_SHOW);
    SetForegroundWindow(xf_other && how != XF_DISABLED ? xf_other : xf_main);
    if (how == XF_DISABLED) EnableWindow(xf_main, FALSE);
    xt_pump(50);
    t = CreateThread(NULL, 0, xf_leaves, (void *)(INT_PTR)how, 0, NULL);
    while (WaitForSingleObject(xt_busy, 0) == WAIT_TIMEOUT) xt_pump(5);
    xt_pump(100);
    if (how == XF_UP || how == XF_UP_TOP) {
        /* 接班的在后台建、在后台就激活着，标题栏是没激活的样子；一种让 main 再盖住它 */
        xf_other = xt_window(WS_POPUP, 40, 40, 200, 180, NULL);
        SetWindowLongPtrW(xf_other, GWLP_WNDPROC, (LONG_PTR)xf_proc);
        xt_on = 1;
        ShowWindow(xf_other, SW_SHOW);
        xt_on = 0;
        xt_note(&xt_line, " | ");
        if (how == XF_UP) SetWindowPos(xf_main, HWND_TOP, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
        xt_pump(50);
        xt_note(&xt_line, "active=%s top=%s ", xf_name(GetActiveWindow()), xf_upper());
    }
    xt_note(&xt_line, "front=%s", xf_name(GetForegroundWindow()));
    xt_on = 1;
    SetEvent(xt_done);
    while (WaitForSingleObject(t, 0) == WAIT_TIMEOUT) xt_pump(5);
    xt_pump(150);
    xt_note(&xt_line, " | front=%s active=%s focus=%s |", xf_name(GetForegroundWindow()), xf_name(GetActiveWindow()), xf_name(GetFocus()));
    if (how == XF_UP || how == XF_UP_TOP) xt_note(&xt_line, " top=%s |", xf_upper());
    in[0].type = in[1].type = INPUT_KEYBOARD;
    in[0].ki.wVk = in[1].ki.wVk = VK_F13;
    in[1].ki.dwFlags = KEYEVENTF_KEYUP;
    SendInput(2, in, sizeof(INPUT));
    xt_pump(100);
    xt_on = 0;
    CloseHandle(t);
    DestroyWindow(xf_main);
    if (xf_other) DestroyWindow(xf_other);
    xt_pump(20);
    xt_print(name);
}

/* 两条线程各有窗口，前台在头一条的窗口上，第二条的比主线程的后激活过。两条一起收工（或者头一条收工的时候第二条正从上往下一个个销毁它的），
 * 收得有快有慢，错开的时候一回回不同：主线程的窗口还在，前台最后总要交到它手上，键盘按得到。答没交到的有几回 */
#ifndef XF_ROUNDS
#define XF_ROUNDS 8
#endif
enum { XF_MANY = 8 };

static HANDLE xf_go, xf_up;
static int xf_dying;
static volatile LONG xf_delay;

static void xf_spin(LONG us)
{
    LARGE_INTEGER f, from, now;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&from);
    do QueryPerformanceCounter(&now); while ((now.QuadPart - from.QuadPart) * 1000000 < us * f.QuadPart);
}

static DWORD WINAPI xf_second(void *unused)
{
    HWND w[XF_MANY];
    MSG m;
    int i;
    (void)unused;
    for (i = 0; i < XF_MANY; i++) w[i] = xt_window(WS_POPUP | (i ? WS_VISIBLE : 0), 60 + i, 60 + i, 80, 70, NULL);
    ShowWindow(w[0], SW_SHOW);
    SetForegroundWindow(w[0]);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    SetWindowPos(w[0], HWND_BOTTOM, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
    SetEvent(xf_up);
    WaitForSingleObject(xf_go, 5000);
    if (xf_delay > 0) xf_spin(xf_delay);
    if (xf_dying) for (i = XF_MANY - 1; i > 0; i--) DestroyWindow(w[i]);
    return 0;
}

static DWORD WINAPI xf_first(void *unused)
{
    HWND w = xt_window(WS_POPUP, 60, 60, 80, 70, NULL);
    MSG m;
    (void)unused;
    ShowWindow(w, SW_SHOW);
    SetForegroundWindow(w);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    SetEvent(xf_up);
    WaitForSingleObject(xf_go, 5000);
    if (xf_delay < 0) xf_spin(-xf_delay);
    return 0;
}

static void xf_race(const char *name, int dying)
{
    int i, k, lost = 0, dead = 0, deaf = 0;
    xt_on = 0;
    xf_dying = dying;
    xf_go = CreateEventW(NULL, TRUE, FALSE, NULL);
    xf_up = CreateEventW(NULL, FALSE, FALSE, NULL);
    xf_other = xf_pop = NULL;
    xf_main = xt_window(WS_POPUP, 10, 10, 200, 180, NULL);
    ShowWindow(xf_main, SW_SHOW);
    for (i = 0; i < XF_ROUNDS; i++) {
        INPUT in = {0};
        HANDLE t[2];
        HWND front;
        SetForegroundWindow(xf_main);
        xt_pump(2);
        ResetEvent(xf_go);
        for (k = 0; k < 2; k++) {
            t[k] = CreateThread(NULL, 0, k ? xf_first : xf_second, NULL, 0, NULL);
            while (WaitForSingleObject(xf_up, 0) == WAIT_TIMEOUT) xt_pump(1);
        }
        xt_pump(2);
        xf_delay = (i % 12 - 4) * 40;
        SetEvent(xf_go);
        for (k = 0; k < 2; k++) {
            while (WaitForSingleObject(t[k], 0) == WAIT_TIMEOUT) xt_pump(1);
            CloseHandle(t[k]);
        }
        xt_pump(5);
        front = GetForegroundWindow();
        if (!front) lost++;
        else if (front != xf_main) dead++;
        in.type = INPUT_KEYBOARD;
        in.ki.wVk = VK_F13;
        SendInput(1, &in, sizeof(INPUT));
        in.ki.dwFlags = KEYEVENTF_KEYUP;
        SendInput(1, &in, sizeof(INPUT));
        xt_pump(2);
        if (GetFocus() != xf_main) deaf++;
    }
    DestroyWindow(xf_main);
    xt_pump(20);
    CloseHandle(xf_go);
    CloseHandle(xf_up);
    xt_note(&xt_line, "none=%d else=%d no_focus=%d", lost, dead, deaf);
    xt_print(name);
}

/* 前台窗口没了换给谁。A、B 是主线程的，C、D 是第三条线程的，p 是前台那条线程的。line 是没以前从上往下怎么摆。acts 从头做起：
 * 大写的 SetForegroundWindow，! 是第三条线程从此不取消息，p 是前台那条线程到前台来，小写的它自己的线程在后台激活它，1 2 3 禁用 A B C。
 * how：x 线程直接结束，d 销毁，h 藏起来 */
typedef struct { const char *name, *acts, *line; char how; } XN_CASE;

static HWND xn_w[5];
static HANDLE xn_up, xn_hold;
static DWORD xn_third;

static char xn_name(HWND w)
{
    int i;
    for (i = 0; w && i < 5; i++) if (w == xn_w[i]) return "ABCDp"[i];
    return w ? '?' : '0';
}

static HWND xn_of(char c) { return xn_w[c == 'p' ? 4 : (c | 32) - 'a']; }

static void xn_wait(HANDLE h) { while (WaitForSingleObject(h, 0) == WAIT_TIMEOUT) xt_pump(1); }

static DWORD WINAPI xn_far(void *unused)
{
    MSG m;
    (void)unused;
    xn_w[2] = xt_window(WS_POPUP, 70, 70, 80, 70, NULL);
    xn_w[3] = xt_window(WS_POPUP, 80, 80, 80, 70, NULL);
    ShowWindow(xn_w[2], SW_SHOW);
    SetForegroundWindow(xn_w[2]); /* 到前台来的那一回先用掉，后面在后台激活的才留在后台 */
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    SetEvent(xn_up);
    while (GetMessageW(&m, NULL, 0, 0) > 0) {
        if (m.message != WM_APP) { DispatchMessageW(&m); continue; }
        if (m.lParam) {
            ShowWindow((HWND)m.lParam, SW_SHOW);
            SetActiveWindow((HWND)m.lParam);
        }
        SetEvent(xn_up);
        if (!m.lParam) WaitForSingleObject(xn_hold, 5000);
    }
    return 0;
}

static DWORD WINAPI xn_front(void *how)
{
    const int h = (int)(INT_PTR)how;
    MSG m;
    xn_w[4] = xt_window(WS_POPUP, 60, 60, 80, 70, NULL);
    ShowWindow(xn_w[4], SW_SHOW);
    SetForegroundWindow(xn_w[4]);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    SetEvent(xt_busy);
    xn_wait(xt_done);
    if (h == 'x') return 0;
    if (h == 'd') DestroyWindow(xn_w[4]);
    else ShowWindow(xn_w[4], SW_HIDE);
    SetEvent(xt_busy);
    xn_wait(xt_done);
    return 0;
}

static void xn_ask(const XN_CASE *c)
{
    HANDLE t[2] = {0};
    const char *s;
    char order[8] = "";
    HWND w;
    const int busy = strchr(c->acts, '!') != NULL;
    int i, n = 0;
    memset(xn_w, 0, sizeof(xn_w));
    for (i = 0; i < 2; i++) {
        xn_w[i] = xt_window(WS_POPUP, 10 + 30 * i, 10 + 30 * i, 80, 70, NULL);
        if (!strchr(c->acts, "ab"[i])) ShowWindow(xn_w[i], SW_SHOWNA);
    }
    t[0] = CreateThread(NULL, 0, xn_far, NULL, 0, &xn_third);
    xn_wait(xn_up);
    for (s = c->acts; *s; s++) {
        if (*s >= 'A' && *s <= 'D') {
            ShowWindow(xn_of(*s), SW_SHOWNA);
            SetForegroundWindow(xn_of(*s));
        } else if (*s == 'p') {
            t[1] = CreateThread(NULL, 0, xn_front, (void *)(INT_PTR)c->how, 0, NULL);
            xn_wait(xt_busy);
        } else if (*s == '!' || *s == 'c' || *s == 'd') {
            PostThreadMessageW(xn_third, WM_APP, 0, *s == '!' ? 0 : (LPARAM)xn_of(*s));
            xn_wait(xn_up);
        } else if (*s <= '3') {
            EnableWindow(xn_w[*s - '1'], FALSE);
        } else {
            ShowWindow(xn_of(*s), SW_SHOW);
            SetActiveWindow(xn_of(*s));
        }
        xt_pump(10);
    }
    for (s = c->line + 1; *s; s++) SetWindowPos(xn_of(*s), xn_of(s[-1]), 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | (busy ? SWP_ASYNCWINDOWPOS : 0));
    xt_pump(20);
    xt_note(&xt_line, "%c ", xn_name(GetForegroundWindow()));
    for (w = GetTopWindow(NULL); w; w = GetWindow(w, GW_HWNDNEXT)) if (xn_name(w) != '?' && IsWindowVisible(w)) xt_note(&xt_line, "%c", xn_name(w));
    xt_note(&xt_line, " | ");
    SetEvent(xt_done);
    if (c->how == 'x') xn_wait(t[1]);
    else xn_wait(xt_busy);
    xt_pump(30);
    for (w = GetTopWindow(NULL); w; w = GetWindow(w, GW_HWNDNEXT)) if (xn_name(w) != '?' && IsWindowVisible(w)) order[n++] = xn_name(w);
    xt_note(&xt_line, "front=%c active=%c order=%s", xn_name(GetForegroundWindow()), xn_name(GetActiveWindow()), order);
    if (c->how != 'x') SetEvent(xt_done);
    SetEvent(xn_hold);
    if (busy) {
        /* 那条线程又取消息了 */
        xt_pump(30);
        xt_note(&xt_line, " | front=%c", xn_name(GetForegroundWindow()));
    }
    PostThreadMessageW(xn_third, WM_QUIT, 0, 0);
    for (i = 0; i < 2; i++) {
        xn_wait(t[i]);
        CloseHandle(t[i]);
        DestroyWindow(xn_w[i]);
    }
    ResetEvent(xn_hold);
    xt_pump(5);
    xt_print(c->name);
}

/* 前台刚换到一个窗口手上，它的线程正忙、还没来得及知道，就把它销毁了（或者藏了）。前台是跟着线程没了换过来的，或者 SetForegroundWindow 换的。
 * XN_KEPT：前台离开它的时候它就在忙，还当它的 C 激活着 */
enum { XN_KILL, XN_HIDE, XN_KEPT };

static DWORD WINAPI xn_late(void *how)
{
    const int h = (int)(INT_PTR)how;
    MSG m;
    xn_w[1] = xt_window(WS_POPUP, 80, 80, 80, 70, NULL);
    ShowWindow(xn_w[1], SW_SHOW);
    SetForegroundWindow(xn_w[1]);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    if (h == XN_KEPT) {
        xn_w[2] = xt_window(WS_POPUP, 90, 90, 80, 70, NULL);
        ShowWindow(xn_w[2], SW_SHOW);
    }
    SetEvent(xn_up);
    if (h == XN_KEPT) WaitForSingleObject(xn_hold, 5000);
    else xn_wait(xn_hold); /* 前台到 p 那里去，它知道 */
    SetEvent(xn_up);
    WaitForSingleObject(xn_hold, 5000);
    if (h == XN_HIDE) ShowWindow(xn_w[1], SW_HIDE);
    else DestroyWindow(xn_w[1]);
    SetEvent(xn_up);
    if (h == XN_KEPT) xn_wait(xn_hold);
    else WaitForSingleObject(xn_hold, 5000);
    return 0;
}

static void xn_ask_late(const char *name, int set, int how)
{
    HANDLE t[2];
    int i;
    memset(xn_w, 0, sizeof(xn_w));
    xn_w[0] = xt_window(WS_POPUP, 10, 10, 200, 180, NULL);
    ShowWindow(xn_w[0], SW_SHOW);
    SetForegroundWindow(xn_w[0]);
    t[0] = CreateThread(NULL, 0, xn_late, (void *)(INT_PTR)how, 0, NULL);
    xn_wait(xn_up);
    t[1] = CreateThread(NULL, 0, xn_front, (void *)(INT_PTR)'x', 0, NULL);
    xn_wait(xt_busy);
    xt_pump(20);
    SetEvent(xn_hold);
    xn_wait(xn_up);
    if (set) {
        SetForegroundWindow(xn_w[1]);
    } else {
        SetEvent(xt_done);
        xn_wait(t[1]);
    }
    xt_pump(20);
    SetEvent(xn_hold);
    xn_wait(xn_up);
    xt_pump(30);
    xt_note(&xt_line, "front=%c active=%c", xn_name(GetForegroundWindow()), xn_name(GetActiveWindow()));
    if (set) SetEvent(xt_done);
    SetEvent(xn_hold);
    for (i = 0; i < 2; i++) {
        xn_wait(t[i]);
        CloseHandle(t[i]);
    }
    xt_pump(30);
    xt_note(&xt_line, " | front=%c active=%c", xn_name(GetForegroundWindow()), xn_name(GetActiveWindow()));
    DestroyWindow(xn_w[0]);
    xt_pump(5);
    xt_print(name);
}

static void xt_next(void)
{
    static const XN_CASE cases[] = {
        {"front_next", "CAp", "pBCA", 'x'},
        {"front_next_off", "CAp1", "pBCA", 'x'},
        {"front_next_off_far", "CAp1", "pCBA", 'x'},
        {"front_next_off_kill", "CAp1", "pBCA", 'd'},
        {"front_next_off_hide", "CAp1", "BCpA", 'h'},
        {"front_next_other", "BAp1", "pCBA", 'd'},
        {"front_next_behind", "CApb", "pABC", 'x'},
        {"front_next_behind_kill", "CApb", "CpBA", 'd'},
        {"front_next_behind_hide", "CApb", "CpBA", 'h'},
        {"front_next_far", "ACpb", "pBAC", 'x'},
        {"front_next_far_hide", "ACpb", "pBAC", 'h'},
        {"front_next_far_off", "ACp3", "pBAC", 'd'},
        {"front_next_far_again", "ACpc", "pBAC", 'x'},
        {"front_next_far_two", "ACpcd", "pABCD", 'x'},
        {"front_next_two", "CApab", "pCBA", 'd'},
        {"front_next_busy", "AC!p", "pBAC", 'x'},
        {"front_next_busy_two", "ADC!p", "pABCD", 'x'},
        {"front_next_busy_back", "DC!p", "pABDC", 'x'},
        {"front_next_busy_low", "DAC!p", "pBADC", 'x'},
    };
    unsigned i;
    xn_up = CreateEventW(NULL, FALSE, FALSE, NULL);
    xn_hold = CreateEventW(NULL, FALSE, FALSE, NULL);
    for (i = 0; i < sizeof(cases) / sizeof(cases[0]); i++) xn_ask(&cases[i]);
    xn_ask_late("front_late_exit", 0, XN_KILL);
    xn_ask_late("front_late_set", 1, XN_KILL);
    xn_ask_late("front_late_hide", 0, XN_HIDE);
    xn_ask_late("front_late_kept", 0, XN_KEPT);
    xn_ask_late("front_late_kept_set", 1, XN_KEPT);
    CloseHandle(xn_up);
    CloseHandle(xn_hold);
}

static void xt_fronts(void)
{
    xf_ask("front_left", XF_FREE);
    xf_ask("front_left_owned", XF_OWNED);
    xf_ask("front_left_owner_below", XF_OWNED_BELOW);
    xf_ask("front_left_two", XF_FREE_TWO);
    xf_ask("front_left_disabled", XF_DISABLED);
    xf_ask("front_left_behind", XF_BEHIND);
    xf_ask("front_left_held", XF_HELD);
    xf_ask("front_left_up", XF_UP);
    xf_ask("front_left_up_top", XF_UP_TOP);
    xf_race("front_left_both", 0);
    xf_race("front_left_dying", 1);
    xt_next();
}

/* ---- 子窗口没了、藏了、挪了，露出来的谁画、什么时候画 ---- */

enum { XU_LEFT, XU_DESTROY, XU_HIDE, XU_SHOW, XU_MOVE, XU_FRESH, XU_SHRINK, XU_GROW, XU_FRAME };
enum { XU_MINE, XU_FAR, XU_SELF }; /* 盖着的是谁的、谁动它：都是自己；别的线程的、自己动；别的线程自己动 */

typedef struct {
    const char *name;
    int how, who;
    int below;                                 /* 盖着的后建：后建的子窗口在下面 */
    DWORD top_style, cover_style, sib_style, kid_style;
    int two;                                   /* 兄弟上面再有一个兄弟，和它交着 */
    UINT redraw;                               /* 盖着的类的 CS_HREDRAW、CS_VREDRAW */
} XU_CASE;

static HWND xu_top, xu_sib, xu_kid, xu_two, xu_cover;
static const XU_CASE *xu_now;
static HANDLE xu_go;

/* 盖着的那个自己画的不记 */
static LRESULT CALLBACK xu_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (xt_on && w != xu_cover && (m == WM_NCPAINT || m == WM_ERASEBKGND || m == WM_PAINT))
        xt_note(&xt_line, " %s:%x", w == xu_top ? "top" : w == xu_sib ? "sibling" : w == xu_kid ? "kid" : "two", m);
    return DefWindowProcW(w, m, wp, lp);
}

static HWND xu_window(DWORD style, int x, int y, int cx, int cy, HWND parent)
{
    HWND w = xt_window(style, x, y, cx, cy, parent);
    SetWindowLongPtrW(w, GWLP_WNDPROC, (LONG_PTR)xu_proc);
    return w;
}

static HWND xu_covers(void)
{
    const DWORD style = WS_CHILD | xu_now->cover_style | (xu_now->how == XU_SHOW ? 0 : WS_VISIBLE);
    WNDCLASSW c = {0};
    if (!xu_now->redraw) return xu_window(style, 10, 20, 100, 80, xu_top);
    c.style = xu_now->redraw;
    c.lpfnWndProc = xu_proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = xu_now->redraw == CS_HREDRAW ? L"probe threads wide" : L"probe threads tall";
    RegisterClassW(&c);
    return CreateWindowExW(0, c.lpszClassName, L"", style, 10, 20, 100, 80, xu_top, NULL, c.hInstance, NULL);
}

static void xu_act(void)
{
    const UINT stay = SWP_NOZORDER | SWP_NOACTIVATE;
    switch (xu_now->how) {
    case XU_DESTROY: DestroyWindow(xu_cover); break;
    case XU_HIDE: ShowWindow(xu_cover, SW_HIDE); break;
    case XU_SHOW: ShowWindow(xu_cover, SW_SHOW); break;
    case XU_MOVE: SetWindowPos(xu_cover, NULL, 30, 60, 0, 0, stay | SWP_NOSIZE); break;
    case XU_FRESH: SetWindowPos(xu_cover, NULL, 30, 60, 0, 0, stay | SWP_NOSIZE | SWP_NOCOPYBITS); break;
    case XU_SHRINK: SetWindowPos(xu_cover, NULL, 0, 0, 70, 80, stay | SWP_NOMOVE); break;
    case XU_GROW: SetWindowPos(xu_cover, NULL, 0, 0, 120, 80, stay | SWP_NOMOVE); break;
    case XU_FRAME: SetWindowPos(xu_cover, NULL, 0, 0, 0, 0, stay | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED); break;
    }
}

static DWORD WINAPI xu_loops(void *unused)
{
    (void)unused;
    xu_cover = xu_covers();
    SetEvent(xt_busy);
    while (WaitForSingleObject(xu_go, 0) == WAIT_TIMEOUT) xt_pump(2);
    if (xu_now->who == XU_SELF && xu_now->how != XU_LEFT) {
        xu_act();
        SetEvent(xt_done);
        while (WaitForSingleObject(xu_go, 0) == WAIT_TIMEOUT) xt_pump(2);
    }
    return 0;
}

static void xu_dirty(const char *name, HWND w)
{
    HRGN rgn = CreateRectRgn(0, 0, 0, 0);
    char room[1024];
    RGNDATA *data = (RGNDATA *)room;
    DWORD i;
    if (!w) return;
    xt_note(&xt_line, " %s=", name);
    if (GetUpdateRgn(w, rgn, FALSE) <= NULLREGION || !GetRegionData(rgn, sizeof(room), data)) data->rdh.nCount = 0;
    if (!data->rdh.nCount) xt_note(&xt_line, "0");
    for (i = 0; i < data->rdh.nCount; i++) {
        const RECT *r = (const RECT *)data->Buffer + i;
        xt_note(&xt_line, "[%ld,%ld,%ld,%ld]", r->left, r->top, r->right, r->bottom);
    }
    DeleteObject(rgn);
}

/* 父窗口里有一个兄弟（60,50 起 100×90，自己左上角还有一个子窗口），盖着它的在 10,20，100×80。
 * 一行三段：动手的那一下里收到的；这时谁哪里要画；取消息以后收到的 */
static void xu_ask(const XU_CASE *c)
{
    HANDLE t = NULL;
    MSG m;
    int i;
    xt_on = 0;
    xu_now = c;
    xu_two = xu_cover = NULL;
    xu_top = xu_window(WS_POPUP | WS_VISIBLE | c->top_style, 10, 10, 200, 180, NULL);
    for (i = 0; i < 2; i++) {
        if (i != c->below) {
            if (c->two) xu_two = xu_window(WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 40, 40, 60, 40, xu_top);
            xu_sib = xu_window(WS_CHILD | WS_VISIBLE | c->sib_style, 60, 50, 100, 90, xu_top);
            xu_kid = xu_window(WS_CHILD | WS_VISIBLE | c->kid_style, 5, 5, 60, 20, xu_sib);
        } else if (c->who != XU_MINE) {
            t = CreateThread(NULL, 0, xu_loops, NULL, 0, NULL);
            while (WaitForSingleObject(xt_busy, 0) == WAIT_TIMEOUT) xt_pump(2);
        } else {
            xu_cover = xu_covers();
        }
    }
    xt_pump(50);
    xt_on = 1;
    if (c->how == XU_LEFT) {
        SetEvent(xu_go);
        WaitForSingleObject(t, 5000);
    } else if (c->who == XU_SELF) {
        SetEvent(xu_go);
        while (MsgWaitForMultipleObjects(1, &xt_done, FALSE, 5000, QS_SENDMESSAGE) == WAIT_OBJECT_0 + 1)
            PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
    } else {
        xu_act();
    }
    xt_note(&xt_line, " |");
    xu_dirty("top", xu_top);
    xu_dirty("two", xu_two);
    xu_dirty("sibling", xu_sib);
    xu_dirty("kid", xu_kid);
    xt_note(&xt_line, " |");
    xt_pump(50);
    xt_on = 0;
    if (t) {
        if (c->how != XU_LEFT) SetEvent(xu_go);
        while (WaitForSingleObject(t, 0) == WAIT_TIMEOUT) xt_pump(2);
        CloseHandle(t);
    }
    DestroyWindow(xu_top);
    xt_pump(20);
    xt_print(c->name);
}

/* 盖着兄弟的，也盖着兄弟里头的：GetClipBox 答孙子窗口画得到哪里 */
static void xu_clip(const char *name, DWORD sib_style)
{
    HDC dc;
    RECT r = {0};
    int kind;
    xu_top = xt_window(WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, 10, 10, 200, 180, NULL);
    xu_cover = xt_window(WS_CHILD | WS_VISIBLE, 10, 20, 100, 80, xu_top);
    xu_sib = xt_window(WS_CHILD | WS_VISIBLE | sib_style, 60, 50, 100, 90, xu_top);
    xu_kid = xt_window(WS_CHILD | WS_VISIBLE, 5, 5, 60, 20, xu_sib);
    dc = GetDC(xu_kid);
    kind = GetClipBox(dc, &r);
    ReleaseDC(xu_kid, dc);
    xt_note(&xt_line, "%d %ld,%ld,%ld,%ld", kind, r.left, r.top, r.right, r.bottom);
    DestroyWindow(xu_top);
    xt_pump(20);
    xt_print(name);
}

static void xt_uncovered(void)
{
    enum { S = WS_CLIPSIBLINGS, C = WS_CLIPCHILDREN };
    static const XU_CASE cases[] = {
        {"uncover_left", XU_LEFT, XU_SELF, 0, C, S, S, 0, 0, 0},
        {"uncover_left_below", XU_LEFT, XU_SELF, 1, C, S, S, 0, 0, 0},
        {"uncover_left_loose", XU_LEFT, XU_SELF, 1, C, 0, S, 0, 0, 0},
        {"uncover_destroy", XU_DESTROY, XU_MINE, 0, C, S, S, 0, 0, 0},
        {"uncover_hide", XU_HIDE, XU_MINE, 0, C, S, S, 0, 0, 0},
        {"uncover_hide_below", XU_HIDE, XU_MINE, 1, C, S, S, 0, 0, 0},
        {"uncover_hide_loose", XU_HIDE, XU_MINE, 1, C, 0, S, 0, 0, 0},
        {"uncover_plain", XU_HIDE, XU_MINE, 0, C, S, 0, 0, 0, 0},
        {"uncover_open", XU_HIDE, XU_MINE, 0, 0, S, S, 0, 0, 0},
        {"uncover_two", XU_HIDE, XU_MINE, 0, C, S, S, 0, 1, 0},
        {"uncover_two_open", XU_HIDE, XU_MINE, 0, 0, S, S, 0, 1, 0},
        {"uncover_deep", XU_HIDE, XU_MINE, 0, C, S, S | C, S, 0, 0},
        {"uncover_deep_open", XU_HIDE, XU_MINE, 0, 0, S, S | C, S, 0, 0},
        {"uncover_far_hide", XU_HIDE, XU_FAR, 0, C, S, S, 0, 0, 0},
        {"uncover_self_hide", XU_HIDE, XU_SELF, 0, C, S, S, 0, 0, 0},
        {"uncover_shown", XU_SHOW, XU_MINE, 0, C, S, S, 0, 0, 0},
        {"uncover_shown_loose", XU_SHOW, XU_MINE, 0, C, 0, S, 0, 0, 0},
        {"uncover_shown_open", XU_SHOW, XU_MINE, 0, 0, S, S, 0, 0, 0},
        {"uncover_shown_plain", XU_SHOW, XU_MINE, 0, 0, S, 0, 0, 0, 0},
        {"uncover_move", XU_MOVE, XU_MINE, 0, C, S, S, 0, 0, 0},
        {"uncover_move_open", XU_MOVE, XU_MINE, 0, 0, S, S, 0, 0, 0},
        {"uncover_far_move", XU_MOVE, XU_FAR, 0, C, S, S, 0, 0, 0},
        {"uncover_fresh", XU_FRESH, XU_MINE, 0, 0, S, S, 0, 0, 0},
        {"uncover_shrink", XU_SHRINK, XU_MINE, 0, C, S, S, 0, 0, 0},
        {"uncover_shrink_border", XU_SHRINK, XU_MINE, 0, 0, S | WS_BORDER, S, 0, 0, 0},
        {"uncover_grow", XU_GROW, XU_MINE, 0, C, S, S, 0, 0, 0},
        {"uncover_grow_open", XU_GROW, XU_MINE, 0, 0, S, S, 0, 0, 0},
        {"uncover_frame", XU_FRAME, XU_MINE, 0, 0, S, S, 0, 0, 0},
        {"uncover_frame_border", XU_FRAME, XU_MINE, 0, 0, S | WS_BORDER, S, 0, 0, 0},
        {"uncover_grow_wide", XU_GROW, XU_MINE, 0, 0, S, S, 0, 0, CS_HREDRAW},
        {"uncover_grow_tall", XU_GROW, XU_MINE, 0, 0, S, S, 0, 0, CS_VREDRAW},
    };
    unsigned i;
    xu_go = CreateEventW(NULL, FALSE, FALSE, NULL);
    for (i = 0; i < sizeof(cases) / sizeof(cases[0]); i++) xu_ask(&cases[i]);
    xu_clip("uncover_clip", WS_CLIPSIBLINGS);
    xu_clip("uncover_clip_plain", 0);
    CloseHandle(xu_go);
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
    xt_uncovered();
    xt_fronts();
    xt_hung_begin();
    xt_replies();
    xt_last_ones();
    xt_waiting();
    xt_hung_end();
    UnregisterClassW(L"probe threads", NULL);
    CloseHandle(xt_busy);
    CloseHandle(xt_done);
}
