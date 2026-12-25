/* SPDX-License-Identifier: MIT
 * 别的线程摆的窗口、后台线程自己的窗口、两条线程连在一起的输入（里程碑 M9）。
 * 文档「SetWindowPos」「DeferWindowPos」「WM_SYNCPAINT」「RedrawWindow」「GetUpdateRect」「SetParent」「SetActiveWindow」
 * 「SetForegroundWindow」「AttachThreadInput」「GetQueueStatus」。
 * 1、2 是主线程的窗口，x、y、m 是另一条线程的。主线程等它时只做发来的消息。两条线程收到的分开记，`;` 前面是调用里收到的，
 * 后面是各自取消息以后的；先后不一定的不写进答案，别的程序的窗口造成的差别（WINDOWPOS 的 hwndInsertAfter）也不写。
 * window.c 在 probe_side() 以前调 probe_outside()，声明 DPI 感知以前调 probe_outside_plain()。 */
/* OW_ANY：调用里还是以后收到，真 Windows 两回也不一样，不写 */
enum { OW_WHERE = 1, OW_ACTIVE = 2, OW_PAINT = 4, OW_CLIP = 8, OW_ANY = 16 };
#define OW_SAME (SWP_NOMOVE | SWP_NOSIZE)

typedef LONG_PTR (*ow_job)(void);
static struct { HWND w; char n; } ow_known[24];
static int ow_count, ow_kinds;
static volatile char ow_naming;
static volatile LONG ow_on, ow_eat;
static int ow_careless, ow_paints;
static char ow_seen[2][1500];
static DWORD ow_main_id, ow_other_id;
static HANDLE ow_go, ow_done;
static volatile ow_job ow_now;
static volatile LONG_PTR ow_result;
static volatile DWORD ow_error;

static void ow_note(const char *format, ...)
{
    char *to = ow_seen[GetCurrentThreadId() != ow_main_id];
    size_t n = strlen(to);
    va_list args;
    va_start(args, format);
    if (n + 1 < sizeof(ow_seen[0])) vsnprintf(to + n, sizeof(ow_seen[0]) - n, format, args);
    va_end(args);
}

static char ow_name(HWND w)
{
    int i;
    if (!w) return '0';
    for (i = ow_count; i-- > 0;)
        if (ow_known[i].w == w) return ow_known[i].n;
    return ow_naming && GetWindowThreadProcessId(w, NULL) == GetCurrentThreadId() ? ow_naming : 'w';
}

static HWND ow_at(char n)
{
    int i;
    for (i = ow_count; i-- > 0;)
        if (ow_known[i].n == n) return ow_known[i].w;
    return NULL;
}

static LRESULT CALLBACK ow_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    int kinds = ow_on ? ow_kinds : 0;
    char n = ow_name(w);
    RECT r = {0, 0, 0, 0};
    if (kinds & OW_WHERE) {
        if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) ow_note(" %c:%x(%x)", n, m, ((WINDOWPOS *)lp)->flags);
        if (m == WM_SHOWWINDOW) ow_note(" %c:%x=%d", n, m, (int)wp);
        if (m == WM_NCCALCSIZE || m == WM_MOVE || m == WM_SIZE || m == WM_CHILDACTIVATE) ow_note(" %c:%x", n, m);
    }
    if (kinds & OW_ACTIVE) {
        if (m == WM_NCACTIVATE) ow_note(" %c:%x=%d", n, m, (int)wp);
        if (m == WM_ACTIVATE) ow_note(" %c:%x=%x,%c", n, m, (unsigned)wp, ow_name((HWND)lp));
        if (m == WM_ACTIVATEAPP)
            ow_note(" %c:%x=%d,%s", n, m, (int)wp, lp == 0 ? "0" : (DWORD)lp == ow_main_id ? "main" : (DWORD)lp == ow_other_id ? "other" : "else");
        if (m == WM_SETFOCUS || m == WM_KILLFOCUS) ow_note(" %c:%x=%c", n, m, ow_name((HWND)wp));
        if (m == WM_CAPTURECHANGED) ow_note(" %c:%x", n, m);
    }
    if (kinds & OW_PAINT) {
        if (m == WM_SYNCPAINT) ow_note(" %c:%x=%x,%x/%lx", n, m, (unsigned)wp, (unsigned)lp, InSendMessageEx(NULL));
        if (m == WM_NCPAINT) ow_note(" %c:%x=%s", n, m, wp == 1 ? "1" : "r");
        if (m == WM_ERASEBKGND) {
            int kind = GetClipBox((HDC)wp, &r);
            ow_note(" %c:%x=%ld,%ld,%ld,%ld", n, m, r.left, r.top, r.right, r.bottom);
            if (kinds & OW_CLIP) ow_note("/%d", kind);
        }
        if (m == WM_PAINT) ow_note(" %c:%x", n, m);
    }
    if (m == WM_SYNCPAINT && ow_eat) return 0;
    /* WM_PAINT 里不 BeginPaint 的：只 ValidateRect、什么也不做、说了边框也不画；头几回这样，以后照常，免得停不下来 */
    if (m == WM_PAINT && kinds && ow_careless) {
        if (++ow_paints < 6) {
            if (ow_careless == 1) ValidateRect(w, NULL);
            if (ow_careless == 3) RedrawWindow(w, NULL, NULL, RDW_VALIDATE | RDW_NOFRAME | RDW_NOERASE);
            return 0;
        }
    }
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        BeginPaint(w, &ps);
        if (kinds & OW_PAINT) ow_note("[%d:%ld,%ld,%ld,%ld]", ps.fErase, ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom);
        EndPaint(w, &ps);
        return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void ow_pump(DWORD ms)
{
    DWORD end = GetTickCount() + ms, now;
    MSG m;
    for (;;) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
        now = GetTickCount();
        if ((LONG)(end - now) <= 0) return;
        MsgWaitForMultipleObjects(0, NULL, FALSE, end - now, QS_ALLINPUT);
    }
}

/* 等 `h`，只做别的线程发来的消息；投递的、换前台、WM_PAINT 都留着 */
static void ow_wait(HANDLE h)
{
    MSG m;
    while (WaitForSingleObject(h, 2) == WAIT_TIMEOUT) PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
}

static LONG_PTR ow_j_pump(void) { ow_pump(4); return 0; }
static LONG_PTR ow_j_exit(void) { return 0; }

static DWORD CALLBACK ow_thread(void *p)
{
    MSG m;
    (void)p;
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    SetEvent(ow_done);
    for (;;) {
        ow_job job;
        ow_wait(ow_go);
        job = ow_now;
        SetLastError(0xbeef);
        ow_result = job();
        ow_error = GetLastError();
        SetEvent(ow_done);
        if (job == ow_j_exit) return 0;
    }
}

/* 请另一条线程做一件事，做完才回来 */
static void ow_ask(ow_job job)
{
    ow_now = job;
    SetEvent(ow_go);
    ow_wait(ow_done);
}

/* 两条线程都取一会儿消息，来回两趟：一边取着引出来的，另一边也做完 */
static void ow_settle(void)
{
    int i;
    for (i = 0; i < 2; i++) { ow_pump(4); ow_ask(ow_j_pump); }
}

static HWND ow_make(char n, DWORD style, int x, int y, int cx, int cy, HWND parent)
{
    HWND w;
    ow_naming = n;
    w = CreateWindowExW(0, L"probe outside", L"", style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
    ow_naming = 0;
    ow_known[ow_count].w = w;
    ow_known[ow_count++].n = n;
    return w;
}

static void ow_kill(char n)
{
    int i;
    HWND w = ow_at(n);
    DestroyWindow(w);
    for (i = 0; i < ow_count; i++)
        if (ow_known[i].w == w) { ow_known[i] = ow_known[--ow_count]; break; }
}

static void ow_front(char n)
{
    ow_on = 0;
    ow_settle();
    SetForegroundWindow(ow_at(n));
    ow_settle();
}

static void ow_order(char *out)
{
    HWND w;
    int n = 0;
    for (w = GetTopWindow(NULL); w && n < 20; w = GetWindow(w, GW_HWNDNEXT)) {
        char c = ow_name(w);
        if (c == 'w') continue;
        out[n++] = c;
        if (GetWindowLongW(w, GWL_EXSTYLE) & WS_EX_TOPMOST) out[n++] = '^';
    }
    out[n] = 0;
}

static char ow_mine[60];
static LONG_PTR ow_j_state(void)
{
    sprintf(ow_mine, "%c%c%c", ow_name(GetActiveWindow()), ow_name(GetFocus()), ow_name(GetCapture()));
    return 0;
}

/* 一题：`there` 是另一条线程来做。答案：两条线程收到的，答的、错误码，各自的活动窗口、焦点、抓着鼠标的，前台，次序 */
static void ow_try(const char *name, int kinds, int there, ow_job job)
{
    char order[48], here[8];
    LONG_PTR result;
    DWORD error;
    int i;
    ow_on = 0;
    ow_settle();
    ow_seen[0][0] = ow_seen[1][0] = 0;
    ow_kinds = kinds;
    ow_on = 1;
    if (there) { ow_ask(job); result = ow_result; error = ow_error; }
    else { SetLastError(0xbeef); result = job(); error = GetLastError(); }
    for (i = 0; i < 2; i++)
        if (!(kinds & OW_ANY)) strcat(ow_seen[i], " ;");
    ow_settle();
    ow_on = 0;
    ow_ask(ow_j_state);
    sprintf(here, "%c%c%c", ow_name(GetActiveWindow()), ow_name(GetFocus()), ow_name(GetCapture()));
    ow_order(order);
    printf("Window/out_%s\tmain%s other%s ret=%d error=%lx main=%s other=%s front=%c order=%s\n", name, ow_seen[0], ow_seen[1], (int)result,
           (unsigned long)(result ? 0 : error), here, ow_mine, ow_name(GetForegroundWindow()), order);
}

#define OW_POS(name, w, after, x, y, cx, cy, flags) \
    static LONG_PTR name(void) { return SetWindowPos(ow_at(w), after, x, y, cx, cy, flags); }
#define OW_QUIET (SWP_NOZORDER | SWP_NOACTIVATE)

OW_POS(ow_j_small, '2', NULL, 0, 0, 200, 180, SWP_NOMOVE | OW_QUIET)
OW_POS(ow_j_big, '2', NULL, 0, 0, 230, 220, SWP_NOMOVE | OW_QUIET)
OW_POS(ow_j_deferred, '2', NULL, 0, 0, 240, 230, SWP_NOMOVE | OW_QUIET | SWP_DEFERERASE)
OW_POS(ow_j_no_redraw, '2', NULL, 0, 0, 250, 240, SWP_NOMOVE | OW_QUIET | SWP_NOREDRAW)
OW_POS(ow_j_frame, '2', NULL, 0, 0, 0, 0, OW_SAME | OW_QUIET | SWP_FRAMECHANGED)
OW_POS(ow_j_frame_deferred, '2', NULL, 0, 0, 0, 0, OW_SAME | OW_QUIET | SWP_FRAMECHANGED | SWP_DEFERERASE)
OW_POS(ow_j_child, 'c', HWND_TOP, 7, 8, 60, 25, 0)
OW_POS(ow_j_child_grow, 'c', HWND_TOP, 3, 4, 80, 40, SWP_DEFERERASE)
OW_POS(ow_j_child_same, 'c', HWND_TOP, 0, 0, 0, 0, OW_SAME)
OW_POS(ow_j_topmost, '2', HWND_TOPMOST, 0, 0, 0, 0, OW_SAME)
OW_POS(ow_j_notopmost, '2', HWND_NOTOPMOST, 0, 0, 0, 0, OW_SAME)
OW_POS(ow_j_topmost_na, '2', HWND_TOPMOST, 0, 0, 0, 0, OW_SAME | SWP_NOACTIVATE)
OW_POS(ow_j_notopmost_na, '2', HWND_NOTOPMOST, 0, 0, 0, 0, OW_SAME | SWP_NOACTIVATE)
OW_POS(ow_j_top_na, '2', HWND_TOP, 0, 0, 0, 0, OW_SAME | SWP_NOACTIVATE)
OW_POS(ow_j_bottom_na, '2', HWND_BOTTOM, 0, 0, 0, 0, OW_SAME | SWP_NOACTIVATE)
OW_POS(ow_j_after_na, '2', ow_at('1'), 0, 0, 0, 0, OW_SAME | SWP_NOACTIVATE)
OW_POS(ow_j_top_move, '2', HWND_TOP, 131, 22, 0, 0, SWP_NOSIZE)
OW_POS(ow_j_async_move, '2', NULL, 133, 24, 0, 0, SWP_NOSIZE | OW_QUIET | SWP_ASYNCWINDOWPOS)
OW_POS(ow_j_bottom, '2', HWND_BOTTOM, 0, 0, 0, 0, OW_SAME)
OW_POS(ow_j_top, '2', HWND_TOP, 0, 0, 0, 0, OW_SAME)
OW_POS(ow_j_hide_active, '2', NULL, 0, 0, 0, 0, OW_SAME | SWP_NOZORDER | SWP_HIDEWINDOW)
OW_POS(ow_j_popup_bottom, 'p', HWND_BOTTOM, 0, 0, 0, 0, OW_SAME | SWP_NOACTIVATE)
OW_POS(ow_j_x_top, 'x', HWND_TOP, 0, 0, 0, 0, OW_SAME)
OW_POS(ow_j_x_top_na, 'x', HWND_TOP, 0, 0, 0, 0, OW_SAME | SWP_NOACTIVATE)

static LONG_PTR ow_j_hide(void) { return ShowWindow(ow_at('2'), SW_HIDE); }
static LONG_PTR ow_j_show(void) { return 1 + ShowWindow(ow_at('2'), SW_SHOW); }
static LONG_PTR ow_j_show_na(void) { return 1 + ShowWindow(ow_at('2'), SW_SHOWNA); }
static LONG_PTR ow_j_show_noactivate(void) { return 1 + ShowWindow(ow_at('2'), SW_SHOWNOACTIVATE); }
static LONG_PTR ow_j_popup_in(void) { return SetParent(ow_at('p'), ow_at('1')) != NULL; }
static LONG_PTR ow_j_popup_out(void) { return SetParent(ow_at('p'), NULL) != NULL; }
static LONG_PTR ow_j_popup_focus(void) { return SetFocus(ow_at('p')) != NULL; }
static LONG_PTR ow_j_sync(void) { return SendMessageW(ow_at('2'), WM_SYNCPAINT, 4, 0); }
static LONG_PTR ow_j_sync_part(void)
{
    RECT r = {5, 5, 25, 25};
    InvalidateRect(ow_at('2'), &r, TRUE);
    return ow_j_sync();
}
static LONG_PTR ow_j_rect_erase(void)
{
    RECT r = {10, 5, 50, 45}, got = {0, 0, 0, 0};
    BOOL any;
    InvalidateRect(ow_at('2'), &r, TRUE);
    any = GetUpdateRect(ow_at('2'), &got, TRUE);
    ow_note(" got=%ld,%ld,%ld,%ld", got.left, got.top, got.right, got.bottom);
    return any;
}
static LONG_PTR ow_j_erase_now(void)
{
    RECT r = {10, 5, 50, 45};
    InvalidateRect(ow_at('2'), &r, TRUE);
    return RedrawWindow(ow_at('2'), NULL, NULL, RDW_ERASENOW);
}
static void ow_owed(const char *name)
{
    RECT got = {0, 0, 0, 0};
    BOOL any = GetUpdateRect(ow_at('2'), &got, FALSE);
    ow_note(" %s=%d:%ld,%ld,%ld,%ld", name, any, got.left, got.top, got.right, got.bottom);
}
static LONG_PTR ow_j_valid(void)
{
    ow_ask(ow_j_big);
    ow_owed("owed");
    ValidateRect(ow_at('2'), NULL);
    ow_owed("valid");
    return UpdateWindow(ow_at('2'));
}
static LONG_PTR ow_j_valid_part(void)
{
    RECT r = {1, 2, 9, 12};
    ow_ask(ow_j_big);
    /* 先问一句再去掉：吃掉 WM_SYNCPAINT 以后没问过的，真 Windows 连头一回 ValidateRect 都不算 */
    ow_owed("owed");
    ValidateRect(ow_at('2'), NULL);
    InvalidateRect(ow_at('2'), &r, FALSE);
    ow_owed("part");
    return UpdateWindow(ow_at('2'));
}
static LONG_PTR ow_j_corner(void)
{
    RECT r = {0, 0, 9, 12};
    RedrawWindow(ow_at('2'), NULL, NULL, RDW_INVALIDATE | RDW_FRAME | RDW_ERASE);
    ValidateRect(ow_at('2'), &r);
    ow_owed("owed");
    return UpdateWindow(ow_at('2'));
}
static LONG_PTR ow_j_redraw(void) { return RedrawWindow(ow_at('2'), NULL, NULL, RDW_INVALIDATE | RDW_FRAME | RDW_ERASE); }

/* 别的线程摆了 2，画在哪、什么时候画 */
static void ow_painting(void)
{
    ow_front('1');
    ow_try("far_size", OW_WHERE | OW_PAINT, 1, ow_j_big);
    ow_ask(ow_j_small);
    ow_eat = 1;
    ow_try("eat_size", OW_PAINT, 1, ow_j_big);
    ow_ask(ow_j_hide);
    ow_try("eat_show", OW_PAINT, 1, ow_j_show_na);
    ow_ask(ow_j_small);
    ow_try("valid_keeps_frame", OW_PAINT, 0, ow_j_valid);
    ow_ask(ow_j_small);
    ow_try("valid_part", OW_PAINT, 0, ow_j_valid_part);
    ow_try("redraw_corner", OW_PAINT, 0, ow_j_corner);
    for (ow_careless = 1; ow_careless < 4; ow_careless++) {
        static const char *const names[] = {"paint_only_valid", "paint_nothing", "paint_no_frame"};
        ow_ask(ow_j_small);
        ow_paints = 0;
        ow_try(names[ow_careless - 1], OW_PAINT, 1, ow_j_big);
        ow_paints = 0;
        ow_try(ow_careless == 1 ? "redraw_only_valid" : ow_careless == 2 ? "redraw_nothing" : "redraw_no_frame", OW_PAINT, 0, ow_j_redraw);
    }
    ow_careless = 0;
    ow_eat = 0;
    ow_ask(ow_j_small);
    ow_try("far_deferred", OW_WHERE | OW_PAINT, 1, ow_j_deferred);
    ow_try("far_frame", OW_WHERE | OW_PAINT, 1, ow_j_frame);
    ow_try("here_frame", OW_WHERE | OW_PAINT, 0, ow_j_frame);
    ow_try("far_frame_deferred", OW_WHERE | OW_PAINT, 1, ow_j_frame_deferred);
    ow_j_small();
    ow_try("exposed_strips", OW_PAINT | OW_CLIP, 0, ow_j_big);
    ow_j_small();
    ow_try("here_deferred", OW_WHERE | OW_PAINT, 0, ow_j_deferred);
    ow_try("size_noredraw", OW_WHERE | OW_PAINT, 1, ow_j_no_redraw);
    ow_j_small();
    ow_try("size_noredraw_here", OW_WHERE | OW_PAINT, 0, ow_j_no_redraw);
    ow_j_small();
    ow_try("sync_clean", OW_PAINT, 0, ow_j_sync);
    ow_try("sync_part", OW_PAINT, 0, ow_j_sync_part);
    ow_try("rect_erase", OW_PAINT, 0, ow_j_rect_erase);
    ow_try("erasenow", OW_PAINT, 0, ow_j_erase_now);
    ow_make('c', WS_CHILD | WS_VISIBLE, 5, 5, 50, 20, ow_at('2'));
    ow_try("far_child", OW_WHERE | OW_PAINT, 1, ow_j_child);
    ow_try("far_child_deferred", OW_WHERE | OW_PAINT, 1, ow_j_child_grow);
    ow_try("child_again", OW_WHERE, 0, ow_j_child_same);
    ow_try("child_again_far", OW_WHERE, 1, ow_j_child_same);
    ow_kill('c');
}

/* 别的线程请的 Z 序、置顶、激活不激活 */
static void ow_placing(void)
{
    ow_front('1');
    ow_try("topmost", OW_WHERE | OW_ACTIVE, 1, ow_j_topmost);
    ow_try("notopmost", OW_WHERE | OW_ACTIVE, 1, ow_j_notopmost);
    ow_front('1');
    ow_try("topmost_na", OW_WHERE | OW_ACTIVE, 1, ow_j_topmost_na);
    ow_try("notopmost_na", OW_WHERE | OW_ACTIVE, 1, ow_j_notopmost_na);
    ow_try("bottom", OW_WHERE | OW_ACTIVE, 1, ow_j_bottom_na);
    ow_try("top", OW_WHERE | OW_ACTIVE, 1, ow_j_top_na);
    ow_try("after", OW_WHERE | OW_ACTIVE, 1, ow_j_after_na);
    ow_try("top_active", OW_ACTIVE, 1, ow_j_top);
    ow_try("top_active_again", OW_ACTIVE, 1, ow_j_top);
    ow_try("top_move", OW_WHERE | OW_ACTIVE, 1, ow_j_top_move);
    ow_try("async_move", OW_WHERE | OW_ACTIVE | OW_PAINT, 1, ow_j_async_move);
    ow_ask(ow_j_hide);
    ow_front('1');
    ow_try("show_noactivate", OW_WHERE | OW_ACTIVE, 1, ow_j_show_noactivate);
    ow_try("hide", OW_WHERE | OW_ACTIVE, 1, ow_j_hide);
    ow_try("show_na", OW_ACTIVE, 1, ow_j_show_na);
    ow_front('1');
    ow_try("bottom_active", OW_ACTIVE, 0, ow_j_bottom);
    ow_front('1');
    ow_try("hide_active", OW_ACTIVE, 0, ow_j_hide_active);
    ow_j_show_na();
}

/* 弹窗换进别的窗口、换回来；几个弹窗里的一个摆到最下面 */
static void ow_popups(void)
{
    ow_make('p', WS_POPUP | WS_VISIBLE, 60, 60, 80, 60, NULL);
    ow_front('p');
    ow_try("popup_in", OW_WHERE | OW_ACTIVE, 1, ow_j_popup_in);
    ow_try("popup_out", OW_ACTIVE, 1, ow_j_popup_out);
    ow_front('2');
    ow_try("popup_in_here", OW_ACTIVE, 0, ow_j_popup_in);
    ow_front('2');
    ow_try("popup_in_active", OW_ACTIVE, 0, ow_j_popup_focus);
    ow_kill('p');
    ow_make('p', WS_POPUP | WS_VISIBLE, 60, 60, 80, 60, ow_at('2'));
    ow_make('r', WS_POPUP | WS_VISIBLE, 70, 60, 80, 60, ow_at('2'));
    ow_front('1');
    ow_try("popup_bottom", OW_ACTIVE, 0, ow_j_popup_bottom);
    ow_try("popup_top", OW_ACTIVE, 1, ow_j_top_na);
    ow_kill('r');
    ow_kill('p');
}

/* 不认的标志一位一位问：SetWindowPos、DeferWindowPos 答几、错误码 */
static void ow_bits(void)
{
    HWND gone = ow_make('g', WS_POPUP, 0, 0, 10, 10, NULL);
    DWORD e;
    int bit, ok;
    ow_kill('g');
    printf("Window/out_bits\t");
    for (bit = 10; bit < 32; bit++) {
        HDWP h = BeginDeferWindowPos(1), next;
        SetLastError(0xbeef);
        ok = SetWindowPos(ow_at('2'), NULL, 0, 0, 0, 0, OW_SAME | OW_QUIET | 1u << bit);
        e = GetLastError();
        printf(" %d:%lx", bit, ok ? 1UL : (unsigned long)e);
        SetLastError(0xbeef);
        next = DeferWindowPos(h, ow_at('2'), NULL, 0, 0, 0, 0, OW_SAME | OW_QUIET | 1u << bit);
        e = GetLastError();
        printf("/%lx", next ? 1UL : (unsigned long)e);
        EndDeferWindowPos(next ? next : h);
    }
    ow_pump(10);
    SetLastError(0xbeef);
    ok = SetWindowPos(gone, NULL, 0, 0, 0, 0, OW_SAME | OW_QUIET | 0x40000000);
    printf(" gone=%d,%lx\n", ok, (unsigned long)GetLastError());
    SetLastError(0xbeef);
    ok = SetWindowPos(ow_at('2'), gone, 0, 0, 0, 0, OW_SAME | OW_QUIET);
    printf("Window/out_after_gone_nozorder\tret=%d error=%lx", ok, (unsigned long)GetLastError());
    SetLastError(0xbeef);
    ok = SetWindowPos(ow_at('2'), gone, 0, 0, 0, 0, OW_SAME | SWP_NOACTIVATE);
    printf(" zorder=%d,%lx\n", ok, (unsigned long)GetLastError());
}

static HWND ow_which;
static HWND ow_after;
static UINT ow_flags;
static int ow_dx, ow_dcx;
static LONG_PTR ow_j_nosend(void)
{
    RECT r;
    POINT at;
    GetWindowRect(ow_which, &r);
    at.x = r.left; at.y = r.top;
    if (GetAncestor(ow_which, GA_PARENT) != GetDesktopWindow()) ScreenToClient(GetAncestor(ow_which, GA_PARENT), &at);
    return SetWindowPos(ow_which, ow_after, at.x + ow_dx, at.y, r.right - r.left + ow_dcx, r.bottom - r.top, ow_flags | SWP_NOSENDCHANGING);
}
/* 主线程先不理它：40 毫秒以内回来的是不用等的 */
static void ow_nosend(const char *name, HWND w, HWND after, int dx, int dcx, UINT flags)
{
    int waited;
    ow_settle();
    ow_which = w; ow_after = after; ow_dx = dx; ow_dcx = dcx; ow_flags = flags;
    ow_now = ow_j_nosend;
    SetEvent(ow_go);
    waited = WaitForSingleObject(ow_done, 40) == WAIT_TIMEOUT;
    if (waited) ow_wait(ow_done);
    printf(" %s=%s,%d", name, waited ? "waits" : "returns", (int)ow_result);
}
static void ow_no_waiting(void)
{
    HWND two = ow_at('2'), hidden = ow_make('h', WS_POPUP, 40, 40, 50, 50, NULL);
    HWND kid = ow_make('c', WS_CHILD | WS_VISIBLE, 5, 5, 50, 20, two);
    printf("Window/out_nosend_top\t");
    ow_nosend("same", two, NULL, 0, 0, OW_SAME | OW_QUIET);
    ow_nosend("active", two, NULL, 0, 0, OW_SAME | SWP_NOZORDER);
    ow_nosend("rect", two, NULL, 0, 0, OW_QUIET);
    ow_nosend("moved", two, NULL, 3, 0, OW_QUIET | SWP_NOSIZE);
    ow_nosend("sized", two, NULL, 0, 3, OW_QUIET | SWP_NOMOVE);
    ow_nosend("shown", two, NULL, 0, 0, OW_SAME | OW_QUIET | SWP_SHOWWINDOW);
    ow_nosend("frame", two, NULL, 0, 0, OW_SAME | OW_QUIET | SWP_FRAMECHANGED);
    ow_nosend("notopmost", two, HWND_NOTOPMOST, 0, 0, OW_SAME | SWP_NOACTIVATE);
    ow_nosend("top", two, HWND_TOP, 0, 0, OW_SAME | SWP_NOACTIVATE);
    printf("\nWindow/out_nosend_other\t");
    ow_nosend("hidden", hidden, NULL, 0, 0, OW_SAME | OW_QUIET | SWP_HIDEWINDOW);
    ow_nosend("show", hidden, NULL, 0, 0, OW_SAME | OW_QUIET | SWP_SHOWWINDOW);
    ow_nosend("hide", hidden, NULL, 0, 0, OW_SAME | OW_QUIET | SWP_HIDEWINDOW);
    ow_nosend("child", kid, NULL, 0, 0, OW_QUIET);
    ow_nosend("child_moved", kid, NULL, 1, 0, OW_QUIET);
    ow_nosend("child_active", kid, NULL, 0, 0, OW_SAME | SWP_NOZORDER);
    printf("\n");
    ow_kill('c');
    ow_kill('h');
}

/* 新父窗口在轮到它换以前没了：看得见的 1、看不见的 0 */
static HWND ow_child, ow_parent;
static LONG_PTR ow_j_busy(void) { Sleep(120); return 0; }
static DWORD CALLBACK ow_reparent(void *p)
{
    HWND old;
    SetLastError(0xbeef);
    old = SetParent(ow_child, ow_parent);
    *(DWORD *)p = old ? 0 : GetLastError();
    return old != NULL;
}
static int ow_seeable;
static LONG_PTR ow_j_popup(void) { ow_child = CreateWindowExW(0, L"probe outside", L"", WS_POPUP | (ow_seeable ? WS_VISIBLE : 0), 90, 90, 60, 50, NULL, NULL, NULL, NULL); return 0; }
static LONG_PTR ow_j_unpopup(void) { return DestroyWindow(ow_child); }
static void ow_parent_gone(const char *name, int seeable)
{
    DWORD error = 0, old = 9, id;
    HANDLE t;
    ow_seeable = seeable;
    ow_ask(ow_j_popup);
    ow_parent = CreateWindowExW(0, L"probe outside", L"", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
    ow_settle();
    ow_now = ow_j_busy;
    SetEvent(ow_go);
    Sleep(20);
    t = CreateThread(NULL, 0, ow_reparent, &error, 0, &id);
    Sleep(40);
    DestroyWindow(ow_parent);
    ow_wait(ow_done);
    ow_wait(t);
    GetExitCodeThread(t, &old);
    CloseHandle(t);
    ow_settle();
    printf("Window/out_%s\told=%lu error=%lx alive=%d visible=%d desktop=%d\n", name, (unsigned long)old, (unsigned long)error, IsWindow(ow_child) != 0,
           IsWindowVisible(ow_child) != 0, GetAncestor(ow_child, GA_PARENT) == GetDesktopWindow());
    ow_ask(ow_j_unpopup);
}

/* 前台在主线程的 1 上，另一条线程建、激活、藏、毁自己的窗口 */
static LONG_PTR ow_j_make_x(void) { return ow_make('x', WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 40, 150, 150, NULL) != NULL; }
static LONG_PTR ow_j_make_y(void) { return ow_make('y', WS_OVERLAPPEDWINDOW | WS_VISIBLE, 220, 60, 150, 150, NULL) != NULL; }
static LONG_PTR ow_j_active_x(void) { return ow_name(SetActiveWindow(ow_at('x'))); }
static LONG_PTR ow_j_active_y(void) { return ow_name(SetActiveWindow(ow_at('y'))); }
static LONG_PTR ow_j_focus_x(void) { return ow_name(SetFocus(ow_at('x'))); }
static LONG_PTR ow_j_hide_x(void) { return ShowWindow(ow_at('x'), SW_HIDE); }
static LONG_PTR ow_j_show_x(void) { return 1 + ShowWindow(ow_at('x'), SW_SHOW); }
static LONG_PTR ow_j_kill_x(void) { ow_kill('x'); return 1; }
static LONG_PTR ow_j_kill_y(void) { ow_kill('y'); return 1; }
static LONG_PTR ow_j_front_x(void) { return SetForegroundWindow(ow_at('x')); }
static LONG_PTR ow_j_front_1(void) { return SetForegroundWindow(ow_at('1')); }
static LONG_PTR ow_j_capture_x(void) { SetCapture(ow_at('x')); return GetCapture() == ow_at('x'); }
static LONG_PTR ow_j_release(void) { return ReleaseCapture(); }
/* 只取发来的消息、只等发来的：换了前台还没做，活动窗口还是原来的；等 QS_SENDMESSAGE 醒不醒（醒几回） */
static LONG_PTR ow_j_late(void)
{
    MSG m;
    int i, woken = 0;
    for (i = 0; i < 5; i++) {
        PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
        woken += MsgWaitForMultipleObjects(0, NULL, FALSE, 10, QS_SENDMESSAGE) != WAIT_TIMEOUT;
    }
    ow_note(" active=%c woken=%s", ow_name(GetActiveWindow()), woken == 0 ? "never" : woken == 5 ? "always" : "some");
    return 1;
}
static LONG_PTR ow_j_front_late(void) { ow_j_front_1(); ow_ask(ow_j_late); return 1; }

static void ow_background(void)
{
    /* 另一条线程先到前台来过一回，再把前台拿走：以后它激活自己的窗口就不到前台了（ow_first 问那一回） */
    ow_front('1');
    ow_ask(ow_j_make_x);
    ow_front('1');
    ow_ask(ow_j_kill_x);
    ow_front('1');
    /* 前面到没到过前台，1、2 谁在上面不一样：摆成 1 在上面 */
    SetWindowPos(ow_at('1'), HWND_TOP, 0, 0, 0, 0, OW_SAME);
    ow_try("back_make", OW_ACTIVE, 1, ow_j_make_x);
    ow_try("back_make_two", OW_ACTIVE, 1, ow_j_make_y);
    ow_try("back_active", OW_ACTIVE, 1, ow_j_active_x);
    ow_try("back_active_back", OW_ACTIVE, 1, ow_j_active_y);
    ow_try("back_focus", OW_ACTIVE, 1, ow_j_focus_x);
    ow_try("back_top_na", OW_ACTIVE, 1, ow_j_x_top_na);
    ow_try("back_hide", OW_ACTIVE, 1, ow_j_hide_x);
    ow_try("back_show", OW_ACTIVE, 1, ow_j_show_x);
    ow_try("back_front", OW_ACTIVE, 0, ow_j_front_x);
    ow_ask(ow_j_capture_x);
    ow_try("front_capture", OW_ACTIVE, 0, ow_j_front_1);
    ow_ask(ow_j_release);
    ow_try("back_active_again", OW_ACTIVE, 1, ow_j_active_x);
    ow_try("front_places", OW_ACTIVE, 0, ow_j_x_top);
    ow_try("front_late", OW_ACTIVE, 0, ow_j_front_late);
    ow_ask(ow_j_active_x);
    ow_try("back_kill", OW_ACTIVE, 1, ow_j_kill_x);
    ow_ask(ow_j_kill_y);
}

/* 主人在主线程上的弹窗 m、AttachThreadInput：两条线程合用活动窗口、焦点、抓着的鼠标 */
static LONG_PTR ow_j_make_m(void) { return ow_make('m', WS_POPUP, 80, 80, 60, 60, ow_at('1')) != NULL; }
static LONG_PTR ow_j_kill_m(void) { ow_kill('m'); return 1; }
static LONG_PTR ow_j_active_2(void) { return ow_name(SetActiveWindow(ow_at('2'))); }
static LONG_PTR ow_j_focus_1(void) { return ow_name(SetFocus(ow_at('1'))); }
static LONG_PTR ow_j_attach(void) { return AttachThreadInput(ow_other_id, ow_main_id, TRUE); }
static LONG_PTR ow_j_attach_back(void) { return AttachThreadInput(ow_main_id, ow_other_id, TRUE); }
static LONG_PTR ow_j_detach(void) { return AttachThreadInput(ow_other_id, ow_main_id, FALSE); }
static LONG_PTR ow_j_detach_back(void) { return AttachThreadInput(ow_main_id, ow_other_id, FALSE); }
static LONG_PTR ow_j_capture_1(void) { SetCapture(ow_at('1')); return GetCapture() == ow_at('1'); }

static void ow_linked(void)
{
    BOOL own, none, off;
    DWORD e_own, e_none, e_off;
    SetLastError(0xbeef); own = AttachThreadInput(ow_main_id, ow_main_id, TRUE); e_own = GetLastError();
    SetLastError(0xbeef); none = AttachThreadInput(ow_main_id, 2, TRUE); e_none = GetLastError();
    SetLastError(0xbeef); off = AttachThreadInput(ow_main_id, ow_other_id, FALSE); e_off = GetLastError();
    printf("Window/out_link_bad\tself=%d,%lx nobody=%d,%lx not_linked=%d,%lx\n", own, (unsigned long)e_own, none, (unsigned long)e_none, off, (unsigned long)e_off);
    ow_front('1');
    ow_try("link_none_active", OW_ACTIVE, 1, ow_j_active_2);
    ow_try("link_none_focus", OW_ACTIVE, 1, ow_j_focus_1);
    ow_try("link_owner", OW_ACTIVE, 1, ow_j_make_m);
    ow_try("link_top", OW_ACTIVE, 1, ow_j_top);
    ow_try("link_focus", OW_ACTIVE, 1, ow_j_focus_1);
    ow_try("link_active", OW_ACTIVE, 1, ow_j_active_2);
    ow_try("link_hide", OW_ACTIVE, 1, ow_j_hide);
    ow_try("link_show", OW_ACTIVE, 1, ow_j_show);
    ow_try("link_gone", OW_ACTIVE, 1, ow_j_kill_m);
    ow_try("link_gone_active", OW_ACTIVE, 1, ow_j_active_2);

    ow_front('1');
    ow_try("link_attach", OW_ACTIVE, 1, ow_j_attach);
    ow_try("link_capture", OW_ACTIVE, 0, ow_j_capture_1);
    ow_try("link_twice", OW_ACTIVE, 0, ow_j_attach_back);
    ow_try("link_once_off", OW_ACTIVE, 1, ow_j_detach);
    ow_try("link_swapped", OW_ACTIVE, 0, ow_j_detach_back);
    ow_try("link_too_many", OW_ACTIVE, 0, ow_j_detach_back);
    ReleaseCapture();
    /* 两边都有活动窗口的：前台在主线程上、在另一条线程上 */
    ow_ask(ow_j_make_x);
    ow_front('1');
    ow_ask(ow_j_active_x);
    ow_try("link_both", OW_ACTIVE | OW_ANY, 1, ow_j_attach);
    ow_try("link_both_off", OW_ACTIVE, 1, ow_j_detach);
    ow_front('1');
    ow_ask(ow_j_active_x);
    ow_j_front_x();
    ow_try("link_behind", OW_ACTIVE, 1, ow_j_attach);
    ow_try("link_behind_off", OW_ACTIVE, 1, ow_j_detach);
    ow_ask(ow_j_kill_x);
}

static HANDLE ow_worker;
/* 另一条线程换一条新的：线程没抢过前台的，头一回激活自己的窗口能到前台 */
static void ow_renew(void)
{
    ow_on = 0;
    ow_ask(ow_j_exit);
    WaitForSingleObject(ow_worker, 5000);
    CloseHandle(ow_worker);
    ow_worker = CreateThread(NULL, 0, ow_thread, NULL, 0, &ow_other_id);
    WaitForSingleObject(ow_done, 5000);
    ow_front('1');
}
static LONG_PTR ow_j_make_x_na(void)
{
    ow_make('x', WS_OVERLAPPEDWINDOW, 200, 40, 150, 150, NULL);
    return 1 + ShowWindow(ow_at('x'), SW_SHOWNA);
}
static LONG_PTR ow_j_least_x(void) { return ShowWindow(ow_at('x'), SW_MINIMIZE); }
static LONG_PTR ow_j_restore_x(void) { return ShowWindow(ow_at('x'), SW_RESTORE); }
static LONG_PTR ow_j_x_bottom_na(void) { return SetWindowPos(ow_at('x'), HWND_BOTTOM, 0, 0, 0, 0, OW_SAME | SWP_NOACTIVATE); }

/* 又一条线程：建个看得见的弹窗，到了前台，马上毁掉；答到没到前台 */
static DWORD CALLBACK ow_third(void *p)
{
    HWND w = CreateWindowExW(0, L"probe outside", L"", WS_POPUP | WS_VISIBLE, 90, 90, 60, 50, NULL, NULL, NULL, NULL);
    (void)p;
    ow_pump(4);
    p = GetForegroundWindow() == w ? w : NULL;
    DestroyWindow(w);
    return p != NULL;
}
static LONG_PTR ow_j_third(void)
{
    DWORD came = 0;
    HANDLE t = CreateThread(NULL, 0, ow_third, NULL, 0, NULL);
    /* 什么都取：失去激活那件事还没做的线程，真 Windows 不给它 */
    while (MsgWaitForMultipleObjects(1, &t, FALSE, INFINITE, QS_ALLINPUT) != WAIT_OBJECT_0) ow_pump(0);
    GetExitCodeThread(t, &came);
    CloseHandle(t);
    return came;
}

static void ow_first(void)
{
    enum { ALL = OW_ACTIVE | OW_WHERE };
    /* 头一个窗口建出来就到前台；被 SetForegroundWindow 拿走以后，再激活就只在自己线程里 */
    ow_renew();
    ow_try("first_make", ALL, 1, ow_j_make_x);
    ow_front('1');
    ow_try("first_used", ALL, 1, ow_j_active_x);
    ow_ask(ow_j_kill_x);
    /* 不激活的显示不算；自己藏掉、最小化让出去的，还能要回来；别人把它换到前台的不算它用过 */
    ow_renew();
    ow_try("first_make_na", ALL, 1, ow_j_make_x_na);
    ow_ask(ow_j_x_bottom_na);
    ow_try("first_top_na", ALL, 1, ow_j_x_top_na);
    /* 前台窗口没了：给激活过的，不给 x，哪怕 x 在最上面 */
    ow_try("first_next", 0, 0, ow_j_third);
    ow_j_front_x();
    ow_front('1');
    ow_try("first_after_front", ALL, 1, ow_j_active_x);
    ow_try("first_hide", ALL, 1, ow_j_hide_x);
    ow_try("first_show", ALL, 1, ow_j_show_x);
    ow_try("first_least", ALL, 1, ow_j_least_x);
    ow_try("first_restore", ALL, 1, ow_j_restore_x);
    ow_front('1');
    ow_try("first_gone", ALL, 1, ow_j_active_x);
    ow_ask(ow_j_kill_x);
    /* 自己调 SetForegroundWindow 的用掉了；已经在前台再调一次 SetActiveWindow 的也用掉了 */
    ow_renew();
    ow_ask(ow_j_make_x_na);
    ow_ask(ow_j_front_x);
    ow_front('1');
    ow_try("first_own_front", OW_ACTIVE, 1, ow_j_active_x);
    ow_ask(ow_j_kill_x);
    ow_renew();
    ow_ask(ow_j_make_x_na);
    ow_j_front_x();
    ow_ask(ow_j_active_x);
    ow_front('1');
    ow_try("first_again", OW_ACTIVE, 1, ow_j_active_x);
    ow_ask(ow_j_kill_x);
}

static void ow_begin(void)
{
    WNDCLASSW c = {.lpfnWndProc = ow_proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"probe outside", .hbrBackground = (HBRUSH)(COLOR_WINDOW + 1)};
    RegisterClassW(&c);
    ow_main_id = GetCurrentThreadId();
    ow_go = CreateEventW(NULL, FALSE, FALSE, NULL);
    ow_done = CreateEventW(NULL, FALSE, FALSE, NULL);
    ow_worker = CreateThread(NULL, 0, ow_thread, NULL, 0, &ow_other_id);
    WaitForSingleObject(ow_done, 5000);
    ow_make('1', WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 200, NULL);
    ow_make('2', WS_OVERLAPPEDWINDOW | WS_VISIBLE, 130, 20, 200, 180, NULL);
}

static void ow_end(void)
{
    ow_on = 0;
    ow_ask(ow_j_exit);
    WaitForSingleObject(ow_worker, 5000);
    CloseHandle(ow_worker);
    ow_kill('2');
    ow_kill('1');
    ow_count = 0;
    CloseHandle(ow_go);
    CloseHandle(ow_done);
    UnregisterClassW(L"probe outside", GetModuleHandleW(NULL));
}

/* 还没声明 DPI 感知：换父窗口的 WINDOWPOS 不带 SWP_FRAMECHANGED，不重算边框（声明了第二版的 `layout_parent` 带） */
static LONG_PTR ow_j_child_in(void) { return SetParent(ow_at('c'), ow_at('1')) != NULL; }
static void probe_outside_plain(void)
{
    ow_begin();
    ow_make('c', WS_CHILD, 5, 5, 50, 20, ow_at('2'));
    ow_try("reparent_plain", OW_WHERE, 0, ow_j_child_in);
    ow_make('p', WS_POPUP, 60, 60, 80, 60, NULL);
    ow_front('1');
    ow_try("reparent_plain_popup", OW_WHERE, 0, ow_j_popup_in);
    ow_try("reparent_plain_far", OW_WHERE, 1, ow_j_popup_out);
    ow_kill('p');
    ow_kill('c');
    ow_end();
}

/* 窗口题分三份跑，声明 DPI 感知的那几题在头一份：后两份自己声明一回第二版（SetParent 重不重算边框看它），声明过的再声明没有用 */
static void say_per_monitor(void)
{
    BOOL (WINAPI *set)(HANDLE) = (BOOL (WINAPI *)(HANDLE))(void (*)(void))GetProcAddress(GetModuleHandleW(L"user32"), "SetProcessDpiAwarenessContext");
    if (set) set((HANDLE)-4);
}

static void probe_outside(void)
{
    say_per_monitor();
    ow_begin();
    ow_painting();
    ow_placing();
    ow_popups();
    ow_bits();
    ow_no_waiting();
    ow_parent_gone("parent_gone", 1);
    ow_parent_gone("parent_gone_hidden", 0);
    ow_background();
    ow_linked();
    ow_first();
    ow_end();
}
