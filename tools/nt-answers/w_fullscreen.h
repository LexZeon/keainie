/* SPDX-License-Identifier: MIT
 * 无边框全屏要用的几样（ADR 0280；文档「GetWindowLongW」「SetWindowLongW」「SetWindowLongPtrW」「WM_STYLECHANGING」「WM_STYLECHANGED」
 * 「MonitorFromWindow」「MonitorFromPoint」「GetMonitorInfoW」「MONITORINFOEXW」「GetWindowPlacement」「SetWindowPlacement」「WINDOWPLACEMENT」
 * 「SetWindowPos」）。程序切到无边框全屏的常见写法：读样式，GetWindowPlacement 记下原来的位置，MonitorFromWindow、GetMonitorInfo
 * 拿显示器的矩形，SetWindowLong 去掉 WS_OVERLAPPEDWINDOW，SetWindowPos(HWND_TOP, 显示器矩形, SWP_NOOWNERZORDER | SWP_FRAMECHANGED)；
 * 切回来时把样式加回去、SetWindowPlacement、SetWindowPos(SWP_FRAMECHANGED)。
 * 每一步窗口收到什么、之后的样式、位置、大小。不同机器屏幕不一样：和屏幕一样宽高的打 W、H，显示器信息只打和屏幕的关系。
 * window.c 在 main 前包含这个文件，probe_endsession() 以后调 probe_fullscreen()。 */

static int full_recording;
static char full_seen[1024];
static int full_w, full_h;
/* WM_WINDOWPOSCHANGING 里头一个真的窗口（不是 0、不是那几个特别的值）的 hwndInsertAfter：探路，看它是谁 */
static HWND full_after;

/* 和屏幕一样宽的打 W、一样高的打 H，别的打数 */
static const char *full_dim(int v, int screen, char letter)
{
    static char text[8][16]; static int next;
    char *t = text[next++ % 8];
    if (v == screen) snprintf(t, 16, "%c", letter);
    else snprintf(t, 16, "%d", v);
    return t;
}

static const char *full_other(HWND h)
{
    if (h == NULL) return "0";
    if (h == HWND_BOTTOM) return "bottom";
    if (h == HWND_TOPMOST) return "topmost";
    if (h == HWND_NOTOPMOST) return "notopmost";
    return "w";
}

static void full_note(const char *text)
{
    size_t at = strlen(full_seen);
    if (at + strlen(text) + 2 < sizeof(full_seen))
        snprintf(full_seen + at, sizeof(full_seen) - at, "%s%s", at ? " " : "", text);
}

static LRESULT CALLBACK full_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp)
{
    char d[128];
    d[0] = 0;
    switch (msg) {
    case WM_STYLECHANGING: case WM_STYLECHANGED: {
        const STYLESTRUCT *s = (const STYLESTRUCT *)lp;
        snprintf(d, sizeof(d), "%04x[%d %08lX>%08lX]", msg, (int)(INT_PTR)wp, (unsigned long)s->styleOld, (unsigned long)s->styleNew);
        break;
    }
    case WM_WINDOWPOSCHANGING: case WM_WINDOWPOSCHANGED: {
        const WINDOWPOS *p = (const WINDOWPOS *)lp;
        if (full_recording && !full_after && p->hwndInsertAfter && p->hwndInsertAfter != HWND_BOTTOM &&
            p->hwndInsertAfter != HWND_TOPMOST && p->hwndInsertAfter != HWND_NOTOPMOST)
            full_after = p->hwndInsertAfter;
        snprintf(d, sizeof(d), "%04x[%s %d,%d %sx%s %04X]", msg, full_other(p->hwndInsertAfter), p->x, p->y,
                 full_dim(p->cx, full_w, 'W'), full_dim(p->cy, full_h, 'H'), p->flags);
        break;
    }
    case WM_NCCALCSIZE: snprintf(d, sizeof(d), "0083[%d]", (int)wp); break;
    case WM_SIZE:
        snprintf(d, sizeof(d), "0005[%d %sx%s]", (int)wp, full_dim(LOWORD(lp), full_w, 'W'), full_dim(HIWORD(lp), full_h, 'H'));
        break;
    case WM_MOVE: snprintf(d, sizeof(d), "0003[%d,%d]", (short)LOWORD(lp), (short)HIWORD(lp)); break;
    case WM_SHOWWINDOW: snprintf(d, sizeof(d), "0018[%d]", (int)wp); break;
    case WM_GETMINMAXINFO: case WM_NCPAINT: case WM_ERASEBKGND: case WM_ACTIVATE: case WM_NCACTIVATE:
        snprintf(d, sizeof(d), "%04x", msg);
        break;
    default: break;
    }
    if (full_recording && d[0]) full_note(d);
    return DefWindowProcW(hwnd, msg, wp, lp);
}

static void full_start(void)
{
    full_seen[0] = 0;
    full_recording = 1;
}

/* 窗口的位置：左上角、宽高（W、H 是和屏幕一样），客户区宽高 */
static const char *full_where(HWND w)
{
    static char text[2][96]; static int next;
    char *t = text[next++ % 2];
    RECT r = {0}, c = {0};
    GetWindowRect(w, &r);
    GetClientRect(w, &c);
    snprintf(t, 96, "window=%ld,%ld,%sx%s client=%sx%s", r.left, r.top, full_dim(r.right - r.left, full_w, 'W'),
             full_dim(r.bottom - r.top, full_h, 'H'), full_dim(c.right, full_w, 'W'), full_dim(c.bottom, full_h, 'H'));
    return t;
}

static void probe_fullscreen(void)
{
    WNDCLASSW wc = {0};
    HINSTANCE self = GetModuleHandleW(NULL);
    HWND w, o, p, c, off;
    HMONITOR m, primary;
    MONITORINFOEXW mi;
    MONITORINFO small;
    WINDOWPLACEMENT prev, now;
    POINT origin = {0, 0};
    LONG style, old, got;
    LONG_PTR big;
    BOOL ok[4];
    DWORD error[4];
    RECT r;

    full_w = GetSystemMetrics(SM_CXSCREEN);
    full_h = GetSystemMetrics(SM_CYSCREEN);
    wc.lpfnWndProc = full_proc;
    wc.hInstance = self;
    wc.cbWndExtra = 16;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.lpszClassName = L"KeainieFull";
    RegisterClassW(&wc);

    /* 读样式：重叠、弹出（带置顶、有主人）、子窗口各建一个，GetWindowLong 答的样式、扩展样式；别的几格 */
    o = CreateWindowExW(0, L"KeainieFull", L"o", WS_OVERLAPPEDWINDOW, 100, 100, 320, 240, NULL, NULL, self, NULL);
    p = CreateWindowExW(WS_EX_TOPMOST, L"KeainieFull", L"p", WS_POPUP, 10, 10, 50, 50, o, NULL, self, NULL);
    c = CreateWindowExW(0, L"KeainieFull", L"c", WS_CHILD, 0, 0, 10, 10, o, (HMENU)7, self, NULL);
    if (!o || !p || !c) {
        printf("Window/long_style\tcreate=%d,%d,%d\n", o != NULL, p != NULL, c != NULL);
        return;
    }
    printf("Window/long_style\toverlapped=%08lX,%08lX popup=%08lX,%08lX child=%08lX,%08lX\n",
           (unsigned long)GetWindowLongW(o, GWL_STYLE), (unsigned long)GetWindowLongW(o, GWL_EXSTYLE),
           (unsigned long)GetWindowLongW(p, GWL_STYLE), (unsigned long)GetWindowLongW(p, GWL_EXSTYLE),
           (unsigned long)GetWindowLongW(c, GWL_STYLE), (unsigned long)GetWindowLongW(c, GWL_EXSTYLE));
    printf("Window/long_fields\tid=%ld owner=%d parent=%d top_parent=%d instance=%d user=%ld procedure=%d\n",
           (long)GetWindowLongPtrW(c, GWLP_ID), (HWND)GetWindowLongPtrW(p, GWLP_HWNDPARENT) == o,
           (HWND)GetWindowLongPtrW(c, GWLP_HWNDPARENT) == o, GetWindowLongPtrW(o, GWLP_HWNDPARENT) == 0,
           (HINSTANCE)GetWindowLongPtrW(o, GWLP_HINSTANCE) == self, (long)GetWindowLongPtrW(o, GWLP_USERDATA),
           GetWindowLongPtrW(o, GWLP_WNDPROC) != 0);

    /* 用户数据、子窗口的号、多出来的 16 字节：设了答旧的，再读是新的 */
    SetLastError(0xdead);
    old = (LONG)SetWindowLongPtrW(o, GWLP_USERDATA, 0x12345678);
    error[0] = GetLastError();
    got = (LONG)GetWindowLongPtrW(o, GWLP_USERDATA);
    printf("Window/long_user\told=%ld error=%lX got=%lX id_old=%ld id=%ld\n", (long)old, (unsigned long)error[0], (unsigned long)got,
           (long)SetWindowLongPtrW(c, GWLP_ID, 9), (long)GetWindowLongPtrW(c, GWLP_ID));
    big = GetWindowLongPtrW(o, 0);
    old = (LONG)SetWindowLongPtrW(o, 8, 0x55AA);
    printf("Window/long_extra\tfirst=%lld old=%ld at8=%lld low=%ld high=%ld\n", (long long)big, (long)old,
           (long long)GetWindowLongPtrW(o, 8), (long)GetWindowLongW(o, 8), (long)GetWindowLongW(o, 12));
    SetLastError(0);
    got = GetWindowLongW(o, 16);
    error[0] = GetLastError();
    SetLastError(0);
    big = GetWindowLongPtrW(o, 12);
    error[1] = GetLastError();
    SetLastError(0);
    old = GetWindowLongW(o, -100);
    error[2] = GetLastError();
    SetLastError(0);
    style = GetWindowLongW((HWND)(ULONG_PTR)0x1234, GWL_STYLE);
    error[3] = GetLastError();
    printf("Window/long_bad\tpast=%ld,%lu ptr_past=%lld,%lu negative=%ld,%lu window=%ld,%lu\n", (long)got, (unsigned long)error[0],
           (long long)big, (unsigned long)error[1], (long)old, (unsigned long)error[2], (long)style, (unsigned long)error[3]);

    /* 扩展样式改成置顶：SetWindowLong 收什么、读回来有没有 WS_EX_TOPMOST；再用 SetWindowPos 置顶、取消 */
    full_start();
    old = SetWindowLongW(o, GWL_EXSTYLE, GetWindowLongW(o, GWL_EXSTYLE) | WS_EX_TOPMOST);
    full_recording = 0;
    printf("Window/long_exstyle\told=%08lX now=%08lX seen=%s\n", (unsigned long)old, (unsigned long)GetWindowLongW(o, GWL_EXSTYLE),
           full_seen);
    full_start();
    ok[0] = SetWindowPos(o, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    got = GetWindowLongW(o, GWL_EXSTYLE);
    ok[1] = SetWindowPos(o, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    full_recording = 0;
    printf("Window/topmost\tok=%d,%d set=%08lX cleared=%08lX seen=%s\n", ok[0], ok[1], (unsigned long)got,
           (unsigned long)GetWindowLongW(o, GWL_EXSTYLE), full_seen);
    DestroyWindow(o);

    /* 置顶、取消置顶一个没有主人、也不是谁的主人的窗口（上一题有主人的弹出窗口跟着挪） */
    o = CreateWindowExW(0, L"KeainieFull", L"t", WS_OVERLAPPEDWINDOW, 100, 100, 320, 240, NULL, NULL, self, NULL);
    full_start();
    ok[0] = SetWindowPos(o, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    full_recording = 0;
    printf("Window/topmost_alone\tok=%d ex=%08lX seen=%s\n", ok[0], (unsigned long)GetWindowLongW(o, GWL_EXSTYLE), full_seen);
    full_start();
    ok[0] = SetWindowPos(o, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    full_recording = 0;
    printf("Window/topmost_again\tok=%d seen=%s\n", ok[0], full_seen);
    full_start();
    ok[0] = SetWindowPos(o, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    full_recording = 0;
    printf("Window/notopmost_alone\tok=%d ex=%08lX seen=%s\n", ok[0], (unsigned long)GetWindowLongW(o, GWL_EXSTYLE), full_seen);
    full_start();
    ok[0] = SetWindowPos(o, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    full_recording = 0;
    printf("Window/notopmost_again\tok=%d seen=%s\n", ok[0], full_seen);
    DestroyWindow(o);

    /* 显示器：窗口在哪个显示器上，和点 (0,0) 的主显示器是不是同一个；信息的几种大小 */
    w = CreateWindowExW(0, L"KeainieFull", L"w", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 320, 240, NULL, NULL, self, NULL);
    off = CreateWindowExW(0, L"KeainieFull", L"off", WS_POPUP, -30000, -30000, 50, 50, NULL, NULL, self, NULL);
    if (!w || !off) {
        printf("Window/monitor_info\tcreate=%d,%d\n", w != NULL, off != NULL);
        return;
    }
    m = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
    primary = MonitorFromPoint(origin, MONITOR_DEFAULTTOPRIMARY);
    memset(&mi, 0x5a, sizeof(mi));
    mi.cbSize = sizeof(mi);
    ok[0] = GetMonitorInfoW(m, (MONITORINFO *)&mi);
    printf("Window/monitor_info\tthere=%d same=%d ok=%d size=%lu monitor=%ld,%ld,%sx%s work_inside=%d flags=%lu device=%ls\n", m != NULL,
           m == primary, ok[0], (unsigned long)mi.cbSize, mi.rcMonitor.left, mi.rcMonitor.top,
           full_dim(mi.rcMonitor.right - mi.rcMonitor.left, full_w, 'W'), full_dim(mi.rcMonitor.bottom - mi.rcMonitor.top, full_h, 'H'),
           mi.rcWork.left >= mi.rcMonitor.left && mi.rcWork.top >= mi.rcMonitor.top && mi.rcWork.right <= mi.rcMonitor.right &&
               mi.rcWork.bottom <= mi.rcMonitor.bottom && mi.rcWork.right > mi.rcWork.left,
           (unsigned long)mi.dwFlags, ok[0] ? mi.szDevice : L"-");
    memset(&small, 0x5a, sizeof(small));
    small.cbSize = sizeof(small);
    ok[0] = GetMonitorInfoW(m, &small);
    small.cbSize = 0;
    SetLastError(0);
    ok[1] = GetMonitorInfoW(m, &small);
    error[1] = GetLastError();
    small.cbSize = sizeof(small) + 4;
    SetLastError(0);
    ok[2] = GetMonitorInfoW(m, &small);
    error[2] = GetLastError();
    small.cbSize = sizeof(small);
    SetLastError(0);
    ok[3] = GetMonitorInfoW(NULL, &small);
    error[3] = GetLastError();
    printf("Window/monitor_sizes\tsmall=%d zero=%d,%lu bigger=%d,%lu null=%d,%lu\n", ok[0], ok[1], (unsigned long)error[1], ok[2],
           (unsigned long)error[2], ok[3], (unsigned long)error[3]);
    r.left = -30000; r.top = -30000; r.right = -29990; r.bottom = -29990;
    printf("Window/monitor_from\toff_null=%d off_primary=%d off_nearest=%d rect_null=%d rect_nearest=%d point_null=%d\n",
           MonitorFromWindow(off, MONITOR_DEFAULTTONULL) != NULL, MonitorFromWindow(off, MONITOR_DEFAULTTOPRIMARY) == primary,
           MonitorFromWindow(off, MONITOR_DEFAULTTONEAREST) == primary, MonitorFromRect(&r, MONITOR_DEFAULTTONULL) != NULL,
           MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) == primary, MonitorFromPoint((POINT){-30000, -30000}, MONITOR_DEFAULTTONULL) != NULL);
    DestroyWindow(off);

    /* 切到无边框全屏：先记下原来的位置 */
    memset(&prev, 0x5a, sizeof(prev));
    prev.length = sizeof(prev);
    ok[0] = GetWindowPlacement(w, &prev);
    GetWindowRect(w, &r);
    printf("Window/placement\tok=%d length=%u flags=%u show=%u min=%ld,%ld max=%ld,%ld normal_is_window=%d\n", ok[0], prev.length,
           prev.flags, prev.showCmd, prev.ptMinPosition.x, prev.ptMinPosition.y, prev.ptMaxPosition.x, prev.ptMaxPosition.y,
           EqualRect(&prev.rcNormalPosition, &r));
    memset(&now, 0, sizeof(now));
    SetLastError(0);
    ok[1] = GetWindowPlacement(w, &now);
    error[1] = GetLastError();
    now.length = 0;
    SetLastError(0);
    ok[2] = SetWindowPlacement(w, &now);
    error[2] = GetLastError();
    printf("Window/placement_length\tget_zero=%d,%lu,%u set_zero=%d,%lu\n", ok[1], (unsigned long)error[1], now.length, ok[2],
           (unsigned long)error[2]);

    style = GetWindowLongW(w, GWL_STYLE);
    full_start();
    old = SetWindowLongW(w, GWL_STYLE, style & ~WS_OVERLAPPEDWINDOW);
    full_recording = 0;
    printf("Window/full_style\tstyle=%08lX old_same=%d now=%08lX %s seen=%s\n", (unsigned long)style, old == style,
           (unsigned long)GetWindowLongW(w, GWL_STYLE), full_where(w), full_seen);
    memset(&mi, 0, sizeof(mi));
    mi.cbSize = sizeof(MONITORINFO);
    GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTOPRIMARY), (MONITORINFO *)&mi);
    full_start();
    full_after = NULL;
    ok[0] = SetWindowPos(w, HWND_TOP, mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right - mi.rcMonitor.left,
                         mi.rcMonitor.bottom - mi.rcMonitor.top, SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
    full_recording = 0;
    printf("Window/full_cover\tok=%d %s seen=%s\n", ok[0], full_where(w), full_seen);
    {
        /* 探路（不算分）：HWND_TOP 时 hwndInsertAfter 那个窗口是谁 */
        char name[64] = "-";
        DWORD process = 0;
        if (full_after) {
            GetClassNameA(full_after, name, sizeof(name));
            GetWindowThreadProcessId(full_after, &process);
        }
        printf("Explore/full_after\tthere=%d class=%s same_process=%d visible=%d topmost=%d self=%d\n", full_after != NULL, name,
               full_after && process == GetCurrentProcessId(), full_after && IsWindowVisible(full_after),
               full_after && (GetWindowLongW(full_after, GWL_EXSTYLE) & WS_EX_TOPMOST) != 0, full_after == w);
    }
    memset(&now, 0, sizeof(now));
    now.length = sizeof(now);
    GetWindowPlacement(w, &now);
    GetWindowRect(w, &r);
    printf("Window/full_placement\tshow=%u normal_is_window=%d\n", now.showCmd, EqualRect(&now.rcNormalPosition, &r));

    /* 切回来：样式加回去、放回原来的位置、SWP_FRAMECHANGED 让边框重算 */
    full_start();
    SetWindowLongW(w, GWL_STYLE, style);
    full_recording = 0;
    printf("Window/full_back_style\tnow=%08lX %s seen=%s\n", (unsigned long)GetWindowLongW(w, GWL_STYLE), full_where(w), full_seen);
    full_start();
    ok[0] = SetWindowPlacement(w, &prev);
    full_recording = 0;
    printf("Window/full_back_placement\tok=%d %s seen=%s\n", ok[0], full_where(w), full_seen);
    full_start();
    ok[0] = SetWindowPos(w, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
    full_recording = 0;
    printf("Window/full_back_frame\tok=%d %s seen=%s\n", ok[0], full_where(w), full_seen);
    DestroyWindow(w);

    /* 建窗口时什么时候发 WM_SIZE、WM_MOVE：重叠的看得见、弹出的看不见、子窗口（父窗口看不见） */
    {
        static const struct { const char *name; DWORD style; int child; } cases[] = {
            {"overlapped_visible", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0},
            {"popup_hidden", WS_POPUP, 0},
            {"child_hidden", WS_CHILD, 1},
            {"child_visible", WS_CHILD | WS_VISIBLE, 1},
        };
        HWND parent = CreateWindowExW(0, L"KeainieFull", L"parent", WS_POPUP, 300, 200, 200, 150, NULL, NULL, self, NULL);
        int i;
        for (i = 0; i < 4; i++) {
            HWND made;
            full_start();
            made = CreateWindowExW(0, L"KeainieFull", L"made", cases[i].style, 20, 30, 120, 90, cases[i].child ? parent : NULL,
                                   cases[i].child ? (HMENU)(INT_PTR)(10 + i) : NULL, self, NULL);
            full_recording = 0;
            printf("Window/create_size_%s\tthere=%d seen=%s\n", cases[i].name, made != NULL, full_seen);
            if (made) DestroyWindow(made);
        }
        if (parent) DestroyWindow(parent);
    }

    /* 一开始就盖满屏的弹出窗口 */
    full_start();
    p = CreateWindowExW(0, L"KeainieFull", L"full", WS_POPUP | WS_VISIBLE, 0, 0, full_w, full_h, NULL, NULL, self, NULL);
    full_recording = 0;
    printf("Window/full_popup\tthere=%d style=%08lX ex=%08lX %s seen=%s\n", p != NULL, (unsigned long)GetWindowLongW(p, GWL_STYLE),
           (unsigned long)GetWindowLongW(p, GWL_EXSTYLE), p ? full_where(p) : "-", full_seen);
    if (p) DestroyWindow(p);
}

/* SetWindowLong 去掉标题栏和边框、不带 SWP_FRAMECHANGED，接着只挪、再改大小（SDL 切无边框全屏就是这样，M4）：
 * 客户区什么时候照新样式重算。打窗口比客户区宽多少、高多少（边框和标题栏的厚度），三个时刻各一次 */
static void probe_restyle_resize(void)
{
    WNDCLASSW wc;
    HWND w;
    RECT wr, cr;
    char text[256];
    int i;
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieRestyle";
    RegisterClassW(&wc);
    w = CreateWindowExW(0, L"KeainieRestyle", L"restyle", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 400, 300, NULL, NULL,
                        GetModuleHandleW(NULL), NULL);
    if (!w) {
        printf("Window/restyle_resize\tfailed\n");
        return;
    }
    text[0] = 0;
    for (i = 0; i < 4; i++) {
        if (i == 1) SetWindowLongW(w, GWL_STYLE, (GetWindowLongW(w, GWL_STYLE) & ~WS_OVERLAPPEDWINDOW) | WS_POPUP);
        if (i == 2) SetWindowPos(w, NULL, 120, 110, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        if (i == 3) SetWindowPos(w, NULL, 120, 110, 500, 350, SWP_NOZORDER | SWP_NOACTIVATE);
        GetWindowRect(w, &wr);
        GetClientRect(w, &cr);
        sprintf(text + strlen(text), " %s=%ld,%ld", i == 0 ? "start" : i == 1 ? "style" : i == 2 ? "moved" : "resized",
                (wr.right - wr.left) - cr.right, (wr.bottom - wr.top) - cr.bottom);
    }
    printf("Window/restyle_resize\t%s\n", text + 1);
    DestroyWindow(w);
}
