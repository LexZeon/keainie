// SPDX-License-Identifier: MIT
// 窗口题的消息队列八题（ADR 0240；题稿是 Codex 的 T-269，按 Microsoft Learn 的 PeekMessageW、GetMessageW、SendMessageTimeoutW、
// InSendMessageEx、PostQuitMessage、WM_PAINT、WM_TIMER 出的）。window.c 在 main 前包含这个文件，销毁那几问以后调 probe_queue()。
// 每题在自己的线程、自己的队列上跑，沿用 window.c 的 20 秒看门狗；只打固定题名和 0/1，不打句柄、时间、错误码。
// 看的是：同步发来的和投递的谁先处理、PM_NOREMOVE 取两次还在、消息号范围过滤、WM_PAINT / WM_TIMER 排在投递的后面、WM_QUIT 的取法。
//
// 同步发送那两题：先投递一条，再让另一个线程 SendMessageTimeout 过来；队列里两种都在了才开始取。
// 取的时候只过滤投递的那个号，同步发来的那条要在这一次取消息里被处理一次，答的是先投递的那条。
#define SEND_ORDER_SENT (WM_APP + 0x361)
#define SEND_ORDER_POST (WM_APP + 0x362)

struct send_order_state {
    HWND window;
    WPARAM tag;
    /* 以下计数只在窗口线程读写，发送线程只读 window 和 tag。 */
    unsigned int calls, during, blocked;
    BOOL measuring;
};
static struct send_order_state send_order_cases[2];

static LRESULT record_send_order(HWND w, WPARAM wp, LPARAM lp)
{
    struct send_order_state *s;
    DWORD flags;
    if ((wp != 1 && wp != 2) || lp != 0x615) return 0;
    s = &send_order_cases[wp - 1];
    if (s->window != w || s->tag != wp) return 0;
    flags = InSendMessageEx(NULL);
    ++s->calls;
    if (s->measuring) ++s->during;
    if ((flags & (ISMEX_SEND | ISMEX_REPLIED)) == ISMEX_SEND) ++s->blocked;
    return (LRESULT)(0x710 + wp);
}

/* 不传栈地址，完成与否由线程对象和退出码报告。 */
static DWORD WINAPI send_order_worker(void *opaque)
{
    const struct send_order_state *s = (const struct send_order_state *)opaque;
    DWORD_PTR result = 0;
    LRESULT ok = SendMessageTimeoutW(s->window, SEND_ORDER_SENT, s->tag, 0x615,
                                     SMTO_BLOCK, 3500, &result);
    return ok && result == (DWORD_PTR)(0x710 + s->tag) ? 1 : 0;
}

static BOOL probe_send_order(HWND w, BOOL use_get)
{
    struct send_order_state *s = &send_order_cases[use_get != 0];
    const char *name = use_get ? "send_order_get" : "send_order_peek";
    const UINT mask = QS_SENDMESSAGE | QS_POSTMESSAGE;
    HANDLE th = NULL;
    DWORD start, rc = 0, wait = WAIT_TIMEOUT;
    MSG m = {0};
    BOOL posted, both = FALSE, got = FALSE, wrong = FALSE, quit = FALSE;
    BOOL sent_ok = FALSE, removed = FALSE;
    unsigned int before = 0, at_return = 0;
    int quit_code = 0, r = 0;
    s->window = w;
    s->tag = use_get ? 2 : 1;
    s->calls = s->during = s->blocked = 0;
    s->measuring = FALSE;

    posted = w && PostMessageW(w, SEND_ORDER_POST, s->tag, 0x527);
    if (posted) th = CreateThread(NULL, 0, send_order_worker, s, 0, NULL);
    if (th) {
        start = GetTickCount();
        do {
            /* 高字是当前状态。只有同一次采样见到两类，且工作线程未结束才开题。 */
            if ((HIWORD(GetQueueStatus(mask)) & mask) == mask &&
                WaitForSingleObject(th, 0) == WAIT_TIMEOUT) {
                both = TRUE;
                break;
            }
            if (WaitForSingleObject(th, 1) != WAIT_TIMEOUT) break;
        } while (GetTickCount() - start < 1500);
    }

    before = s->calls;
    if (both && !before) {
        /* 已成功投递，只有本线程读取该窗口的这一条，不依靠定时器唤醒 GetMessage。 */
        s->measuring = TRUE;
        if (use_get) r = GetMessageW(&m, w, SEND_ORDER_POST, SEND_ORDER_POST);
        else r = PeekMessageW(&m, w, SEND_ORDER_POST, SEND_ORDER_POST, PM_REMOVE);
        s->measuring = FALSE;
        at_return = s->calls;
        if ((use_get && r == 0) || (!use_get && r && m.message == WM_QUIT)) {
            quit = TRUE;
            quit_code = (int)m.wParam;
        } else if (r && (!use_get || r != -1)) {
            got = m.hwnd == w && m.message == SEND_ORDER_POST && m.wParam == s->tag && m.lParam == 0x527;
            wrong = !got;
            removed = got;
        }
    }

    /* 未就绪、取错、发送仍在等，都走同一清理段。只移除本题保留的投递号。
     * 后续 Peek 也可能处理同步发送，所以在进入清理前已冻结 at_return 和 during。 */
    if (posted) {
        start = GetTickCount();
        do {
            if (PeekMessageW(&m, w, SEND_ORDER_POST, SEND_ORDER_POST, PM_REMOVE)) {
                if (m.message == WM_QUIT) {
                    if (!quit) quit_code = (int)m.wParam;
                    quit = TRUE;
                } else if (!removed && m.hwnd == w && m.message == SEND_ORDER_POST &&
                           m.wParam == s->tag && m.lParam == 0x527) {
                    removed = TRUE;
                } else wrong = TRUE;
            }
            if (th) wait = WaitForSingleObject(th, 1);
            if (removed && (!th || wait == WAIT_OBJECT_0)) break;
        } while (GetTickCount() - start < 2000);
    }
    if (th) {
        if (wait != WAIT_OBJECT_0) wait = WaitForSingleObject(th, 4000);
        if (wait == WAIT_OBJECT_0) sent_ok = GetExitCodeThread(th, &rc) && rc == 1;
        CloseHandle(th);
    }
    if (quit) PostQuitMessage(quit_code);
    printf("Window/%s\tposted=%d worker=%d both=%d before_none=%d during_once=%d at_return_once=%d post_match=%d "
           "blocked_once=%d total_once=%d reply=%d joined=%d clean=%d quit=%d error=%d\n",
           name, !!posted, th != NULL, !!both, before == 0, s->during == 1, at_return == 1, !!got,
           s->blocked == 1, s->calls == 1, !!sent_ok, wait == WAIT_OBJECT_0,
           !posted || removed, !!quit, !!wrong || (use_get && r == -1));
    /* 如果仍有本题的投递或线程没有收回，就不继续别的题。 */
    return !quit && (!posted || removed) && (!th || wait == WAIT_OBJECT_0);
}


enum {
    Q_LOW = WM_APP + 0x370, Q_MID, Q_HIGH, Q_POST,
    Q_TIMER = 0x51, Q_EXIT = 37
};
static unsigned int q_painted;
static LRESULT CALLBACK q_proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == SEND_ORDER_SENT) return record_send_order(w, wp, lp);
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(w, &ps);
        if (dc && EndPaint(w, &ps)) ++q_painted;
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static BOOL q_tag(const MSG *m, HWND w, UINT id)
{
    return m->hwnd == w && m->message == id && m->wParam == 0x42 && m->lParam == 0x19;
}

static BOOL q_post(HWND w, UINT id)
{
    return PostMessageW(w, id, 0x42, 0x19);
}

static BOOL q_clean_tags(HWND w)
{
    MSG m;
    for (unsigned int i = 0; i < 16; ++i) {
        if (!PeekMessageW(&m, w, Q_LOW, Q_POST, PM_REMOVE)) return TRUE;
        if (m.message == WM_QUIT) return FALSE;
    }
    return FALSE;
}

static BOOL q_no_remove(HWND w)
{
    MSG a = {0}, b = {0}, c = {0}, d = {0};
    BOOL queued = q_post(w, Q_MID);
    BOOL first = queued && PeekMessageW(&a, w, Q_MID, Q_MID, PM_NOREMOVE) && q_tag(&a, w, Q_MID);
    BOOL again = PeekMessageW(&b, w, Q_MID, Q_MID, PM_NOREMOVE) && q_tag(&b, w, Q_MID);
    BOOL remove = PeekMessageW(&c, w, Q_MID, Q_MID, PM_REMOVE) && q_tag(&c, w, Q_MID);
    BOOL empty = !PeekMessageW(&d, w, Q_MID, Q_MID, PM_NOREMOVE);
    printf("Window/peek_keep\tqueued=%d first=%d again=%d remove=%d empty=%d\n",
           !!queued, !!first, !!again, !!remove, !!empty);
    return q_clean_tags(w);
}

/* Queue LOW, HIGH, MID. The first eligible message in [MID,HIGH] is HIGH.
 * The next is MID. Skipping LOW must not discard it. Do not block for a
 * message after a failed setup or an unexpected result. */
static BOOL q_range(HWND w, BOOL use_get)
{
    MSG m = {0};
    BOOL ready = q_post(w, Q_LOW) && q_post(w, Q_HIGH) && q_post(w, Q_MID);
    BOOL top = FALSE, bottom = FALSE, left = FALSE, empty = FALSE;
    int r = 0, error = 0;
    if (ready) {
        r = use_get ? GetMessageW(&m, w, Q_MID, Q_HIGH) :
                      PeekMessageW(&m, w, Q_MID, Q_HIGH, PM_REMOVE);
        error |= r == -1;
        top = r != 0 && r != -1 && q_tag(&m, w, Q_HIGH);
    }
    if (top) {
        r = use_get ? GetMessageW(&m, w, Q_MID, Q_HIGH) :
                      PeekMessageW(&m, w, Q_MID, Q_HIGH, PM_REMOVE);
        error |= r == -1;
        bottom = r != 0 && r != -1 && q_tag(&m, w, Q_MID);
    }
    if (bottom) {
        left = PeekMessageW(&m, w, Q_LOW, Q_HIGH, PM_REMOVE) && q_tag(&m, w, Q_LOW);
        empty = !PeekMessageW(&m, w, Q_LOW, Q_HIGH, PM_NOREMOVE);
    }
    printf("Window/range_%s\tready=%d upper=%d lower=%d left=%d empty=%d error=%d\n",
           use_get ? "get" : "peek", !!ready, !!top, !!bottom, !!left, !!empty, error);
    return q_clean_tags(w);
}

/* Remove setup traffic before arming the timer. This is a private test thread. */
static BOOL q_drain(void)
{
    MSG m;
    for (unsigned int i = 0; i < 128; ++i) {
        if (!PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) return TRUE;
        if (m.message == WM_QUIT) return FALSE;
        DispatchMessageW(&m);
    }
    return FALSE;
}

/* Require a due timer without retrieving WM_TIMER. A filtered Peek at this
 * point could generate a message early. Observe the three test items with
 * both filters zero. Dispatch paint so that BeginPaint validates the region. */
static BOOL q_priority(HWND w, BOOL use_get)
{
    const UINT classes = QS_TIMER | QS_PAINT | QS_POSTMESSAGE;
    MSG m = {0};
    BOOL setup = q_drain() && IsWindowVisible(w);
    UINT_PTR timer = setup ? SetTimer(w, Q_TIMER, 25, NULL) : 0;
    DWORD start = GetTickCount();
    BOOL due = FALSE, invalid = FALSE, posted = FALSE, ready = FALSE;
    BOOL paint_ok = FALSE, killed = FALSE, clean = FALSE;
    unsigned int i, used = 0, order[3] = {0};
    int error = 0;
    if (timer) {
        while (GetTickCount() - start < 1200) {
            if (HIWORD(GetQueueStatus(QS_TIMER)) & QS_TIMER) { due = TRUE; break; }
            if (MsgWaitForMultipleObjectsEx(0, NULL, 20, QS_TIMER, MWMO_INPUTAVAILABLE) == WAIT_FAILED)
                break;
        }
        invalid = due && InvalidateRect(w, NULL, FALSE) && GetUpdateRect(w, NULL, FALSE);
        posted = invalid && q_post(w, Q_POST);
        ready = posted && (HIWORD(GetQueueStatus(classes)) & classes) == classes;
    }
    start = GetTickCount();
    for (i = 0; ready && used < 3 && i < 128 && GetTickCount() - start < 1500; ++i) {
        int r = use_get ? GetMessageW(&m, NULL, 0, 0) : PeekMessageW(&m, NULL, 0, 0, PM_REMOVE);
        if (r == -1 || (use_get && !r)) { error = 1; break; }
        if (!r) { Sleep(1); continue; }
        if (m.message == WM_QUIT) { error = 1; break; }
        if (q_tag(&m, w, Q_POST)) order[used++] = 1;
        else if (m.hwnd == w && m.message == WM_PAINT) {
            unsigned int before = q_painted;
            BOOL has_region = GetUpdateRect(w, NULL, FALSE);
            order[used++] = 2;
            DispatchMessageW(&m);
            paint_ok = has_region && q_painted == before + 1 && !GetUpdateRect(w, NULL, FALSE);
        } else if (m.hwnd == w && m.message == WM_TIMER && m.wParam == Q_TIMER) {
            order[used++] = 3;
            killed = KillTimer(w, Q_TIMER);
            if (killed) timer = 0;
            if (used != 3) break;  /* do not wait on a queue after disarming */
        } else DispatchMessageW(&m);
    }
    if (timer) killed = KillTimer(w, Q_TIMER);
    clean = (!timer || killed) && ValidateRect(w, NULL) && q_drain();
    printf("Window/priority_%s\tdue=%d invalid=%d posted=%d ready=%d first_post=%d "
           "second_paint=%d last_timer=%d paint_done=%d killed=%d clean=%d error=%d\n",
           use_get ? "get" : "peek", !!due, !!invalid, !!posted, !!ready,
           order[0] == 1, order[1] == 2, order[2] == 3, !!paint_ok, !!killed, !!clean, error);
    return clean;
}

/* No HWND filter. Exclude WM_QUIT numerically on purpose. Never dispatch it. */
static void q_quit(void)
{
    MSG m = {0};
    int r = -2;
    BOOL seen, kept, zero = FALSE, code = FALSE, empty = FALSE;
    PostQuitMessage(Q_EXIT);
    seen = PeekMessageW(&m, NULL, Q_LOW, Q_HIGH, PM_NOREMOVE) &&
           m.message == WM_QUIT && m.wParam == Q_EXIT && !m.hwnd;
    kept = PeekMessageW(&m, NULL, Q_LOW, Q_HIGH, PM_NOREMOVE) &&
           m.message == WM_QUIT && m.wParam == Q_EXIT && !m.hwnd;
    if (kept) {
        m = (MSG){0};
        r = GetMessageW(&m, NULL, Q_LOW, Q_HIGH);
        zero = r == 0 && m.message == WM_QUIT && !m.hwnd;
        code = zero && m.wParam == Q_EXIT;
        empty = !PeekMessageW(&m, NULL, WM_QUIT, WM_QUIT, PM_NOREMOVE);
    }
    printf("Window/queue_quit\tpeek=%d kept=%d get_zero=%d code37=%d empty=%d error=%d\n",
           !!seen, !!kept, !!zero, !!code, !!empty, r == -1);
}

static DWORD WINAPI q_suite(void *unused)
{
    WNDCLASSW wc = {0};
    HWND w;
    BOOL clean;
    (void)unused;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieQueue269";
    wc.lpfnWndProc = q_proc;
    if (!RegisterClassW(&wc)) return 1;
    w = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, wc.lpszClassName, L"Queue",
                        WS_POPUP, 48, 48, 64, 64, NULL, NULL, wc.hInstance, NULL);
    if (!w) { UnregisterClassW(wc.lpszClassName, wc.hInstance); return 1; }
    clean = probe_send_order(w, FALSE) && probe_send_order(w, TRUE) &&
            q_no_remove(w) && q_range(w, FALSE) && q_range(w, TRUE);
    if (clean) {
        ShowWindow(w, SW_SHOWNOACTIVATE);
        UpdateWindow(w);
        clean = q_priority(w, FALSE) && q_priority(w, TRUE);
    }
    if (!DestroyWindow(w)) clean = FALSE;
    if (!UnregisterClassW(wc.lpszClassName, wc.hInstance)) clean = FALSE;
    if (clean && q_drain()) { q_quit(); return 0; }
    return 1;
}

static BOOL probe_queue(void)
{
    DWORD rc = 1;
    HANDLE th = CreateThread(NULL, 0, q_suite, NULL, 0, NULL);
    BOOL joined = th && WaitForSingleObject(th, 15000) == WAIT_OBJECT_0;
    BOOL done = joined && GetExitCodeThread(th, &rc) && rc == 0;
    if (th) CloseHandle(th);
    printf("Window/queue_setup\tjoined=%d complete=%d\n", !!joined, !!done);
    return done;
}
