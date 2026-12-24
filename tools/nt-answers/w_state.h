/* SPDX-License-Identifier: MIT
 * 窗口的最大化、最小化、还原（文档「ShowWindow」「WINDOWPLACEMENT」「SetWindowPlacement」「WM_SYSCOMMAND」「WM_GETMINMAXINFO」「MINMAXINFO」
 * 「WM_QUERYOPEN」「WM_SHOWWINDOW」「CloseWindow」「OpenIcon」「Window Features」的 Minimized Windows、Maximized Windows、Owned Windows）。
 * 从五种样子（没显示过、平常、最大化、最小化、最大化以后最小化）各用十一种命令 ShowWindow，每回打：答什么、窗口收到什么、之后的样式和位置、
 * GetWindowPlacement；再问系统菜单的三条命令、双击标题栏、建的时候就最大化最小化的、各种边框最大化有多大、程序改了 MINMAXINFO 的、
 * 子窗口、有主人的窗口、程序不让还原的。
 * 屏幕大小每台机器不一样：和工作区差不多宽高的打 w、h 加差多少，和显示器差不多高的打 H；任务栏问图标那几条（007f、031f、注册的消息）不记。
 * window.c 在 main 前包含这个文件，probe_send() 以后调 probe_state()。 */

static char state_log[3000];
static int state_on;
static HWND state_main, state_other;
static RECT state_work, state_screen;
/* 程序改 MINMAXINFO：0 不改，1 改最大化的大小和位置，2 改最大能拖到多大；不让还原 */
static int state_min_max, state_no_open;

static void state_note(const char *format, ...)
{
    size_t at = strlen(state_log); va_list args;
    if (!state_on || at + 90 > sizeof(state_log)) return;
    if (at) state_log[at++] = ' ';
    va_start(args, format); vsnprintf(state_log + at, sizeof(state_log) - at, format, args); va_end(args);
}

static const char *state_wide(int v)
{
    static char text[8][16]; static int next; char *t = text[next++ % 8];
    int work = state_work.right - state_work.left;
    if (abs(v - work) <= 20) snprintf(t, 16, "w%+d", v - work); else snprintf(t, 16, "%d", v);
    return t;
}

static const char *state_high(int v)
{
    static char text[8][16]; static int next; char *t = text[next++ % 8];
    int work = state_work.bottom - state_work.top, all = state_screen.bottom - state_screen.top;
    if (abs(v - work) <= 20) snprintf(t, 16, "h%+d", v - work);
    else if (abs(v - all) <= 20) snprintf(t, 16, "H%+d", v - all);
    else snprintf(t, 16, "%d", v);
    return t;
}

static const char *state_who(HWND h) { return !h ? "0" : h == state_main ? "m" : h == state_other ? "o" : "?"; }

static LRESULT CALLBACK state_proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    const char *who = w == state_other ? "o:" : "";
    switch (msg) {
    case WM_WINDOWPOSCHANGING: case WM_WINDOWPOSCHANGED: {
        const WINDOWPOS *p = (const WINDOWPOS *)lp;
        state_note("%s%04x[%d,%d %sx%s %04X]", who, msg, p->x, p->y, state_wide(p->cx), state_high(p->cy), p->flags);
        break;
    }
    case WM_SIZE: state_note("%s0005[%d %sx%s]", who, (int)wp, state_wide(LOWORD(lp)), state_high(HIWORD(lp))); break;
    case WM_MOVE: state_note("%s0003[%d,%d]", who, (short)LOWORD(lp), (short)HIWORD(lp)); break;
    case WM_SHOWWINDOW: state_note("%s0018[%d %d]", who, (int)wp, (int)lp); break;
    case WM_ACTIVATE: state_note("%s0006[%d %d %s]", who, LOWORD(wp), HIWORD(wp), state_who((HWND)lp)); break;
    case WM_ACTIVATEAPP: state_note("%s001c[%d]", who, (int)wp); break;
    case WM_NCACTIVATE: state_note("%s0086[%d]", who, (int)(wp & 0xffff)); break;
    case WM_SETFOCUS: case WM_KILLFOCUS: state_note("%s%04x[%s]", who, msg, state_who((HWND)wp)); break;
    case WM_NCCALCSIZE: state_note("%s0083[%d]", who, (int)wp); break;
    case WM_SYSCOMMAND: state_note("%s0112[%04X]", who, (int)wp); break;
    case WM_ENABLE: state_note("%s000a[%d]", who, (int)wp); break;
    case WM_NCPAINT: case WM_ERASEBKGND: case WM_CHILDACTIVATE: case WM_PAINT: case WM_NCLBUTTONDBLCLK: case WM_GETMINMAXINFO:
        state_note("%s%04x", who, msg);
        break;
    case WM_QUERYOPEN:
        state_note("%s0013", who);
        if (state_no_open) return 0;
        break;
    default: break;
    }
    if (msg == WM_GETMINMAXINFO && state_min_max && w == state_main) {
        MINMAXINFO *m = (MINMAXINFO *)lp;
        if (state_min_max == 1) { m->ptMaxSize.x = 300; m->ptMaxSize.y = 200; m->ptMaxPosition.x = 11; m->ptMaxPosition.y = 22; }
        if (state_min_max == 2) { m->ptMaxTrackSize.x = 330; m->ptMaxTrackSize.y = 220; }
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static void state_pump(void)
{
    MSG m; int i;
    for (i = 0; i < 4; i++) { while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(5); }
}

/* 之后的样子：看得见（v）、最小化（i）、最大化（z）的样式位，窗口、客户区在哪、多大，GetWindowPlacement，活动的是谁 */
static void state_after(HWND w)
{
    RECT r = {0}, c = {0}; WINDOWPLACEMENT p = {0}; LONG s = GetWindowLongW(w, GWL_STYLE);
    GetWindowRect(w, &r); GetClientRect(w, &c); p.length = sizeof(p); GetWindowPlacement(w, &p);
    printf(" is=%s%s%s%s%s at=%ld,%ld %sx%s client=%sx%s place=%u/%u min=%ld,%ld max=%ld,%ld normal=%ld,%ld,%ld,%ld active=%s focus=%s",
           s & WS_VISIBLE ? "v" : "", s & WS_MINIMIZE ? "i" : "", s & WS_MAXIMIZE ? "z" : "", IsIconic(w) ? "I" : "", IsZoomed(w) ? "Z" : "",
           r.left, r.top, state_wide(r.right - r.left), state_high(r.bottom - r.top), state_wide(c.right), state_high(c.bottom), p.flags, p.showCmd,
           p.ptMinPosition.x, p.ptMinPosition.y, p.ptMaxPosition.x, p.ptMaxPosition.y, p.rcNormalPosition.left, p.rcNormalPosition.top,
           p.rcNormalPosition.right, p.rcNormalPosition.bottom, state_who(GetActiveWindow()), state_who(GetFocus()));
}

static HWND state_make(DWORD ex, DWORD style, HWND parent)
{
    return CreateWindowExW(ex, L"KeainieState", L"state", style, 100, 100, 320, 240, parent, NULL, GetModuleHandleW(NULL), NULL);
}

static void state_start(void) { state_pump(); state_log[0] = 0; state_on = 1; }

/* 收 20 毫秒的消息以前（当场发的）、以后（排队的 WM_PAINT 这些）分开打 */
static void state_end(const char *id, int answer)
{
    printf("Window/state_%s\tans=%d seen=%s", id, answer, state_log);
    state_log[0] = 0; state_pump(); state_on = 0;
    printf(" then=%s", state_log);
    state_after(state_main);
    printf("\n");
}

static void state_drop(void)
{
    state_on = 0;
    if (IsWindow(state_main)) DestroyWindow(state_main);
    state_main = NULL;
    state_pump();
}

/* 从 from 这种样子起，用 command 显示 */
static void state_show(int from, int command)
{
    static const char *const names[] = {"new", "normal", "max", "min", "maxmin", "hidmax", "hidmin"};
    char id[40]; int answer;
    state_main = state_make(0, WS_OVERLAPPEDWINDOW, NULL);
    if (from >= 1) ShowWindow(state_main, SW_SHOWNORMAL);
    if (from == 2 || from == 4 || from == 5) ShowWindow(state_main, SW_SHOWMAXIMIZED);
    if (from == 3 || from == 4 || from == 6) ShowWindow(state_main, SW_SHOWMINIMIZED);
    if (from >= 5) ShowWindow(state_main, SW_HIDE);
    state_start();
    answer = ShowWindow(state_main, command);
    snprintf(id, sizeof(id), "%s_%d", names[from], command);
    state_end(id, answer);
    state_drop();
}

static void probe_state_show(int first, int last)
{
    static const int commands[] = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12};
    int from, i;
    for (from = first; from <= last; from++)
        for (i = 0; i < (int)(sizeof(commands) / sizeof(commands[0])); i++) state_show(from, commands[i]);
}

static void state_place(const char *id, HWND w, UINT flags, UINT show, int x, int y, int cx, int cy, int maxx, int maxy)
{
    WINDOWPLACEMENT p = {0}; int answer;
    p.length = sizeof(p); p.flags = flags; p.showCmd = show;
    p.ptMinPosition.x = 5; p.ptMinPosition.y = 6; p.ptMaxPosition.x = maxx; p.ptMaxPosition.y = maxy;
    SetRect(&p.rcNormalPosition, x, y, x + cx, y + cy);
    state_start();
    answer = SetWindowPlacement(w, &p);
    state_end(id, answer);
}

static void probe_state_more(void)
{
    static const struct { const char *id; DWORD ex, style; } frames[] = {
        {"popup", 0, WS_POPUP}, {"popup_caption", 0, WS_POPUP | WS_CAPTION}, {"popup_thick", 0, WS_POPUP | WS_THICKFRAME},
        {"popup_box", 0, WS_POPUP | WS_MAXIMIZEBOX}, {"popup_caption_box", 0, WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MAXIMIZEBOX},
        {"overlapped", 0, WS_OVERLAPPED}, {"caption", 0, WS_CAPTION | WS_SYSMENU}, {"thick", 0, WS_CAPTION | WS_SYSMENU | WS_THICKFRAME},
        {"tool", WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW}, {"dialog", WS_EX_DLGMODALFRAME, WS_POPUP | WS_CAPTION | WS_SYSMENU}};
    static const struct { const char *id; UINT message; WPARAM wp; int from; } sends[] = {
        {"sys_max", WM_SYSCOMMAND, SC_MAXIMIZE, 0}, {"sys_min", WM_SYSCOMMAND, SC_MINIMIZE, 0}, {"sys_restore", WM_SYSCOMMAND, SC_RESTORE, 0},
        {"sys_max_max", WM_SYSCOMMAND, SC_MAXIMIZE, 2}, {"sys_restore_max", WM_SYSCOMMAND, SC_RESTORE, 2}, {"sys_min_max", WM_SYSCOMMAND, SC_MINIMIZE, 2},
        {"sys_restore_min", WM_SYSCOMMAND, SC_RESTORE, 3}, {"sys_max_min", WM_SYSCOMMAND, SC_MAXIMIZE, 3}, {"sys_restore_maxmin", WM_SYSCOMMAND, SC_RESTORE, 4},
        {"sys_max_low", WM_SYSCOMMAND, SC_MAXIMIZE | 2, 0},
        {"double", WM_NCLBUTTONDBLCLK, HTCAPTION, 0}, {"double_max", WM_NCLBUTTONDBLCLK, HTCAPTION, 2}};
    int i, answer; char id[40];

    /* 各种边框最大化多大：没有标题栏的盖不盖任务栏 */
    for (i = 0; i < (int)(sizeof(frames) / sizeof(frames[0])); i++) {
        state_main = state_make(frames[i].ex, frames[i].style, NULL);
        state_start(); answer = ShowWindow(state_main, SW_SHOWMAXIMIZED);
        snprintf(id, sizeof(id), "frame_%s", frames[i].id); state_end(id, answer);
        state_start(); answer = ShowWindow(state_main, SW_RESTORE);
        snprintf(id, sizeof(id), "frame_%s_back", frames[i].id); state_end(id, answer);
        state_drop();
    }
    /* 系统菜单的三条命令、双击标题栏（交给 DefWindowProc） */
    for (i = 0; i < (int)(sizeof(sends) / sizeof(sends[0])); i++) {
        state_main = state_make(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL);
        if (sends[i].from == 2 || sends[i].from == 4) ShowWindow(state_main, SW_SHOWMAXIMIZED);
        if (sends[i].from == 3 || sends[i].from == 4) ShowWindow(state_main, SW_SHOWMINIMIZED);
        state_start(); answer = (int)SendMessageW(state_main, sends[i].message, sends[i].wp, 0);
        state_end(sends[i].id, answer);
        state_drop();
    }
    /* 没有那个按钮的，SC_MAXIMIZE、SC_MINIMIZE、双击管不管用 */
    state_main = state_make(0, WS_CAPTION | WS_SYSMENU | WS_VISIBLE, NULL);
    state_start(); answer = (int)SendMessageW(state_main, WM_SYSCOMMAND, SC_MAXIMIZE, 0); state_end("nobox_max", answer);
    ShowWindow(state_main, SW_SHOWNORMAL);
    state_start(); answer = (int)SendMessageW(state_main, WM_SYSCOMMAND, SC_MINIMIZE, 0); state_end("nobox_min", answer);
    ShowWindow(state_main, SW_SHOWNORMAL);
    state_start(); answer = (int)SendMessageW(state_main, WM_NCLBUTTONDBLCLK, HTCAPTION, 0); state_end("nobox_double", answer);
    state_drop();
    /* CloseWindow、OpenIcon（文档：最小化、还原） */
    state_main = state_make(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL);
    state_start(); answer = CloseWindow(state_main); state_end("close_window", answer);
    state_start(); answer = OpenIcon(state_main); state_end("open_icon", answer);
    /* 不让还原的（WM_QUERYOPEN 答 0）：ShowWindow、WM_SYSCOMMAND */
    ShowWindow(state_main, SW_MINIMIZE); state_no_open = 1;
    state_start(); answer = ShowWindow(state_main, SW_RESTORE); state_end("no_open", answer);
    state_start(); answer = (int)SendMessageW(state_main, WM_SYSCOMMAND, SC_RESTORE, 0); state_end("no_open_sys", answer);
    state_start(); answer = ShowWindow(state_main, SW_SHOWMAXIMIZED); state_end("no_open_max", answer);
    state_no_open = 0;
    state_drop();
}

static void probe_state_place(void)
{
    HWND p; int answer, i; RECT r; HINSTANCE self = GetModuleHandleW(NULL); BOOL ok;
    static const struct { const char *id; DWORD style; int show; } made[] = {
        {"made_max", WS_OVERLAPPEDWINDOW | WS_MAXIMIZE | WS_VISIBLE, -1}, {"made_min", WS_OVERLAPPEDWINDOW | WS_MINIMIZE | WS_VISIBLE, -1},
        {"made_max_hidden", WS_OVERLAPPEDWINDOW | WS_MAXIMIZE, -1}, {"made_max_1", WS_OVERLAPPEDWINDOW | WS_MAXIMIZE, 1},
        {"made_max_5", WS_OVERLAPPEDWINDOW | WS_MAXIMIZE, 5}, {"made_max_10", WS_OVERLAPPEDWINDOW | WS_MAXIMIZE, 10},
        {"made_min_1", WS_OVERLAPPEDWINDOW | WS_MINIMIZE, 1}, {"made_min_5", WS_OVERLAPPEDWINDOW | WS_MINIMIZE, 5}};
    /* 建的时候就带 WS_MAXIMIZE、WS_MINIMIZE；state_main 在建完以前是空的，消息照样记 */
    for (i = 0; i < (int)(sizeof(made) / sizeof(made[0])); i++) {
        state_start();
        state_main = state_make(0, made[i].style, NULL);
        answer = -1;
        if (made[i].show >= 0) { state_log[0] = 0; answer = ShowWindow(state_main, made[i].show); }
        state_end(made[i].id, answer);
        state_drop();
    }
    /* SetWindowPlacement：没显示过的、显示着的，几种 showCmd、几种标志 */
    state_main = state_make(0, WS_OVERLAPPEDWINDOW, NULL);
    state_place("place_new_max", state_main, 0, SW_SHOWMAXIMIZED, 50, 60, 400, 300, -1, -1);
    ShowWindow(state_main, SW_RESTORE);
    state_start(); state_end("place_new_max_back", 0);
    state_place("place_min", state_main, 0, SW_SHOWMINIMIZED, 70, 80, 410, 310, -1, -1);
    state_place("place_min_again", state_main, WPF_SETMINPOSITION, SW_SHOWMINIMIZED, 71, 81, 411, 311, -1, -1);
    state_place("place_min_tomax", state_main, WPF_RESTORETOMAXIMIZED, SW_SHOWMINIMIZED, 72, 82, 412, 312, -1, -1);
    state_start(); answer = ShowWindow(state_main, SW_RESTORE); state_end("place_min_tomax_back", answer);
    state_place("place_max_move", state_main, 0, SW_SHOWMAXIMIZED, 73, 83, 413, 313, -1, -1);
    state_place("place_max_point", state_main, 0, SW_SHOWMAXIMIZED, 74, 84, 414, 314, 9, 10);
    state_place("place_max_normal", state_main, 0, SW_SHOWNORMAL, 75, 85, 415, 315, -1, -1);
    state_place("place_max_hide", state_main, 0, SW_HIDE, 76, 86, 416, 316, -1, -1);
    state_place("place_tomax_normal", state_main, WPF_RESTORETOMAXIMIZED, SW_SHOWNORMAL, 77, 87, 417, 317, -1, -1);
    state_drop();
    /* 最大化、最小化着的时候挪、改大小：样式还在不在，平常的位置跟不跟着变 */
    state_main = state_make(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL);
    ShowWindow(state_main, SW_SHOWMAXIMIZED);
    state_start(); answer = SetWindowPos(state_main, NULL, 30, 40, 333, 222, SWP_NOZORDER); state_end("max_setpos", answer);
    state_start(); answer = ShowWindow(state_main, SW_RESTORE); state_end("max_setpos_back", answer);
    ShowWindow(state_main, SW_SHOWMINIMIZED);
    state_start(); answer = SetWindowPos(state_main, NULL, 31, 41, 334, 223, SWP_NOZORDER | SWP_NOACTIVATE); state_end("min_setpos", answer);
    state_start(); answer = ShowWindow(state_main, SW_RESTORE); state_end("min_setpos_back", answer);
    /* 最小化着的：要画的地方 */
    ShowWindow(state_main, SW_SHOWMINIMIZED); state_pump();
    ok = InvalidateRect(state_main, NULL, TRUE); SetRectEmpty(&r); i = GetUpdateRect(state_main, &r, FALSE);
    state_start(); printf("Window/state_min_invalidate\tok=%d update=%d %ld,%ld,%ld,%ld visible=%d\n", ok, i, r.left, r.top, r.right, r.bottom, IsWindowVisible(state_main));
    state_end("min_invalidate_pump", 0);
    state_drop();
    /* 程序改 MINMAXINFO */
    for (i = 1; i <= 2; i++) {
        state_min_max = i;
        state_main = state_make(0, WS_OVERLAPPEDWINDOW, NULL);
        state_start(); answer = ShowWindow(state_main, SW_SHOWMAXIMIZED); state_end(i == 1 ? "info_max" : "info_track", answer);
        state_start(); answer = ShowWindow(state_main, SW_RESTORE); state_end(i == 1 ? "info_max_back" : "info_track_back", answer);
        state_drop();
    }
    state_min_max = 0;
    /* 子窗口：最大化填满父窗口的客户区，最小化排在父窗口下边 */
    p = CreateWindowExW(0, L"KeainieState", L"parent", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 150, 500, 400, NULL, NULL, self, NULL);
    for (i = 0; i < 2; i++) {
        state_main = CreateWindowExW(0, L"KeainieState", L"child", i ? WS_CHILD | WS_VISIBLE : WS_CHILD | WS_VISIBLE | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU,
                                     20, 30, 120, 90, p, NULL, self, NULL);
        state_start(); answer = ShowWindow(state_main, SW_SHOWMAXIMIZED); state_end(i ? "child_plain_max" : "child_max", answer);
        state_start(); answer = ShowWindow(state_main, SW_RESTORE); state_end(i ? "child_plain_max_back" : "child_max_back", answer);
        state_start(); answer = ShowWindow(state_main, SW_SHOWMINIMIZED); state_end(i ? "child_plain_min" : "child_min", answer);
        state_start(); answer = ShowWindow(state_main, SW_RESTORE); state_end(i ? "child_plain_min_back" : "child_min_back", answer);
        state_drop();
    }
    DestroyWindow(p); state_pump();
    /* 主人最小化、还原，有主人的窗口跟着藏、跟着出来；主人最大化不管它；藏主人不管它 */
    state_main = state_make(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL);
    state_other = CreateWindowExW(0, L"KeainieState", L"owned", WS_POPUP | WS_CAPTION | WS_VISIBLE, 150, 150, 200, 100, state_main, NULL, self, NULL);
    state_start(); answer = ShowWindow(state_main, SW_SHOWMAXIMIZED); state_end("owner_max", answer);
    state_start(); answer = ShowWindow(state_main, SW_MINIMIZE); state_end("owner_min", answer);
    printf("Window/state_owner_min_owned\tvisible=%d style=%d\n", IsWindowVisible(state_other), (GetWindowLongW(state_other, GWL_STYLE) & WS_VISIBLE) != 0);
    state_start(); answer = ShowWindow(state_main, SW_RESTORE); state_end("owner_min_back", answer);
    printf("Window/state_owner_back_owned\tvisible=%d style=%d\n", IsWindowVisible(state_other), (GetWindowLongW(state_other, GWL_STYLE) & WS_VISIBLE) != 0);
    ShowWindow(state_other, SW_HIDE); ShowWindow(state_main, SW_MINIMIZE);
    state_start(); answer = ShowWindow(state_main, SW_RESTORE); state_end("owner_hidden_owned_back", answer);
    printf("Window/state_owner_hidden_owned\tvisible=%d\n", IsWindowVisible(state_other));
    DestroyWindow(state_other); state_other = NULL;
    state_drop();
    /* 旁边还有一个窗口：最小化活动的那个，激活谁 */
    state_other = state_make(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL);
    state_main = state_make(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL);
    state_start(); answer = ShowWindow(state_main, SW_MINIMIZE); state_end("beside_6", answer);
    state_start(); answer = ShowWindow(state_main, SW_RESTORE); state_end("beside_6_back", answer);
    state_start(); answer = ShowWindow(state_main, SW_SHOWMINIMIZED); state_end("beside_2", answer);
    ShowWindow(state_main, SW_RESTORE);
    state_start(); answer = ShowWindow(state_main, SW_SHOWMINNOACTIVE); state_end("beside_7", answer);
    ShowWindow(state_main, SW_RESTORE); SetActiveWindow(state_other);
    state_start(); answer = ShowWindow(state_main, SW_MINIMIZE); state_end("beside_idle_6", answer);
    state_start(); answer = SetActiveWindow(state_main) == state_other; state_end("beside_activate_min", answer);
    DestroyWindow(state_other); state_other = NULL;
    state_drop();
}

static void probe_state(int part)
{
    WNDCLASSW wc = {0}; MONITORINFO m = {0};
    wc.lpfnWndProc = state_proc; wc.hInstance = GetModuleHandleW(NULL); wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.lpszClassName = L"KeainieState";
    RegisterClassW(&wc);
    m.cbSize = sizeof(m); GetMonitorInfoW(MonitorFromPoint((POINT){0, 0}, MONITOR_DEFAULTTOPRIMARY), &m);
    state_work = m.rcWork; state_screen = m.rcMonitor;
    if (part < 0 || part == 0) probe_state_show(0, 2);
    if (part < 0 || part == 1) probe_state_show(3, 6);
    if (part < 0 || part == 2) probe_state_more();
    if (part < 0 || part == 3) probe_state_place();
}
