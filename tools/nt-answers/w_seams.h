/* SPDX-License-Identifier: MIT
 * 两条线程之间摆窗口、换前台（里程碑 M9）：前台那条线程、后台的线程请别的线程的窗口显示、摆放、最小化，换不换前台；换前台换到
 * 一半窗口没了；窗口过程里 ReplyMessage、ExitThread；别的线程拿一个带标题栏的窗口嵌进自己的窗口。
 * 文档「SetForegroundWindow」「SetWindowPos」「ShowWindow」「ShowWindowAsync」「ReplyMessage」「SetActiveWindow」「CBTProc」「SetParent」「ExitThread」。
 *
 * 1 是主线程的窗口（头一个前台），2、b 是第二条线程的，3 是主线程或者第三条线程的，p、k 是 2 的弹窗、子窗口。每个窗口收到的分开记，
 * 两条线程谁先谁后不写进答案；窗口在哪一层（SWP_NOZORDER 那一位、激活时提到最上面的那几条）也不写，写的是 top=谁；是不是不等着的（SWP_ASYNCWINDOWPOS）也不写。
 * 在错的线程上调了窗口过程的后面有 `!`。window.c 在 probe_owner() 以后调 probe_seams()，声明 DPI 感知以前调 probe_seams_plain()。 */
enum { SE_ACTIVE = 1, SE_PLACE = 2, SE_PAINT = 4, SE_TOP = 8, SE_ALL = SE_ACTIVE | SE_PLACE };
#define SE_STILL (SWP_NOMOVE | SWP_NOSIZE)
#define SE_GONE (-0x7777)

typedef struct {
    DWORD id;
    HANDLE thread, go, done;
    void (*volatile job)(void);
    volatile LONG quit;
} se_worker;

typedef LRESULT (*se_action)(HWND, WPARAM, LPARAM);

static se_worker se_t2, se_t3;
static DWORD se_main;
static HWND se_w[6]; /* 1 2 b 3 p k */
static const char se_names[] = "12b3pk";
static char se_seen[6][900], se_more[900];
static volatile LONG se_kinds;
static struct { HWND w; UINT m; volatile se_action act; } se_trap;
static volatile int se_command;
static volatile HWND se_victim;
static HHOOK se_hook;
static volatile int se_refuse;
static HWND se_spare;
static int se_fresh; /* 别的线程等 1 成了前台才开、没换过前台 */

static void se_vnote(char *to, size_t size, const char *format, va_list args)
{
    size_t n = strlen(to);
    if (n + 1 < size) vsnprintf(to + n, size - n, format, args);
}

static void se_put(char *to, size_t size, const char *format, ...)
{
    va_list args;
    va_start(args, format);
    se_vnote(to, size, format, args);
    va_end(args);
}

/* 主线程记的结果，跟在每个窗口收到的后面 */
static void se_note(const char *format, ...)
{
    va_list args;
    va_start(args, format);
    se_vnote(se_more, sizeof se_more, format, args);
    va_end(args);
}

static int se_index(HWND w)
{
    int i;
    for (i = 0; w && i < 6; i++)
        if (se_w[i] == w) return i;
    return -1;
}

static char se_name(HWND w)
{
    int i = se_index(w);
    return !w ? '0' : i < 0 ? '?' : IsWindow(w) ? se_names[i] : 'X';
}

static void se_got(HWND w, const char *format, ...)
{
    int i = se_index(w);
    va_list args;
    if (i < 0) return;
    va_start(args, format);
    se_vnote(se_seen[i], sizeof se_seen[i], format, args);
    va_end(args);
    if (GetWindowThreadProcessId(w, NULL) != GetCurrentThreadId()) se_put(se_seen[i], sizeof se_seen[i], "!");
}

static LRESULT CALLBACK se_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    LONG kinds = se_kinds;
    se_action act;
    if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) {
        UINT flags = ((WINDOWPOS *)lp)->flags & ~(SWP_NOZORDER | SWP_ASYNCWINDOWPOS);
        /* 0x40000000：本来就是活动窗口的又显示，w_owner.h 的 xact_show_active 看它 */
        if ((kinds & SE_PLACE) && (flags & ~(0x1800 | SWP_NOREDRAW)) != SE_STILL) se_got(w, " %x(%x)", m, flags & 0xbfffffff);
    }
    if ((kinds & SE_PLACE) && (m == WM_SHOWWINDOW || m == WM_SIZE)) se_got(w, " %x=%x", m, (unsigned)wp);
    if ((kinds & SE_PLACE) && (m == WM_NCCALCSIZE || m == WM_MOVE || m == WM_QUERYOPEN)) se_got(w, " %x", m);
    if ((kinds & SE_ACTIVE) && (m == WM_NCACTIVATE || m == WM_ACTIVATE || m == WM_ACTIVATEAPP)) se_got(w, " %x=%x", m, LOWORD(wp));
    if ((kinds & SE_ACTIVE) && (m == WM_SETFOCUS || m == WM_KILLFOCUS)) se_got(w, " %x", m);
    if ((kinds & SE_PAINT) && (m == WM_NCPAINT || m == WM_ERASEBKGND || m == WM_SYNCPAINT)) se_got(w, " %x", m);
    if (m == WM_KEYDOWN) se_got(w, " key");
    if (m == WM_APP) {
        se_got(w, " [in=%lx", InSendMessageEx(NULL));
        se_got(w, " reply=%d", ReplyMessage(5));
        se_got(w, " in=%lx]", InSendMessageEx(NULL));
    }
    act = se_trap.act;
    if (act && w == se_trap.w && m == se_trap.m) {
        LRESULT answer;
        se_trap.act = NULL;
        answer = act(w, wp, lp);
        if (answer != SE_GONE) return answer;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void se_pump(DWORD ms)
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

static DWORD WINAPI se_loop(void *p)
{
    se_worker *me = p;
    MSG m;
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    SetEvent(me->done);
    for (;;) {
        if (MsgWaitForMultipleObjects(1, &me->go, FALSE, INFINITE, QS_ALLINPUT) == WAIT_OBJECT_0) {
            if (me->quit) return 0;
            me->job();
            SetEvent(me->done);
        } else {
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        }
    }
}

static void se_start(se_worker *t)
{
    t->quit = 0;
    t->go = CreateEventW(NULL, FALSE, FALSE, NULL);
    t->done = CreateEventW(NULL, FALSE, FALSE, NULL);
    t->thread = CreateThread(NULL, 0, se_loop, t, 0, &t->id);
    WaitForSingleObject(t->done, 5000);
}

/* 主线程不取消息地等它做完 */
static void se_run(se_worker *t, void (*job)(void))
{
    t->job = job;
    SetEvent(t->go);
    if (WaitForSingleObject(t->done, 4000) != WAIT_OBJECT_0) se_note(" stuck");
}

/* 主线程一边取消息一边等 */
static BOOL se_until(HANDLE h, DWORD ms)
{
    DWORD end = GetTickCount() + ms, r;
    for (;;) {
        DWORD now = GetTickCount();
        r = MsgWaitForMultipleObjects(1, &h, FALSE, (LONG)(end - now) > 0 ? end - now : 0, QS_ALLINPUT);
        if (r != WAIT_OBJECT_0 + 1) return r == WAIT_OBJECT_0;
        se_pump(0);
    }
}

static void se_ask(se_worker *t, void (*job)(void))
{
    t->job = job;
    SetEvent(t->go);
    if (!se_until(t->done, 4000)) se_note(" stuck");
}

static void se_nothing(void) {}

/* 三条线程都把手上的做完 */
static void se_settle(void)
{
    int i;
    for (i = 0; i < 4; i++) {
        se_pump(i == 1 ? 10 : 0);
        if (se_t2.id) se_ask(&se_t2, se_nothing);
        if (se_t3.id) se_ask(&se_t3, se_nothing);
    }
    se_pump(0);
}

static HWND se_make(DWORD style, int x, HWND parent)
{
    return CreateWindowExW(0, L"KeainieSeams", L"seam", style, x, 60, 220, 160, parent, NULL, GetModuleHandleW(NULL), NULL);
}

static void se_make2_hidden(void) { se_w[1] = se_make(WS_OVERLAPPEDWINDOW, 320, NULL); }
static void se_make2(void) { se_make2_hidden(); ShowWindow(se_w[1], SW_SHOWNOACTIVATE); }
static void se_make2b(void) { se_w[2] = se_make(WS_OVERLAPPEDWINDOW, 420, NULL); ShowWindow(se_w[2], SW_SHOWNOACTIVATE); }
static void se_make3(void) { se_w[3] = se_make(WS_OVERLAPPEDWINDOW, 200, NULL); ShowWindow(se_w[3], SW_SHOWNOACTIVATE); }
static void se_make_popup(void) { se_w[4] = se_make(WS_POPUP | WS_CAPTION, 340, se_w[1]); ShowWindow(se_w[4], SW_SHOWNOACTIVATE); }
static void se_make_active_popup(void) { se_w[4] = se_make(WS_POPUP | WS_CAPTION, 340, se_w[1]); ShowWindow(se_w[4], SW_SHOW); }
static void se_front2(void) { SetForegroundWindow(se_w[1]); }
static void se_front2b(void) { SetForegroundWindow(se_w[2]); }
static void se_act2b(void) { SetActiveWindow(se_w[2]); }
static void se_hide2b(void) { ShowWindow(se_w[2], SW_HIDE); }
static void se_min2b(void) { ShowWindow(se_w[2], SW_MINIMIZE); }
static void se_active2(void) { SetActiveWindow(se_w[1]); }
static void se_show2(void) { ShowWindow(se_w[1], se_command); }
static void se_destroy2(void) { DestroyWindow(se_w[1]); }
static void se_destroy2b(void) { DestroyWindow(se_w[2]); }
static void se_new2b(void) { se_make2b(); SetForegroundWindow(se_w[2]); }
static void se_place2(void) { SetWindowPos(se_w[1], HWND_TOP, 330, 70, 240, 170, 0); }

static void se_destroy_mine(void)
{
    int i;
    for (i = 5; i >= 0; i--)
        if (IsWindow(se_w[i]) && GetWindowThreadProcessId(se_w[i], NULL) == GetCurrentThreadId()) DestroyWindow(se_w[i]);
}

/* 刚开的线程头一回激活自己的窗口，后台也换得动前台；换过一回、又被别的线程换走的，就只换它自己的活动窗口（seam_own_fresh、
 * seam_own_show）。所以先让它换一回：窗口建在自己手里，主线程把前台拿回来以后再销毁 */
static void se_spend(void)
{
    se_spare = se_make(WS_POPUP, 500, NULL);
    ShowWindow(se_spare, SW_SHOW);
}

static void se_spent(void) { DestroyWindow(se_spare); }

static void se_begin_worker(se_worker *t)
{
    se_start(t);
    if (se_fresh) return;
    se_ask(t, se_spend);
    SetForegroundWindow(se_w[0]);
    se_ask(t, se_spent);
}

/* 主线程的 1 是前台 */
static void se_begin(int workers)
{
    se_w[0] = se_make(WS_OVERLAPPEDWINDOW, 60, NULL);
    ShowWindow(se_w[0], SW_SHOW);
    SetForegroundWindow(se_w[0]);
    if (workers > 0) se_begin_worker(&se_t2);
    if (workers > 1) se_begin_worker(&se_t3);
}

static void se_watch(int kinds)
{
    se_settle();
    memset(se_seen, 0, sizeof se_seen);
    se_more[0] = 0;
    se_kinds = kinds;
}

static void se_key(void)
{
    INPUT i[2];
    memset(i, 0, sizeof i);
    i[0].type = i[1].type = INPUT_KEYBOARD;
    i[0].ki.wVk = i[1].ki.wVk = 'A';
    i[1].ki.dwFlags = KEYEVENTF_KEYUP;
    SendInput(2, i, sizeof(INPUT));
}

static void se_state(DWORD thread, const char *which)
{
    GUITHREADINFO g;
    memset(&g, 0, sizeof g);
    g.cbSize = sizeof g;
    GetGUIThreadInfo(thread, &g);
    printf(" %s=%c/%c", which, se_name(g.hwndActive), se_name(g.hwndFocus));
}

/* 打一行：前台、每条线程的活动窗口和焦点、谁在上面，每个窗口收到的，记下的结果；`key` 再打一个 A 看给谁 */
static void se_look(const char *name, int key)
{
    int i, kinds;
    se_settle();
    kinds = se_kinds;
    if (key) {
        se_kinds = 0;
        memset(se_seen, 0, sizeof se_seen);
        se_key();
        se_pump(60);
        se_settle();
    }
    printf("Window/seam_%s\tfront=%c", name, GetForegroundWindow() ? se_name(GetForegroundWindow()) : '0');
    se_state(se_main, "main");
    if (se_t2.id) se_state(se_t2.id, "two");
    if (kinds & SE_TOP) {
        HWND w = se_w[0];
        while (w && w != se_w[1]) w = GetWindow(w, GW_HWNDNEXT);
        printf(" top=%d", w ? 1 : 2);
    }
    for (i = 0; i < 6; i++)
        if (se_seen[i][0]) printf(" | %c%s", se_names[i], se_seen[i]);
    printf("%s%s\n", se_more[0] ? " ;" : "", se_more);
    memset(se_seen, 0, sizeof se_seen);
    se_more[0] = 0;
}

static void se_stop(se_worker *t)
{
    if (!t->id) return;
    se_ask(t, se_destroy_mine);
    t->quit = 1;
    SetEvent(t->go);
    se_until(t->thread, 3000);
    CloseHandle(t->thread);
    CloseHandle(t->go);
    CloseHandle(t->done);
    t->id = 0;
}

static void se_end(void)
{
    se_kinds = 0;
    se_trap.act = NULL;
    se_victim = NULL;
    se_stop(&se_t3);
    se_stop(&se_t2);
    se_destroy_mine();
    memset(se_w, 0, sizeof se_w);
    se_pump(0);
}

static void se_arm(HWND w, UINT m, se_action act)
{
    se_trap.w = w;
    se_trap.m = m;
    se_trap.act = act;
}

/* 前台那条线程（主线程）请第二条线程的窗口：`hidden` 是原来藏着，`active` 是 2 已经是它那条线程的活动窗口 */
static void se_front_asks(const char *name, int hidden, int active, int kinds, BOOL (*ask)(void), int key)
{
    BOOL r;
    se_begin(1);
    se_ask(&se_t2, hidden ? se_make2_hidden : se_make2);
    if (active) se_ask(&se_t2, se_active2);
    se_watch(kinds);
    r = ask();
    se_note(" ret=%d", r != 0);
    se_look(name, key);
    se_end();
}

static BOOL se_a_place(void) { return SetWindowPos(se_w[1], HWND_TOP, 330, 70, 240, 170, 0); }
static BOOL se_a_place_async(void) { return SetWindowPos(se_w[1], HWND_TOP, 330, 70, 240, 170, SWP_ASYNCWINDOWPOS); }
static BOOL se_a_place_still(void) { return SetWindowPos(se_w[1], NULL, 330, 70, 240, 170, SWP_NOZORDER | SWP_NOACTIVATE); }
static BOOL se_a_place_nozorder(void) { return SetWindowPos(se_w[1], NULL, 340, 80, 250, 180, SWP_NOZORDER); }
static BOOL se_a_place_show(void) { return SetWindowPos(se_w[1], NULL, 0, 0, 0, 0, SE_STILL | SWP_SHOWWINDOW); }
static BOOL se_a_move(void) { return SetWindowPos(se_w[1], NULL, 330, 70, 0, 0, SWP_NOSIZE | SWP_NOZORDER); }
static BOOL se_a_defer(void)
{
    HDWP d = BeginDeferWindowPos(1);
    d = DeferWindowPos(d, se_w[1], NULL, 340, 80, 250, 180, 0);
    return EndDeferWindowPos(d);
}
static BOOL se_a_show(void) { return ShowWindow(se_w[1], SW_SHOW); }
static BOOL se_a_show_normal(void) { return ShowWindow(se_w[1], SW_SHOWNORMAL); }
static BOOL se_a_show_async(void) { return ShowWindowAsync(se_w[1], SW_SHOW); }
static BOOL se_a_max(void) { return ShowWindow(se_w[1], SW_SHOWMAXIMIZED); }
static BOOL se_a_max_async(void) { return ShowWindowAsync(se_w[1], SW_SHOWMAXIMIZED); }
static BOOL se_a_min(void) { return ShowWindow(se_w[1], SW_MINIMIZE); }
static BOOL se_a_show_min(void) { return ShowWindow(se_w[1], SW_SHOWMINIMIZED); }
static BOOL se_a_hide(void) { return ShowWindow(se_w[1], SW_HIDE); }
static BOOL se_a_top(void) { return BringWindowToTop(se_w[1]); }
static BOOL se_a_parent(void) { return SetParent(se_w[1], se_w[0]) != NULL; }
static BOOL se_a_restore_async(void)
{
    ShowWindowAsync(se_w[1], SW_SHOWMINNOACTIVE);
    se_settle();
    return ShowWindowAsync(se_w[1], SW_RESTORE);
}
static BOOL se_a_placement(void)
{
    WINDOWPLACEMENT p;
    p.length = sizeof p;
    GetWindowPlacement(se_w[1], &p);
    p.showCmd = SW_SHOWMAXIMIZED;
    return SetWindowPlacement(se_w[1], &p);
}
static BOOL se_a_restore(void)
{
    ShowWindow(se_w[1], SW_SHOWMINNOACTIVE);
    se_settle();
    memset(se_seen, 0, sizeof se_seen);
    return ShowWindow(se_w[1], SW_RESTORE);
}

/* 第三条线程（或者主线程）请 2 做 `command`。`front`：1 是 2 在前台，2 是 b 在前台，0 是主线程的 1 在前台、2 是后台的活动窗口 */
static void se_other_asks(const char *name, int command, int hidden, int with_b, int front, int third, int key)
{
    se_begin(2);
    se_ask(&se_t2, hidden ? se_make2_hidden : se_make2);
    if (with_b) se_ask(&se_t2, se_make2b);
    se_ask(&se_t2, front == 1 ? se_front2 : front == 2 ? se_front2b : se_active2);
    if (with_b && front == 1) SetWindowPos(se_w[0], se_w[2], 0, 0, 0, 0, SE_STILL | SWP_NOACTIVATE); /* 1 在 b 下面 */
    se_watch(SE_ALL);
    se_command = command;
    if (!third) se_show2();
    else se_ask(&se_t3, command < 0 ? se_place2 : se_show2);
    se_settle();
    se_note(" seen=%d iconic=%d", IsWindowVisible(se_w[1]), IsIconic(se_w[1]));
    se_look(name, key);
    se_end();
}

/* 第二条线程动它自己的窗口，前台在主线程 */
static void se_own(const char *name, int hidden, int with_b, int command)
{
    se_begin(1);
    se_ask(&se_t2, hidden ? se_make2_hidden : se_make2);
    if (with_b) {
        se_ask(&se_t2, se_make2b);
        se_ask(&se_t2, se_active2);
    }
    if (command == SW_RESTORE) {
        se_command = SW_SHOWMINNOACTIVE;
        se_ask(&se_t2, se_show2);
    }
    se_watch(command == SW_RESTORE ? SE_ACTIVE : SE_ALL);
    se_command = command;
    se_ask(&se_t2, command == -2 ? se_destroy2 : command < 0 ? se_place2 : se_show2);
    if (with_b && command == SW_HIDE) {
        /* 藏起来的活动窗口又显示 */
        se_look(name, 0);
        se_command = SW_SHOW;
        se_ask(&se_t2, se_show2);
        name = "own_show_again";
    }
    se_look(name, 0);
    se_end();
}

/* 换得动前台的那一回什么时候算用掉了：先用 b 换一回前台、怎么还回去，再显示 2。`how`：0 是别的线程换的，1 是 b 销毁了，2 是藏了，
 * 3 是最小化了，4 是主线程请 b 换的，5 是 SetForegroundWindow */
static void se_spent_how(const char *name, int how)
{
    se_begin(2);
    if (how == 0) se_ask(&se_t3, se_new2b);
    else se_ask(&se_t2, how == 5 ? se_new2b : se_make2b);
    if (how == 4) SetWindowPos(se_w[2], HWND_TOP, 0, 0, 0, 0, SE_STILL);
    if (how && how < 4) se_ask(&se_t2, se_act2b);
    se_settle();
    se_note(" then=%c", se_name(GetForegroundWindow()));
    if (how == 1) se_ask(&se_t2, se_destroy2b);
    else if (how == 2 || how == 3) se_ask(&se_t2, how == 2 ? se_hide2b : se_min2b);
    else SetForegroundWindow(se_w[0]);
    se_settle();
    se_note(" back=%c", se_name(GetForegroundWindow()));
    se_ask(&se_t2, se_make2_hidden);
    se_command = SW_SHOW;
    se_ask(&se_t2, se_show2);
    se_look(name, 0);
    se_end();
}

static LRESULT se_kill(HWND w, WPARAM wp, LPARAM lp)
{
    (void)w;
    (void)lp;
    if (wp && se_trap.m != WM_WINDOWPOSCHANGING) return SE_GONE;
    DestroyWindow(se_victim);
    return SE_GONE;
}

static LRESULT CALLBACK se_cbt(int code, WPARAM wp, LPARAM lp)
{
    if (code == HCBT_ACTIVATE) {
        se_got((HWND)wp, " h:activate");
        if (se_victim) {
            HWND w = se_victim;
            se_victim = NULL;
            DestroyWindow(w);
        }
        if (se_refuse) return 1;
    }
    return CallNextHookEx(se_hook, code, wp, lp);
}

/* 主线程换到自己的 3，换到一半 3 没了。`pending`：前台刚被第二条线程拿走，主线程还没取消息；`m` 是 1 的哪条消息里销毁（0 是钩子里） */
static void se_killed(const char *name, int pending, UINT m, int how, int key)
{
    DWORD r = 0, error;
    se_begin(1);
    se_make3();
    if (pending) se_ask(&se_t2, se_make2);
    se_pump(12);
    SetForegroundWindow(se_w[0]);
    se_watch(SE_ALL);
    if (pending) {
        se_kinds = 0;
        se_run(&se_t2, se_front2);
        se_kinds = SE_ACTIVE;
    }
    se_victim = se_w[3];
    if (m) se_arm(m == WM_WINDOWPOSCHANGING ? se_w[3] : se_w[0], m, se_kill);
    else se_hook = SetWindowsHookExW(WH_CBT, se_cbt, NULL, GetCurrentThreadId());
    SetLastError(0xBEEF);
    if (how == 0) r = SetForegroundWindow(se_w[3]) != 0;
    if (how == 1) r = (BYTE)se_name(SetActiveWindow(se_w[3]));
    if (how == 2) r = (BYTE)se_name(SetFocus(se_w[3]));
    error = GetLastError();
    if (!m) UnhookWindowsHookEx(se_hook);
    if (r > 1) se_note(" ret=%c", (int)r);
    else se_note(" ret=%lu", r);
    se_note(" error=%lx alive=%d", error, IsWindow(se_w[3]));
    se_look(name, key);
    se_end();
}

/* 前台刚被第二条线程拿走，主线程还没取消息，又把自己的窗口换回前台 */
static void se_took_back(const char *name, int same)
{
    BOOL r;
    se_begin(1);
    se_make3();
    se_ask(&se_t2, se_make2);
    SetForegroundWindow(se_w[0]);
    se_watch(SE_ACTIVE);
    se_run(&se_t2, se_front2);
    r = SetForegroundWindow(se_w[same ? 0 : 3]);
    se_note(" ret=%d", r);
    se_look(name, 0);
    se_end();
}

static void se_hooked_active(void)
{
    HWND old;
    DWORD error;
    se_hook = SetWindowsHookExW(WH_CBT, se_cbt, NULL, GetCurrentThreadId());
    SetLastError(0xBEEF);
    old = SetActiveWindow(se_w[2]);
    error = GetLastError();
    UnhookWindowsHookEx(se_hook);
    se_note(" old=%c error=%lx", se_name(old), error);
}

static void se_hooked(const char *name, int refuse)
{
    se_begin(1);
    se_ask(&se_t2, se_make2);
    se_ask(&se_t2, se_make2b);
    se_ask(&se_t2, se_active2);
    SetForegroundWindow(se_w[0]);
    se_watch(SE_ACTIVE);
    se_refuse = refuse;
    se_ask(&se_t2, se_hooked_active);
    se_refuse = 0;
    se_look(name, 0);
    se_end();
}

/* 窗口过程先答了，再忙一会儿 */
static LRESULT se_reply_slow(HWND w, WPARAM wp, LPARAM lp)
{
    (void)wp;
    (void)lp;
    se_got(w, " in=%lx", InSendMessageEx(NULL));
    se_got(w, " reply=%d", ReplyMessage(77));
    se_got(w, " in=%lx", InSendMessageEx(NULL));
    se_got(w, " again=%d", ReplyMessage(78));
    Sleep(60);
    return SE_GONE;
}

static void se_send2(void) { SendMessageW(se_w[1], WM_APP, 0, 0); }

/* 答完了，还在里头的时候又来了第三条线程发的。摆窗口剩下的几条真 Windows 也嵌在这里头来（发的那条线程接着发），底座一条条接着做，不看 */
static LRESULT se_reply_nested(HWND w, WPARAM wp, LPARAM lp)
{
    (void)wp;
    (void)lp;
    se_got(w, " reply=%d", ReplyMessage(77));
    se_ask(&se_t3, se_send2);
    se_got(w, " in=%lx", InSendMessageEx(NULL));
    se_got(w, " again=%d", ReplyMessage(78));
    return SE_GONE;
}

/* 答完再改 WINDOWPOS */
static LRESULT se_reply_then_change(HWND w, WPARAM wp, LPARAM lp)
{
    (void)wp;
    ((WINDOWPOS *)lp)->cy = 140;
    se_got(w, " reply=%d", ReplyMessage(0));
    ((WINDOWPOS *)lp)->cx = 300;
    return SE_GONE;
}

static LRESULT se_reply_style_then_change(HWND w, WPARAM wp, LPARAM lp)
{
    (void)wp;
    ((STYLESTRUCT *)lp)->styleNew |= WS_CLIPSIBLINGS | WS_DISABLED;
    se_got(w, " reply=%d", ReplyMessage(0));
    ((STYLESTRUCT *)lp)->styleNew |= WS_VSCROLL;
    return SE_GONE;
}

static LRESULT se_reply_no(HWND w, WPARAM wp, LPARAM lp)
{
    (void)wp;
    (void)lp;
    se_got(w, " reply=%d", ReplyMessage(0));
    return 1;
}

static LRESULT se_reply_yes(HWND w, WPARAM wp, LPARAM lp)
{
    (void)wp;
    (void)lp;
    se_got(w, " reply=%d", ReplyMessage(1));
    return 0;
}

/* 主线程请 2 做一件事，2 在消息 `m` 里先答 */
static void se_replied(const char *name, int which, UINT m, se_action act)
{
    RECT at;
    LONG_PTR r = 0;
    se_begin(act == se_reply_nested ? 2 : 1);
    se_ask(&se_t2, which == 1 ? se_make2_hidden : se_make2);
    if (which == 4) {
        se_command = SW_MINIMIZE;
        se_ask(&se_t2, se_show2);
    }
    se_watch(act == se_reply_nested ? 0 : SE_PLACE);
    se_arm(se_w[1], m, act);
    if (which == 1) r = ShowWindow(se_w[1], SW_SHOWNA) != 0;
    if (which == 2) r = SetWindowLongPtrW(se_w[1], GWL_STYLE, GetWindowLongPtrW(se_w[1], GWL_STYLE) | WS_CLIPCHILDREN);
    if (which == 3) r = SetWindowPos(se_w[1], NULL, 335, 75, 200, 150, SWP_NOZORDER | SWP_NOACTIVATE);
    if (which == 4) r = ShowWindow(se_w[1], SW_SHOWNOACTIVATE) != 0;
    GetWindowRect(se_w[1], &at);
    se_note(" ret=%lx seen=%d iconic=%d", (unsigned long)r, IsWindowVisible(se_w[1]), IsIconic(se_w[1]));
    if (which == 3) {
        se_note(" at=%ld,%ld,%ld,%ld", at.left, at.top, at.right, at.bottom);
        GetClientRect(se_w[1], &at);
        se_note(" client=%ld,%ld", at.right, at.bottom);
    }
    if (which == 2) se_note(" now=%lx", (unsigned long)GetWindowLongPtrW(se_w[1], GWL_STYLE));
    se_look(name, 0);
    se_end();
}

/* 弹窗在第三条线程上，主人动了，弹窗自己也变 */
static LRESULT se_popup_frame(HWND w, WPARAM wp, LPARAM lp)
{
    (void)w;
    (void)wp;
    ((WINDOWPOS *)lp)->flags |= SWP_FRAMECHANGED;
    return SE_GONE;
}

static LRESULT se_popup_size(HWND w, WPARAM wp, LPARAM lp)
{
    (void)w;
    (void)wp;
    ((WINDOWPOS *)lp)->flags &= ~SWP_NOSIZE;
    ((WINDOWPOS *)lp)->cx = 260;
    ((WINDOWPOS *)lp)->cy = 190;
    return SE_GONE;
}

static void se_third_popup(const char *name, se_action act)
{
    se_begin(2);
    se_ask(&se_t2, se_make2);
    se_ask(&se_t3, se_make_popup);
    se_watch(SE_PAINT);
    se_arm(se_w[4], WM_WINDOWPOSCHANGING, act);
    SetWindowPos(se_w[1], HWND_TOP, 330, 70, 240, 170, SWP_NOACTIVATE);
    se_look(name, 0);
    se_end();
}

static void se_measure(const char *when, HWND w)
{
    RECT c, r;
    POINT p = {0, 0};
    GetClientRect(w, &c);
    GetWindowRect(w, &r);
    ClientToScreen(w, &p);
    se_note(" %s=%ld,%ld+%ld,%ld", when, p.x - r.left, p.y - r.top, c.right, c.bottom);
}

/* 换样式、换父窗口，边框什么时候重算。`two`：窗口在第二条线程上 */
static void se_embed(const char *name, int two, DWORD before, DWORD after, int pump, int parent)
{
    HWND w;
    se_begin(1);
    if (two) {
        se_ask(&se_t2, se_make2);
        w = se_w[1];
    } else {
        w = se_w[3] = se_make(before, 200, NULL);
    }
    /* 改完样式不等就换父窗口的，重算边框那件事插在换父窗口的哪一步前面，真 Windows 上几趟也不一样，只看最后 */
    se_watch(two && !pump ? 0 : SE_PLACE);
    if (after) {
        SetWindowLongPtrW(w, GWL_STYLE, after);
        if (!two) se_measure("styled", w);
        if (pump) {
            se_settle();
            se_measure("later", w);
        }
    }
    if (parent) {
        SetParent(w, se_w[0]);
        if (!two) se_measure("parent", w);
    }
    se_settle();
    se_measure("end", w);
    printf("Window/seam_%s\t", name);
    printf("%s%s\n", se_seen[two ? 1 : 3][0] ? se_seen[two ? 1 : 3] + 1 : "", se_more);
    se_more[0] = 0;
    se_end();
}

static void se_embeds(const char *pre)
{
    char n[60];
#define SE_EMBED(name, ...) (snprintf(n, sizeof n, "%s_%s", pre, name), se_embed(n, __VA_ARGS__))
    SE_EMBED("far", 1, 0, WS_CHILD | WS_VISIBLE, 0, 1);
    SE_EMBED("far_later", 1, 0, WS_CHILD | WS_VISIBLE, 1, 1);
    SE_EMBED("near", 0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, WS_CHILD | WS_VISIBLE, 0, 1);
    SE_EMBED("near_later", 0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, WS_CHILD | WS_VISIBLE, 1, 1);
    SE_EMBED("border", 0, WS_POPUP | WS_BORDER | WS_VISIBLE, WS_CHILD | WS_VISIBLE, 1, 1);
    SE_EMBED("hidden", 0, WS_OVERLAPPEDWINDOW, WS_CHILD, 1, 1);
    SE_EMBED("borderless", 0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, WS_POPUP | WS_VISIBLE, 1, 0);
    SE_EMBED("thinner", 0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, WS_CAPTION | WS_SYSMENU | WS_VISIBLE, 1, 0);
    SE_EMBED("dialog", 0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, WS_POPUP | WS_DLGFRAME | WS_VISIBLE, 1, 0);
    SE_EMBED("framed", 0, WS_POPUP | WS_VISIBLE, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 1, 0);
#undef SE_EMBED
}

/* 另一个程序的窗口：收到 WM_APP+2 忙 4 秒 */
static LRESULT CALLBACK se_far_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_APP + 2) Sleep(4000);
    if (m == WM_CLOSE) PostQuitMessage(0);
    return DefWindowProcW(w, m, wp, lp);
}

static HWND se_far(LPCWSTR name, WNDPROC procedure)
{
    WNDCLASSW c;
    memset(&c, 0, sizeof c);
    c.lpfnWndProc = procedure;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = name;
    RegisterClassW(&c);
    return CreateWindowExW(0, name, name, WS_POPUP, 0, 0, 10, 10, NULL, NULL, c.hInstance, NULL);
}

/* w_seams.h 自己再开一个这个程序，带 --seams-child */
static int seams_child(void)
{
    MSG m;
    se_far(L"KeainieSeamsFar", se_far_proc);
    SetTimer(NULL, 0, 20000, NULL);
    while (GetMessageW(&m, NULL, 0, 0) > 0 && m.message != WM_TIMER) DispatchMessageW(&m);
    return 0;
}

static LRESULT CALLBACK se_leave_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_APP + 1) ExitThread(9);
    return DefWindowProcW(w, m, wp, lp);
}

static HWND se_other, se_leaving;
static DWORD WINAPI se_leave(void *ready)
{
    se_leaving = se_far(L"KeainieSeamsLeave", se_leave_proc);
    SetEvent(ready);
    SendMessageW(se_other, WM_APP + 2, 0, 0);
    return 5;
}

/* 等别的程序答的时候，窗口过程把自己这条线程结束了：马上就走，不等那边答完 */
static void se_exit_while_far(void)
{
    WCHAR line[MAX_PATH + 40];
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    HANDLE ready = CreateEventW(NULL, FALSE, FALSE, NULL), thread;
    DWORD id, gone, code = 0;
    int i;
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    line[0] = '"';
    GetModuleFileNameW(NULL, line + 1, MAX_PATH);
    lstrcatW(line, L"\" --seams-child");
    printf("Window/seam_exit_while_far\t");
    if (!CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        printf("start=0\n");
        return;
    }
    for (i = 0; i < 400 && !(se_other = FindWindowW(L"KeainieSeamsFar", NULL)); i++) Sleep(20);
    thread = CreateThread(NULL, 0, se_leave, ready, 0, &id);
    WaitForSingleObject(ready, 3000);
    Sleep(200);
    SendMessageW(se_leaving, WM_APP + 1, 0, 0);
    gone = WaitForSingleObject(thread, 2000);
    GetExitCodeThread(thread, &code);
    printf("there=%d gone=%d code=%lu window=%d\n", se_other != NULL, gone == WAIT_OBJECT_0, code, IsWindow(se_leaving));
    PostMessageW(se_other, WM_CLOSE, 0, 0);
    if (WaitForSingleObject(pi.hProcess, 8000) != WAIT_OBJECT_0) TerminateProcess(pi.hProcess, 1);
    CloseHandle(thread);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

static void se_register(void)
{
    WNDCLASSW c;
    memset(&c, 0, sizeof c);
    c.lpfnWndProc = se_proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"KeainieSeams";
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&c);
    se_main = GetCurrentThreadId();
}

static void probe_seams_plain(void)
{
    se_register();
    se_embeds("plain");
    UnregisterClassW(L"KeainieSeams", NULL);
}

/* 活动窗口没了、最小化了，下一个是谁：和谁激活过、谁先激活、在哪一层都有关系。`order` 从上往下摆好（2、b、p 是第二条线程的，1、3 是主线程的），
 * `acts` 是先激活过谁：主线程的用 SetForegroundWindow，第二条线程的在后台用 SetActiveWindow；`front` 最后在前台。`which` 是动哪个，
 * `command` 是 ShowWindow 的命令，-2 是销毁，-3 是 SetActiveWindow；`by_main` 是主线程请的 */
static const char *se_order;
static int se_owned;
static HWND se_target;

static void se_make_ordered(void)
{
    int i;
    for (i = 4; i > 0; i--) {
        BOOL popup = se_owned && i == 1;
        if (i == 3 || !strchr(se_order, se_names[i])) continue;
        se_w[i] = se_make(popup ? WS_POPUP | WS_CAPTION : WS_OVERLAPPEDWINDOW, 280 + 40 * i, popup ? se_w[2] : NULL);
        ShowWindow(se_w[i], SW_SHOWNOACTIVATE);
    }
}

static void se_do(void)
{
    if (se_command == -2) DestroyWindow(se_target);
    else if (se_command == -3) SetActiveWindow(se_target);
    else ShowWindow(se_target, se_command);
}

static void se_two(char which, int command)
{
    se_target = se_w[strchr(se_names, which) - se_names];
    se_command = command;
    se_ask(&se_t2, se_do);
}

static void se_stage(const char *order, const char *acts, char front)
{
    HWND after = HWND_TOP;
    se_begin(1);
    se_order = order;
    se_ask(&se_t2, se_make_ordered);
    if (strchr(order, '3')) se_make3();
    for (; *acts; acts++) {
        se_settle();
        if (*acts == '1' || *acts == '3') SetForegroundWindow(se_w[strchr(se_names, *acts) - se_names]);
        else se_two(*acts, -3);
    }
    se_settle();
    SetForegroundWindow(se_w[strchr(se_names, front) - se_names]);
    se_settle();
    for (; *order; order++) {
        HWND w = se_w[strchr(se_names, *order) - se_names];
        SetWindowPos(w, after, 0, 0, 0, 0, SE_STILL | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        after = w;
    }
}

static void se_next(const char *name, const char *order, const char *acts, char front, char which, int command, int by_main)
{
    se_stage(order, acts, front);
    se_watch(SE_ACTIVE);
    if (by_main) {
        se_target = se_w[strchr(se_names, which) - se_names];
        se_command = command;
        se_do();
    } else {
        se_two(which, command);
    }
    se_look(name, 0);
    se_end();
}

/* 激活过的一个个没了 */
static void se_next_twice(void)
{
    se_stage("2pb1", "bp", '2');
    se_watch(0);
    se_two('2', -2);
    se_settle();
    se_note(" first=%c", se_name(GetForegroundWindow()));
    se_two('p', -2);
    se_look("next_twice", 0);
    se_end();
}

/* 后台的线程把最小化着的 2 还原，到不到前台来，看它还有没有别的窗口开着。`by` 是谁最小化的，1 主线程、2 它自己；`other` 是 b 先怎么样
 * （-1 不动，SW_SHOWMINNOACTIVE 也最小化，SW_HIDE 藏起来）；`which` 是还原谁，`third` 是第三条线程来还原 */
static void se_restored(const char *name, const char *order, int by, int other, char which, int command, int third)
{
    se_stage(order, "", '1');
    if (third) se_begin_worker(&se_t3);
    if (by == 1) ShowWindow(se_w[1], SW_SHOWMINNOACTIVE);
    else se_two('2', SW_SHOWMINNOACTIVE);
    if (other >= 0) se_two('b', other);
    se_watch(SE_ACTIVE | SE_PAINT);
    if (third) {
        se_command = command;
        se_ask(&se_t3, se_show2);
    } else {
        se_two(which, command);
    }
    se_look(name, 0);
    if (!strcmp(name, "restore_alone")) {
        /* 到前台来过，让主线程拿走，再激活：那一回还有没有 */
        SetForegroundWindow(se_w[0]);
        se_watch(SE_ACTIVE);
        se_two('2', -3);
        se_look("restore_alone_then", 0);
    }
    se_end();
}

/* 输入连着的线程请主线程的窗口：先画再激活，激活以后才 WM_WINDOWPOSCHANGED */
static void se_attach(void) { AttachThreadInput(se_t2.id, se_main, TRUE); }
static void se_detach(void) { AttachThreadInput(se_t2.id, se_main, FALSE); }
static void se_place_far(void) { SetWindowPos(se_target, HWND_TOP, 330, 70, 240, 170, se_command); }

static void se_joined(const char *name, char which, void (*job)(void), int command)
{
    se_begin(1);
    se_make3();
    if (command == SW_SHOW) ShowWindow(se_w[3], SW_HIDE);
    se_ask(&se_t2, se_attach);
    se_watch(SE_ALL | SE_PAINT);
    se_target = se_w[which - '1' ? 3 : 0];
    se_command = command;
    se_ask(&se_t2, job);
    se_look(name, 0);
    se_ask(&se_t2, se_detach);
    se_end();
}

/* 第二条线程只取别的线程发来的（`se_go` 是 0 的时候），这时主线程请它激活：先换前台，激活等它取别的时才做。`/` 以前是只取发来的时候收到的，
 * front= 是主线程刚请完时的前台 */
static volatile LONG se_go;

static void se_only_sent(void)
{
    MSG m;
    SetEvent(se_t2.done);
    while (!se_go) {
        PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
        Sleep(1);
    }
    se_got(se_w[1], " /");
}

/* 什么也不取 */
static void se_deaf(void)
{
    SetEvent(se_t2.done);
    while (!se_go) Sleep(1);
    se_got(se_w[1], " / mine=%c", se_name(GetForegroundWindow()));
}

/* `command`：-1 是 SetWindowPos，-3 是 SetForegroundWindow（对面什么也不取），别的是 ShowWindow 的命令；`active` 是 2 先是第二条线程的活动窗口 */
static void se_sent(const char *name, int hidden, int active, int command)
{
    DWORD start;
    se_begin(1);
    se_ask(&se_t2, hidden ? se_make2_hidden : se_make2);
    if (active) se_ask(&se_t2, se_active2);
    se_watch(SE_ALL | SE_PAINT);
    se_go = 0;
    se_ask(&se_t2, command == -3 ? se_deaf : se_only_sent);
    if (command == -3) SetForegroundWindow(se_w[1]);
    else if (command < 0) se_place2();
    else ShowWindow(se_w[1], command);
    se_note(" front=%c", se_name(GetForegroundWindow()));
    for (start = GetTickCount(); GetTickCount() - start < 60;) se_pump(5);
    se_go = 1;
    WaitForSingleObject(se_t2.done, 4000);
    se_look(name, 0);
    se_end();
}

/* 2 是第二条线程的活动窗口，最小化着，自己还原。`by_main`：主线程最小化的 */
static void se_restored_active(const char *name, int by_main)
{
    se_begin(1);
    se_ask(&se_t2, se_make2);
    se_two('2', -3);
    if (by_main) ShowWindow(se_w[1], SW_SHOWMINNOACTIVE);
    else se_two('2', SW_SHOWMINNOACTIVE);
    se_watch(SE_ACTIVE | SE_PAINT);
    se_two('2', SW_RESTORE);
    se_look(name, 0);
    se_end();
}

/* 后台的线程把 2 摆到最上面（不激活）、新建一个看得见的 2，落在哪：`order` 从上往下，1、3 是前台那条线程的，2、b 是动手的，k 是第三条线程的 */
static void se_make_kind(void) { se_w[5] = se_make(WS_OVERLAPPEDWINDOW, 480, NULL); ShowWindow(se_w[5], SW_SHOWNOACTIVATE); }
static void se_raise2(void) { SetWindowPos(se_w[1], HWND_TOP, 0, 0, 0, 0, SE_STILL | SWP_NOACTIVATE); }
static void se_raise2_alone(void) { se_hide2b(); se_raise2(); }
static void se_make2_shown(void) { se_w[1] = se_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 320, NULL); }

static void se_layer(const char *name, const char *order, void (*job)(void))
{
    HWND after = HWND_TOP, w;
    char now[8];
    int n = 0;
    se_begin(2);
    if (strchr(order, '2')) se_ask(&se_t2, se_make2);
    if (strchr(order, 'b')) se_ask(&se_t2, se_make2b);
    if (strchr(order, '3')) se_make3();
    if (strchr(order, 'k')) se_ask(&se_t3, se_make_kind);
    se_settle();
    for (; *order; order++) {
        w = se_w[strchr(se_names, *order) - se_names];
        SetWindowPos(w, after, 0, 0, 0, 0, SE_STILL | SWP_NOACTIVATE);
        after = w;
    }
    se_ask(&se_t2, job);
    se_settle();
    for (w = GetTopWindow(NULL); w && n < 6; w = GetWindow(w, GW_HWNDNEXT))
        if (se_index(w) >= 0) now[n++] = se_name(w);
    now[n] = 0;
    printf("Window/seam_layer_%s\t%s\n", name, now);
    se_end();
}

/* 有要画的窗口提到最上面，边框、背景当场画不画：第二条线程（后台）的 2，`with_b` 是上面还有 b，没有的次序不动；`which` 是 '3' 的，主线程把
 * 前台从 1 换到 3。`activate` 是激活它，不然只提上来 */
static int se_activate;

static void se_dirty2(void)
{
    InvalidateRect(se_w[1], NULL, TRUE);
    if (se_activate) SetActiveWindow(se_w[1]);
    else se_raise2();
}

static void se_lifted(const char *name, char which, int with_b, int activate)
{
    se_begin(1);
    if (which == '3') {
        se_make3();
        SetWindowPos(se_w[0], HWND_TOP, 0, 0, 0, 0, SE_STILL | SWP_NOACTIVATE);
    } else {
        se_ask(&se_t2, se_make2);
        if (with_b) se_ask(&se_t2, se_make2b);
    }
    se_watch(SE_ALL | SE_PAINT);
    se_activate = activate;
    if (which == '3') {
        InvalidateRect(se_w[3], NULL, TRUE);
        SetForegroundWindow(se_w[3]);
    } else {
        se_ask(&se_t2, se_dirty2);
    }
    se_look(name, 0);
    se_end();
}

/* 3 刚显示、还一回没画，藏掉盖着它的活动窗口 1，轮到它 */
static void se_lifted_next(void)
{
    se_begin(0);
    se_make3();
    SetForegroundWindow(se_w[3]);
    SetForegroundWindow(se_w[0]);
    memset(se_seen, 0, sizeof se_seen);
    se_kinds = SE_ALL | SE_PAINT;
    ShowWindow(se_w[0], SW_HIDE);
    se_look("lift_next", 0);
    se_end();
}

/* 投递了一条、又有要画的，只看 `kinds`、消息号从 `first` 到 `last` 的一眼：别的种类还算不算新来的 */
static void se_peeked(const char *name, UINT kinds, UINT first, UINT last)
{
    HWND w = se_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 60, NULL);
    MSG m;
    int got, woken;
    se_pump(20);
    GetQueueStatus(QS_ALLINPUT);
    PostMessageW(w, WM_APP + 1, 0, 0);
    InvalidateRect(w, NULL, FALSE);
    got = PeekMessageW(&m, NULL, first, last, PM_NOREMOVE | (kinds << 16));
    woken = MsgWaitForMultipleObjects(0, NULL, FALSE, 0, QS_ALLINPUT) != WAIT_TIMEOUT;
    printf("Window/seam_peek_%s\tgot=%x woken=%d new=%x\n", name, got ? m.message : 0, woken, LOWORD(GetQueueStatus(QS_POSTMESSAGE | QS_PAINT)));
    DestroyWindow(w);
    se_pump(0);
}

static void probe_seams_next(void)
{
    /* 后台的线程自己销毁：上一个活动窗口，没有的看紧挨着的下面那个是不是它的 */
    se_next("next_back_before", "123b", "b2", '1', '2', -2, 0);
    se_next("next_back_apart", "123b", "2", '1', '2', -2, 0);
    se_next("next_back_under", "132pb", "2", '1', '2', -2, 0);
    se_next("next_back_above", "13b2", "2", '1', '2', -2, 0);
    se_owned = 1;
    se_next("next_back_owner", "123b", "2", '1', '2', -2, 0);
    se_owned = 0;
    /* 前台的线程自己销毁、藏起来、最小化 */
    se_next("next_kill_before", "2p1b", "b", '2', '2', -2, 0);
    se_next("next_kill_new", "2b1", "", '2', '2', -2, 0);
    se_next("next_kill_far", "231", "31", '2', '2', -2, 0);
    se_next("next_hide_before", "2p1b", "b", '2', '2', SW_HIDE, 0);
    se_next("next_hide_new", "b21", "", '2', '2', SW_HIDE, 0);
    se_next("next_min_before", "2p1b", "b", '2', '2', SW_MINIMIZE, 0);
    se_next("next_min_new", "b21", "", '2', '2', SW_MINIMIZE, 0);
    se_next("next_min_under", "21b", "", '2', '2', SW_MINIMIZE, 0);
    se_next("next_min_far", "231", "31", '2', '2', SW_MINIMIZE, 0);
    se_next_twice();
    /* 别的线程请它最小化 */
    se_next("next_asked_before", "2b1", "b", '2', '2', SW_MINIMIZE, 1);
    se_next("next_asked_force", "2b1", "", '2', '2', SW_FORCEMINIMIZE, 1);
    se_next("next_asked_active", "13pb2", "b2", '1', '1', SW_MINIMIZE, 0);
    se_next("next_asked_none", "13b2", "", '1', '1', SW_MINIMIZE, 0);
    /* 还原 */
    se_restored("restore_alone", "12", 2, -1, '2', SW_RESTORE, 0);
    se_restored("restore_alone_max", "12", 1, -1, '2', SW_SHOWMAXIMIZED, 0);
    se_restored("restore_open", "12b", 2, -1, '2', SW_RESTORE, 0);
    se_restored("restore_open_max", "12b", 1, -1, '2', SW_SHOWMAXIMIZED, 0);
    se_restored("restore_both", "12b", 2, SW_SHOWMINNOACTIVE, 'b', SW_RESTORE, 0);
    se_restored("restore_hidden", "12b", 2, SW_HIDE, '2', SW_RESTORE, 0);
    se_restored("restore_third", "12", 2, -1, '2', SW_RESTORE, 1);
    /* 输入连着的线程请 */
    se_joined("joined_place", '3', se_place_far, 0);
    se_joined("joined_place_still", '3', se_place_far, SWP_NOACTIVATE);
    se_joined("joined_show", '3', se_do, SW_SHOW);
    se_joined("joined_min", '1', se_do, SW_MINIMIZE);
    se_joined("joined_force_min", '1', se_do, SW_FORCEMINIMIZE);
    /* 对面只取发来的 */
    se_sent("sent_place", 0, 0, -1);
    se_sent("sent_place_active", 0, 1, -1);
    se_sent("sent_show", 1, 0, SW_SHOW);
    se_sent("sent_show_active", 1, 1, SW_SHOW);
    se_sent("deaf_front", 0, 0, -3);
    se_sent("deaf_front_active", 0, 1, -3);
    se_restored_active("restore_active", 0);
    se_restored_active("restore_active_far", 1);
    /* 落在哪一层 */
    se_layer("132", "132", se_raise2);
    se_layer("k12", "k12", se_raise2);
    se_layer("1k2", "1k2", se_raise2);
    se_layer("13b2", "13b2", se_raise2);
    se_layer("b132", "b132", se_raise2);
    se_layer("1kb2", "1kb2", se_raise2);
    se_layer("1b2_hidden", "1b2", se_raise2_alone);
    se_layer("new_13k", "13k", se_make2_shown);
    se_layer("new_1k3", "1k3", se_make2_shown);
    se_layer("new_k1", "k1", se_make2_shown);
    se_layer("new_1kb", "1kb", se_make2_shown);
    se_layer("new_b13", "b13", se_make2_shown);
    /* 有要画的，次序动了没动 */
    se_lifted("lift_top", '2', 1, 0);
    se_lifted("lift_top_still", '2', 0, 0);
    se_lifted("lift_active", '2', 1, 1);
    se_lifted("lift_active_still", '2', 0, 1);
    se_lifted("lift_front", '3', 0, 1);
    se_lifted_next();
    /* 只看几种 */
    se_peeked("sent", QS_SENDMESSAGE, 0, 0);
    se_peeked("posted", QS_POSTMESSAGE, 0, 0);
    se_peeked("posted_none", QS_POSTMESSAGE, 0x7ff0, 0x7ff1);
    se_peeked("paint", QS_PAINT, 0, 0);
    se_peeked("paint_none", QS_PAINT, 0x7ff0, 0x7ff1);
    se_peeked("all", 0, 0, 0);
    se_peeked("all_none", 0, 0x7ff0, 0x7ff1);
}

static BOOL CALLBACK se_put_away(HWND w, LPARAM lp)
{
    (void)lp;
    ShowWindow(w, SW_HIDE);
    return TRUE;
}

static void probe_seams(void)
{
    /* 前面的题留在主线程上的窗口（w_focus.h 的两个）先藏起来：最小化以后轮到谁，看得见的都算（真 Windows 2025：主线程多一个看得见的，
     * third_min 就轮到它），单问这一份和接在整卷后面问就不一样了 */
    EnumThreadWindows(GetCurrentThreadId(), se_put_away, 0);
    se_register();
    /* 前台那条线程请：换前台 */
    se_front_asks("front_place", 0, 0, SE_ALL | SE_PAINT | SE_TOP, se_a_place, 0);
    se_front_asks("front_place_nozorder", 0, 0, SE_ALL | SE_TOP, se_a_place_nozorder, 0);
    se_front_asks("front_place_hidden", 1, 0, SE_ALL, se_a_place, 0);
    se_front_asks("front_place_show", 1, 0, SE_ALL, se_a_place_show, 0);
    se_front_asks("front_place_active", 0, 1, SE_ALL | SE_TOP, se_a_place, 0);
    se_front_asks("front_place_still", 0, 0, SE_ALL | SE_PAINT, se_a_place_still, 0);
    se_front_asks("front_move", 0, 0, SE_ALL | SE_PAINT, se_a_move, 0);
    se_front_asks("front_defer", 0, 0, SE_ALL, se_a_defer, 0);
    se_front_asks("front_show", 1, 0, SE_ALL | SE_PAINT, se_a_show, 0);
    se_front_asks("front_show_key", 1, 0, SE_ALL, se_a_show_normal, 1);
    se_front_asks("front_max", 0, 0, SE_ALL | SE_PAINT, se_a_max, 0);
    se_front_asks("front_placement", 0, 0, SE_ALL, se_a_placement, 0);
    se_front_asks("front_show_min", 1, 0, SE_ALL, se_a_show_min, 0);
    se_front_asks("front_restore", 0, 0, 0, se_a_restore, 0);
    se_front_asks("front_parent", 0, 0, SE_ACTIVE, se_a_parent, 0); /* 样式还是重叠窗口的，嵌进去照样激活 */
    se_front_asks("front_top", 0, 0, SE_ALL | SE_TOP, se_a_top, 0);
    se_front_asks("front_hide", 0, 1, SE_ALL, se_a_hide, 0);
    se_front_asks("front_min", 0, 1, SE_ALL, se_a_min, 0);
    /* 不等的：窗口自己的线程做，不抢前台 */
    se_front_asks("async_place", 0, 0, SE_ALL | SE_PAINT, se_a_place_async, 0);
    se_front_asks("async_show", 1, 0, SE_ALL | SE_PAINT, se_a_show_async, 0);
    se_front_asks("async_max", 0, 0, SE_ALL | SE_PAINT, se_a_max_async, 0);
    se_front_asks("async_restore", 0, 0, 0, se_a_restore_async, 0);
    /* 后台线程动自己的 */
    se_own("own_show", 1, 0, SW_SHOW);
    se_own("own_place", 0, 0, -1);
    se_own("own_min", 0, 1, SW_MINIMIZE);
    se_own("own_hide", 0, 1, SW_HIDE);
    se_own("own_destroy", 0, 1, -2);
    se_own("own_restore", 0, 0, SW_RESTORE);
    se_fresh = 1;
    se_own("own_fresh", 1, 0, SW_SHOW);
    se_own("own_fresh_place", 0, 0, -1);
    se_front_asks("async_fresh", 1, 0, SE_ALL, se_a_show_async, 0);
    se_spent_how("spent_other", 0);
    se_spent_how("spent_destroy", 1);
    se_spent_how("spent_hide", 2);
    se_spent_how("spent_min", 3);
    se_spent_how("spent_asked", 4);
    se_spent_how("spent_set", 5);
    se_fresh = 0;
    /* 后台的线程请 */
    se_other_asks("third_show", SW_SHOW, 1, 1, 2, 1, 0);
    se_other_asks("third_place", -1, 0, 1, 2, 1, 0);
    se_other_asks("back_show", SW_SHOW, 1, 1, 2, 0, 0);
    se_other_asks("back_min", SW_MINIMIZE, 0, 0, 1, 0, 0);
    se_other_asks("third_min", SW_MINIMIZE, 0, 1, 1, 1, 0);
    se_other_asks("third_min_key", SW_MINIMIZE, 0, 0, 1, 1, 1);
    se_other_asks("third_min_active", SW_MINIMIZE, 0, 0, 0, 1, 0);
    se_other_asks("third_force_min", SW_FORCEMINIMIZE, 0, 0, 1, 1, 0);
    se_other_asks("third_force_min_active", SW_FORCEMINIMIZE, 0, 0, 0, 1, 0);
    se_other_asks("third_show_min", SW_SHOWMINIMIZED, 0, 0, 1, 1, 0);
    se_other_asks("third_hide", SW_HIDE, 0, 0, 1, 1, 0);
    /* 弹窗是前台，最小化它的主人 */
    se_begin(1);
    se_ask(&se_t2, se_make2);
    se_ask(&se_t2, se_front2);
    se_ask(&se_t2, se_make_active_popup);
    se_watch(0);
    ShowWindow(se_w[1], SW_MINIMIZE);
    se_note(" iconic=%d popup=%d", IsIconic(se_w[1]), IsWindowVisible(se_w[4]));
    se_look("back_min_owner", 0);
    se_end();
    /* 换到一半窗口没了 */
    se_killed("killed", 0, WM_ACTIVATE, 0, 0);
    se_killed("killed_key", 0, WM_ACTIVATE, 0, 1);
    se_killed("killed_nc", 0, WM_NCACTIVATE, 0, 0);
    se_killed("killed_raised", 0, WM_WINDOWPOSCHANGING, 0, 0);
    se_killed("killed_hook", 0, 0, 0, 0);
    se_killed("killed_hook_key", 0, 0, 0, 1);
    se_killed("killed_active", 0, WM_ACTIVATE, 1, 0);
    se_killed("killed_focus", 0, WM_ACTIVATE, 2, 0);
    se_killed("killed_late", 1, WM_ACTIVATE, 0, 0);
    se_killed("killed_late_nc", 1, WM_NCACTIVATE, 0, 0);
    se_killed("killed_late_key", 1, WM_ACTIVATE, 0, 1);
    se_took_back("took_back", 1);
    se_took_back("took_back_other", 0);
    /* WH_CBT */
    se_hooked("hook_active", 0);
    se_hooked("hook_refuses", 1);
    /* 先答 */
    se_replied("reply_show", 1, WM_SHOWWINDOW, se_reply_slow);
    se_replied("reply_style", 2, WM_STYLECHANGED, se_reply_slow);
    se_replied("reply_place", 3, WM_WINDOWPOSCHANGING, se_reply_slow);
    se_replied("reply_nested", 3, WM_WINDOWPOSCHANGING, se_reply_nested);
    se_replied("reply_change", 3, WM_WINDOWPOSCHANGING, se_reply_then_change);
    se_replied("reply_client", 3, WM_NCCALCSIZE, se_reply_no);
    se_replied("reply_style_change", 2, WM_STYLECHANGING, se_reply_style_then_change);
    se_replied("reply_open_no", 4, WM_QUERYOPEN, se_reply_no);
    se_replied("reply_open_yes", 4, WM_QUERYOPEN, se_reply_yes);
    /* 第三条线程的弹窗 */
    se_third_popup("popup_frame", se_popup_frame);
    se_third_popup("popup_size", se_popup_size);
    probe_seams_next();
    se_embeds("aware");
    se_exit_while_far();
    UnregisterClassW(L"KeainieSeams", NULL);
}
