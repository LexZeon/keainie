/* SPDX-License-Identifier: MIT
 * 滚动条怎么用鼠标、键盘操作，滚动条控件（文档「Scroll Bars」「WM_VSCROLL」「WM_HSCROLL」「SBM_SETSCROLLINFO」「SBM_GETSCROLLBARINFO」
 * 「SBM_ENABLE_ARROWS」「Scroll Bar Control Styles」「SetScrollInfo」「EnableScrollBar」「ShowScrollBar」「WM_SYSCOMMAND」）。
 * 按住的时候系统自己收消息，所以松开、拖动由另一条线程照时间表发（SendInput）；窗口置顶，免得点到别的窗口上。
 * 每回打：按下到松开这条滚动条的主人收到什么、拖的时候位置是多少。window.c 在 main 前包含这个文件，probe_more() 以后调 probe_bars()。 */

static HWND ba_top, ba_ctl, ba_v;
static char ba_log[3000];
static int ba_on, ba_follow;
static DWORD ba_began;
typedef struct { int wait, x, y; DWORD flags; } BA_STEP;
static BA_STEP ba_steps[24];
static int ba_count;
static volatile LONG ba_done;

static void ba_put(const char *text)
{
    size_t at = strlen(ba_log);
    if (at + strlen(text) + 1 < sizeof ba_log) strcpy(ba_log + at, text);
}

static LRESULT CALLBACK ba_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char b[80];
    if (ba_on && w == ba_top) {
        b[0] = 0;
        if (m == WM_VSCROLL || m == WM_HSCROLL)
            snprintf(b, sizeof b, " %c%d:%d%s", m == WM_VSCROLL ? 'v' : 'h', LOWORD(wp), HIWORD(wp), lp == 0 ? "" : lp == (LPARAM)ba_ctl || lp == (LPARAM)ba_v ? "c" : "?");
        else if (m == WM_SYSCOMMAND || m == WM_NCLBUTTONDOWN || m == WM_NCLBUTTONUP || m == WM_LBUTTONDOWN || m == WM_LBUTTONUP || m == WM_NCLBUTTONDBLCLK)
            snprintf(b, sizeof b, " %04x(%llx)", m, (unsigned long long)wp);
        else if (m == WM_CAPTURECHANGED || m == WM_ENTERIDLE || m == WM_SETFOCUS || m == WM_KILLFOCUS || m == WM_CTLCOLORSCROLLBAR || m == WM_PARENTNOTIFY)
            snprintf(b, sizeof b, " %04x", m);
        if (b[0]) ba_put(b);
    }
    if (ba_follow && w == ba_top && (m == WM_VSCROLL || m == WM_HSCROLL)) {
        /* 照文档里的样子自己滚：拖动的时候问 nTrackPos */
        SCROLLINFO si = {sizeof si, SIF_ALL, 0, 0, 0, 0, 0};
        HWND of = lp ? (HWND)lp : w;
        int bar = lp ? SB_CTL : m == WM_VSCROLL ? SB_VERT : SB_HORZ, to;
        GetScrollInfo(of, bar, &si);
        to = si.nPos;
        switch (LOWORD(wp)) {
        case SB_LINEUP: to -= 1; break;
        case SB_LINEDOWN: to += 1; break;
        case SB_PAGEUP: to -= (int)si.nPage; break;
        case SB_PAGEDOWN: to += (int)si.nPage; break;
        case SB_THUMBTRACK:
            to = si.nTrackPos;
            break;
        }
        si.fMask = SIF_POS;
        si.nPos = to;
        SetScrollInfo(of, bar, &si, TRUE);
    }
    return DefWindowProcW(w, m, wp, lp);
}

static DWORD WINAPI ba_thread(LPVOID p)
{
    int i;
    (void)p;
    for (i = 0; i < ba_count; i++) {
        INPUT in;
        Sleep(ba_steps[i].wait);
        if (ba_steps[i].x >= 0) SetCursorPos(ba_steps[i].x, ba_steps[i].y);
        if (ba_steps[i].flags) {
            memset(&in, 0, sizeof in);
            in.type = INPUT_MOUSE;
            in.mi.dwFlags = ba_steps[i].flags;
            SendInput(1, &in, sizeof in);
        }
    }
    Sleep(30);
    InterlockedExchange(&ba_done, 1);
    return 0;
}

static void ba_step(int wait, int x, int y, DWORD flags)
{
    BA_STEP *s = &ba_steps[ba_count++];
    s->wait = wait;
    s->x = x;
    s->y = y;
    s->flags = flags;
}

/* 照时间表点一遍，主线程收消息 */
static void ba_run(const char *name)
{
    HANDLE t;
    MSG m;
    ba_log[0] = 0;
    ba_done = 0;
    ba_began = GetTickCount();
    ba_on = 1;
    t = CreateThread(NULL, 0, ba_thread, NULL, 0, NULL);
    while (!ba_done && GetTickCount() - ba_began < 6000) {
        MsgWaitForMultipleObjects(0, NULL, FALSE, 10, QS_ALLINPUT);
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    ba_on = 0;
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    ba_count = 0;
    printf("Window/%s\t%s", name, ba_log[0] ? ba_log + 1 : "-");
}

static void ba_reset(void)
{
    SCROLLINFO si = {sizeof si, SIF_ALL, 0, 100, 20, 30, 0};
    SetScrollInfo(ba_top, SB_VERT, &si, TRUE);
    SetScrollInfo(ba_top, SB_HORZ, &si, TRUE);
    if (ba_ctl) SetScrollInfo(ba_ctl, SB_CTL, &si, TRUE);
    if (ba_v) SetScrollInfo(ba_v, SB_CTL, &si, TRUE);
}

static void ba_where(const char *name, HWND w)
{
    RECT r;
    GetWindowRect(w, &r);
    MapWindowPoints(NULL, ba_top, (POINT *)&r, 2);
    printf(" %s=%ld,%ld,%ld,%ld", name, r.left, r.top, r.right, r.bottom);
}

static void ba_info(const char *name, HWND w, int bar)
{
    SCROLLINFO si;
    BOOL ok;
    memset(&si, 0x11, sizeof si);
    si.cbSize = sizeof si;
    si.fMask = SIF_ALL;
    SetLastError(0xdead);
    ok = GetScrollInfo(w, bar, &si);
    printf(" %s=%d,%lx:%d,%d,%u,%d,%d", name, ok, (unsigned long)GetLastError(), si.nMin, si.nMax, si.nPage, si.nPos, si.nTrackPos);
}

static void probe_bars(void)
{
    static const WCHAR name[] = L"KeainieBars";
    WNDCLASSW wc = {0};
    RECT r, c;
    SCROLLBARINFO sb;
    SCROLLINFO si;
    HWND w;
    int i, a, b, vx, vy, hx, hy;
    MSG m;

    wc.lpfnWndProc = ba_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = name;
    RegisterClassW(&wc);
    ba_top = CreateWindowExW(WS_EX_TOPMOST, name, L"bars", WS_OVERLAPPEDWINDOW | WS_HSCROLL | WS_VSCROLL, 150, 120, 340, 260, NULL, NULL, wc.hInstance, NULL);
    ShowWindow(ba_top, SW_SHOWNORMAL);
    SetForegroundWindow(ba_top);
    UpdateWindow(ba_top);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    GetWindowRect(ba_top, &r);
    ba_reset();

    /* 竖的在 x 315～332、y 31～235：上箭头 31～48，滑块 98～132（相对窗口左上角），下箭头 218～235 */
    vx = r.left + 323;
    vy = r.top;
    hx = r.left;
    hy = r.top + 243;
    ba_follow = 0;
#define BA_END(i) printf(" pos=%d,%d\n", GetScrollPos(ba_top, SB_VERT), GetScrollPos(ba_top, SB_HORZ))
#define BA_CLICK(n, x, y) do { ba_step(20, x, y, 0); ba_step(40, -1, 0, MOUSEEVENTF_LEFTDOWN); ba_step(60, -1, 0, MOUSEEVENTF_LEFTUP); ba_run(n); BA_END(0); } while (0)
    BA_CLICK("ba_v_up", vx, vy + 39);
    BA_CLICK("ba_v_down", vx, vy + 226);
    BA_CLICK("ba_v_pageup", vx, vy + 60);
    BA_CLICK("ba_v_pagedown", vx, vy + 200);
    BA_CLICK("ba_h_left", hx + 16, hy);
    BA_CLICK("ba_h_right", hx + 306, hy);
    BA_CLICK("ba_h_pagedown", hx + 280, hy);
    BA_CLICK("ba_v_thumb_click", vx, vy + 110);
    BA_CLICK("ba_corner", vx, hy);
    ba_follow = 1;
    BA_CLICK("ba_v_down_follow", vx, vy + 226);
    BA_CLICK("ba_v_pagedown_follow", vx, vy + 200);
    ba_reset();
    /* 拖滑块：往下 20、再 20，松开；拖出去太远回到原位；拖过头 */
    for (i = 0; i < 2; i++) {
        ba_follow = i;
        ba_reset();
        ba_step(20, vx, vy + 110, 0);
        ba_step(40, -1, 0, MOUSEEVENTF_LEFTDOWN);
        ba_step(40, vx, vy + 130, 0);
        ba_step(40, vx, vy + 150, 0);
        ba_step(40, vx + 10, vy + 150, 0);
        ba_step(40, -1, 0, MOUSEEVENTF_LEFTUP);
        ba_run(i ? "ba_drag_follow" : "ba_drag");
        BA_END(0);
        ba_reset();
        ba_step(20, vx, vy + 110, 0);
        ba_step(40, -1, 0, MOUSEEVENTF_LEFTDOWN);
        ba_step(40, vx, vy + 130, 0);
        ba_step(40, vx - 300, vy + 130, 0);
        ba_step(40, vx - 20, vy + 140, 0);
        ba_step(40, vx, vy + 600, 0);
        ba_step(40, vx, vy + 215, 0);
        ba_step(40, -1, 0, MOUSEEVENTF_LEFTUP);
        ba_run(i ? "ba_drag_away_follow" : "ba_drag_away");
        BA_END(0);
    }
    /* 离开多远算出去：一点一点往左挪、往下挪 */
    ba_follow = 0;
    ba_reset();
    ba_step(20, vx, vy + 110, 0);
    ba_step(40, -1, 0, MOUSEEVENTF_LEFTDOWN);
    ba_step(40, vx, vy + 130, 0);
    for (i = 0; i < 12; i++) ba_step(25, vx - 8 - 100 - i * 8, vy + 130, 0);
    ba_step(40, vx, vy + 130, 0);
    ba_step(40, -1, 0, MOUSEEVENTF_LEFTUP);
    ba_run("ba_drag_edge");
    BA_END(0);
    /* 按住不放：头一回停多久、以后多久一次（各 50 毫秒一档） */
    {
        static const int hold[] = {150, 350, 650, 1050};
        for (i = 0; i < 4; i++) {
            char n[40];
            const char *p;
            snprintf(n, sizeof n, "ba_hold_%d", hold[i]);
            ba_step(20, vx, vy + 226, 0);
            ba_step(40, -1, 0, MOUSEEVENTF_LEFTDOWN);
            ba_step(hold[i], -1, 0, MOUSEEVENTF_LEFTUP);
            ba_log[0] = 0;
            fflush(stdout);
            {
                HANDLE t;
                ba_done = 0;
                ba_on = 1;
                ba_began = GetTickCount();
                t = CreateThread(NULL, 0, ba_thread, NULL, 0, NULL);
                while (!ba_done && GetTickCount() - ba_began < 6000) {
                    MsgWaitForMultipleObjects(0, NULL, FALSE, 10, QS_ALLINPUT);
                    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
                }
                ba_on = 0;
                WaitForSingleObject(t, 5000);
                CloseHandle(t);
                ba_count = 0;
            }
            for (a = 0, p = ba_log; (p = strstr(p, " v1:")) != NULL; p += 4) a++;
            printf("Window/%s\tcount=%d\n", n, a);
        }
    }
    /* 按住下箭头，挪开、挪回来 */
    ba_step(20, vx, vy + 226, 0);
    ba_step(40, -1, 0, MOUSEEVENTF_LEFTDOWN);
    ba_step(40, vx - 100, vy + 226, 0);
    ba_step(700, vx, vy + 226, 0);
    ba_step(40, -1, 0, MOUSEEVENTF_LEFTUP);
    ba_run("ba_hold_away");
    BA_END(0);
    /* 离开多远算出去：左、右、上、下各试几个距离，打拖到那里时报的位置（回到 30 的就是出去了） */
    {
        static const int gaps[] = {20, 28, 36, 44, 52, 60, 68, 76, 84, 92, 100, 108, 116, 124, 132, 136, 140, 148, 156};
        int side;
        for (side = 0; side < 4; side++) {
            printf("Window/ba_out_%d\t", side);
            for (i = 0; i < (int)(sizeof gaps / sizeof gaps[0]); i++) {
                HANDLE t;
                char *last;
                int x = side == 0 ? r.left + 315 - gaps[i] : side == 1 ? r.left + 331 + gaps[i] : vx;
                int y = side == 2 ? vy + 31 - gaps[i] : side == 3 ? vy + 234 + gaps[i] : vy + 130;
                ba_reset();
                ba_step(8, vx, vy + 110, 0);
                ba_step(12, -1, 0, MOUSEEVENTF_LEFTDOWN);
                ba_step(12, vx, vy + 120, 0);
                ba_step(12, x, y, 0);
                ba_step(25, -1, 0, MOUSEEVENTF_LEFTUP);
                ba_log[0] = 0;
                ba_done = 0;
                ba_on = 1;
                ba_began = GetTickCount();
                t = CreateThread(NULL, 0, ba_thread, NULL, 0, NULL);
                while (!ba_done && GetTickCount() - ba_began < 6000) {
                    MsgWaitForMultipleObjects(0, NULL, FALSE, 10, QS_ALLINPUT);
                    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
                }
                ba_on = 0;
                WaitForSingleObject(t, 5000);
                CloseHandle(t);
                ba_count = 0;
                last = strstr(ba_log, " v4:");
                printf("%s%d:%d", i ? " " : "", gaps[i], last ? atoi(last + 4) : -1);
            }
            printf("\n");
        }
        ba_reset();
    }
    /* 按住箭头挪开再回来：回来马上就算一下，还是等下一次重复 */
    for (i = 0; i < 4; i++) {
        static const int away[] = {30, 200, 500, 700}, back[] = {4, 4, 4, 100};
        char n[40];
        snprintf(n, sizeof n, "ba_return_%d", i);
        ba_step(20, vx, vy + 226, 0);
        ba_step(40, -1, 0, MOUSEEVENTF_LEFTDOWN);
        ba_step(20, vx - 100, vy + 226, 0);
        ba_step(away[i], vx, vy + 226, 0);
        ba_step(back[i], -1, 0, MOUSEEVENTF_LEFTUP);
        ba_run(n);
        BA_END(0);
    }
    /* 只禁用一头以后再设范围：还禁不禁用 */
    EnableScrollBar(ba_top, SB_VERT, ESB_DISABLE_RTDN);
    ba_reset();
    memset(&sb, 0, sizeof sb);
    sb.cbSize = sizeof sb;
    GetScrollBarInfo(ba_top, OBJID_VSCROLL, &sb);
    printf("Window/ba_enable_kept\treset=%lx,%lx,%lx", (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1], (unsigned long)sb.rgstate[5]);
    SetScrollPos(ba_top, SB_VERT, 5, TRUE);
    GetScrollBarInfo(ba_top, OBJID_VSCROLL, &sb);
    printf(" pos=%lx,%lx,%lx", (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1], (unsigned long)sb.rgstate[5]);
    EnableScrollBar(ba_top, SB_VERT, ESB_DISABLE_BOTH);
    ba_reset();
    GetScrollBarInfo(ba_top, OBJID_VSCROLL, &sb);
    printf(" both=%lx,%lx,%lx", (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1], (unsigned long)sb.rgstate[5]);
    EnableScrollBar(ba_top, SB_VERT, ESB_DISABLE_BOTH);
    si.cbSize = sizeof si;
    si.fMask = SIF_ALL | SIF_DISABLENOSCROLL;
    si.nMin = 0;
    si.nMax = 100;
    si.nPage = 20;
    si.nPos = 30;
    SetScrollInfo(ba_top, SB_VERT, &si, TRUE);
    GetScrollBarInfo(ba_top, OBJID_VSCROLL, &sb);
    printf(" flag=%lx,%lx,%lx\n", (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1], (unsigned long)sb.rgstate[5]);
    EnableScrollBar(ba_top, SB_VERT, ESB_ENABLE_BOTH);
    /* 按住槽，滑块追到光标下面就停 */
    ba_follow = 1;
    ba_reset();
    ba_step(20, vx, vy + 190, 0);
    ba_step(40, -1, 0, MOUSEEVENTF_LEFTDOWN);
    ba_step(1200, -1, 0, MOUSEEVENTF_LEFTUP);
    ba_run("ba_hold_page");
    BA_END(0);
    ba_follow = 0;
    /* 禁用的：点了没反应 */
    ba_reset();
    EnableScrollBar(ba_top, SB_VERT, ESB_DISABLE_RTDN);
    BA_CLICK("ba_disabled_down", vx, vy + 226);
    BA_CLICK("ba_disabled_up", vx, vy + 39);
    BA_CLICK("ba_disabled_page", vx, vy + 200);
    EnableScrollBar(ba_top, SB_VERT, ESB_DISABLE_BOTH);
    BA_CLICK("ba_disabled_both", vx, vy + 226);
    BA_CLICK("ba_disabled_thumb", vx, vy + 110);
    EnableScrollBar(ba_top, SB_VERT, ESB_ENABLE_BOTH);
    /* 带 SIF_DISABLENOSCROLL 用不着的：信息、以后又用得着 */
    si.cbSize = sizeof si;
    si.fMask = SIF_ALL | SIF_DISABLENOSCROLL;
    si.nMin = 0;
    si.nMax = 10;
    si.nPage = 20;
    si.nPos = 0;
    SetScrollInfo(ba_top, SB_VERT, &si, TRUE);
    memset(&sb, 0, sizeof sb);
    sb.cbSize = sizeof sb;
    GetScrollBarInfo(ba_top, OBJID_VSCROLL, &sb);
    printf("Window/ba_noscroll\tline=%d thumb=%d,%d state=%lx,%lx,%lx,%lx,%lx,%lx", sb.dxyLineButton, sb.xyThumbTop, sb.xyThumbBottom, (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1], (unsigned long)sb.rgstate[2], (unsigned long)sb.rgstate[3], (unsigned long)sb.rgstate[4], (unsigned long)sb.rgstate[5]);
    a = EnableScrollBar(ba_top, SB_VERT, ESB_DISABLE_BOTH);
    si.nMax = 100;
    SetScrollInfo(ba_top, SB_VERT, &si, TRUE);
    GetScrollBarInfo(ba_top, OBJID_VSCROLL, &sb);
    printf(" again=%d thumb=%d,%d state=%lx,%lx,%lx,%lx,%lx,%lx", a, sb.xyThumbTop, sb.xyThumbBottom, (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1], (unsigned long)sb.rgstate[2], (unsigned long)sb.rgstate[3], (unsigned long)sb.rgstate[4], (unsigned long)sb.rgstate[5]);
    ShowScrollBar(ba_top, SB_VERT, FALSE);
    a = GetScrollBarInfo(ba_top, OBJID_VSCROLL, &sb);
    printf(" hidden=%d thumb=%d,%d state=%lx,%lx\n", a, sb.xyThumbTop, sb.xyThumbBottom, (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1]);
    ShowScrollBar(ba_top, SB_VERT, TRUE);
    /* 太矮的窗口：箭头、滑块多大 */
    for (i = 0; i < 6; i++) {
        static const int high[] = {110, 100, 90, 80, 70, 60};
        SetWindowPos(ba_top, NULL, 0, 0, 340, high[i], SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        ba_reset();
        GetScrollBarInfo(ba_top, OBJID_VSCROLL, &sb);
        printf("Window/ba_short_%d\trect=%ld,%ld line=%d thumb=%d,%d state=%lx,%lx,%lx,%lx,%lx,%lx\n", i, sb.rcScrollBar.right - sb.rcScrollBar.left, sb.rcScrollBar.bottom - sb.rcScrollBar.top, sb.dxyLineButton, sb.xyThumbTop, sb.xyThumbBottom,
               (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1], (unsigned long)sb.rgstate[2], (unsigned long)sb.rgstate[3], (unsigned long)sb.rgstate[4], (unsigned long)sb.rgstate[5]);
    }
    SetWindowPos(ba_top, NULL, 0, 0, 340, 260, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    /* 滑块多大：页各种大小、位置 */
    {
        static const int sets[][4] = {{0, 1000, 1, 0}, {0, 1000, 50, 0}, {0, 1000, 50, 950}, {0, 1000, 50, 951}, {0, 1000, 500, 123}, {0, 9999, 10, 5000}, {0, 9, 9, 1}, {0, 9, 5, 2}, {-50, 50, 10, 0}, {0, 1000, 0, 500}, {0, 2, 0, 1}, {0, 37, 7, 13}, {0, 1000, 60, 700}, {0, 1000, 70, 333}};
        for (i = 0; i < (int)(sizeof sets / sizeof sets[0]); i++) {
            si.fMask = SIF_ALL;
            si.nMin = sets[i][0];
            si.nMax = sets[i][1];
            si.nPage = (UINT)sets[i][2];
            si.nPos = sets[i][3];
            SetScrollInfo(ba_top, SB_VERT, &si, TRUE);
            GetScrollBarInfo(ba_top, OBJID_VSCROLL, &sb);
            printf("Window/ba_thumb_%d\trect=%ld thumb=%d,%d state=%lx,%lx\n", i, sb.rcScrollBar.bottom - sb.rcScrollBar.top, sb.xyThumbTop, sb.xyThumbBottom, (unsigned long)sb.rgstate[2], (unsigned long)sb.rgstate[4]);
        }
    }
    ShowScrollBar(ba_top, SB_BOTH, FALSE);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);

    /* 控件：刚建的样子、多大（照样式贴边）、消息、键盘 */
    ba_ctl = CreateWindowExW(0, L"SCROLLBAR", L"", WS_CHILD | WS_VISIBLE | SBS_HORZ, 10, 150, 200, 17, ba_top, (HMENU)11, wc.hInstance, NULL);
    ba_v = CreateWindowExW(0, L"SCROLLBAR", L"", WS_CHILD | WS_VISIBLE | SBS_VERT, 250, 10, 17, 160, ba_top, (HMENU)12, wc.hInstance, NULL);
    printf("Window/ba_ctl_fresh\t");
    ba_info("info", ba_ctl, SB_CTL);
    ba_info("asvert", ba_ctl, SB_VERT);
    printf(" range=");
    a = b = -7;
    i = GetScrollRange(ba_ctl, SB_CTL, &a, &b);
    printf("%d:%d,%d pos=%d style=%lx dlg=%llx", i, a, b, GetScrollPos(ba_ctl, SB_CTL), (unsigned long)GetWindowLongW(ba_ctl, GWL_STYLE), (unsigned long long)SendMessageW(ba_ctl, WM_GETDLGCODE, 0, 0));
    ba_info("top", ba_top, SB_CTL);
    printf("\n");
    {
        static const struct { DWORD style; int x, y, w, h; } made[] = {
            {SBS_HORZ | SBS_TOPALIGN, 5, 5, 100, 60}, {SBS_HORZ | SBS_BOTTOMALIGN, 5, 5, 100, 60}, {SBS_VERT | SBS_LEFTALIGN, 5, 5, 60, 100}, {SBS_VERT | SBS_RIGHTALIGN, 5, 5, 60, 100},
            {SBS_SIZEBOX, 5, 5, 60, 60}, {SBS_SIZEBOX | SBS_SIZEBOXTOPLEFTALIGN, 5, 5, 60, 60}, {SBS_SIZEBOX | SBS_SIZEBOXBOTTOMRIGHTALIGN, 5, 5, 60, 60}, {SBS_SIZEGRIP | SBS_SIZEBOXBOTTOMRIGHTALIGN, 5, 5, 60, 60}};
        for (i = 0; i < 8; i++) {
            char n[8];
            w = CreateWindowExW(0, L"SCROLLBAR", L"", WS_CHILD | WS_VISIBLE | made[i].style, made[i].x, made[i].y, made[i].w, made[i].h, ba_top, NULL, wc.hInstance, NULL);
            snprintf(n, sizeof n, "a%d", i);
            printf("Window/ba_ctl_align_%d\t", i);
            ba_where(n, w);
            GetClientRect(w, &c);
            printf(" client=%ld,%ld style=%lx hit=%lld", c.right, c.bottom, (unsigned long)GetWindowLongW(w, GWL_STYLE), (long long)SendMessageW(w, WM_NCHITTEST, 0, 0));
            printf(" cursor=%d\n", GetClassLongPtrW(w, GCLP_HCURSOR) == (ULONG_PTR)LoadCursorW(NULL, (LPCWSTR)IDC_ARROW));
            DestroyWindow(w);
        }
    }
    a = (int)SendMessageW(ba_ctl, SBM_SETRANGE, 10, 60);
    b = (int)SendMessageW(ba_ctl, SBM_SETPOS, 20, TRUE);
    printf("Window/ba_ctl_messages\tsetrange=%d setpos=%d getpos=%lld", a, b, (long long)SendMessageW(ba_ctl, SBM_GETPOS, 0, 0));
    a = b = 0;
    i = (int)SendMessageW(ba_ctl, SBM_GETRANGE, (WPARAM)&a, (LPARAM)&b);
    printf(" getrange=%d:%d,%d", i, a, b);
    printf(" setpos2=%lld", (long long)SendMessageW(ba_ctl, SBM_SETPOS, 30, FALSE));
    printf(" redraw=%lld", (long long)SendMessageW(ba_ctl, SBM_SETRANGEREDRAW, 0, 100));
    si.cbSize = sizeof si;
    si.fMask = SIF_ALL;
    si.nMin = 0;
    si.nMax = 100;
    si.nPage = 20;
    si.nPos = 95;
    printf(" setinfo=%lld", (long long)SendMessageW(ba_ctl, SBM_SETSCROLLINFO, TRUE, (LPARAM)&si));
    memset(&si, 0, sizeof si);
    si.cbSize = sizeof si;
    si.fMask = SIF_ALL;
    i = (int)SendMessageW(ba_ctl, SBM_GETSCROLLINFO, 0, (LPARAM)&si);
    printf(" getinfo=%d:%d,%d,%u,%d", i, si.nMin, si.nMax, si.nPage, si.nPos);
    sb.cbSize = sizeof sb;
    i = (int)SendMessageW(ba_ctl, SBM_GETSCROLLBARINFO, 0, (LPARAM)&sb);
    GetWindowRect(ba_ctl, &r);
    printf(" barinfo=%d rect=%ld,%ld line=%d thumb=%d,%d state=%lx,%lx,%lx,%lx,%lx,%lx", i, sb.rcScrollBar.left - r.left, sb.rcScrollBar.right - r.left, sb.dxyLineButton, sb.xyThumbTop, sb.xyThumbBottom, (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1], (unsigned long)sb.rgstate[2], (unsigned long)sb.rgstate[3], (unsigned long)sb.rgstate[4], (unsigned long)sb.rgstate[5]);
    i = GetScrollBarInfo(ba_ctl, OBJID_CLIENT, &sb);
    printf(" call=%d,%d,%d", i, sb.xyThumbTop, sb.xyThumbBottom);
    i = (int)SendMessageW(ba_ctl, SBM_ENABLE_ARROWS, ESB_DISABLE_LTUP, 0);
    a = (int)SendMessageW(ba_ctl, SBM_ENABLE_ARROWS, ESB_DISABLE_LTUP, 0);
    printf(" arrows=%d,%d", i, a);
    i = EnableScrollBar(ba_ctl, SB_CTL, ESB_ENABLE_BOTH);
    printf(" enable=%d\n", i);
    /* 控件用不着、又用得着：藏不藏、禁不禁用 */
    ba_reset();
    si.fMask = SIF_ALL;
    si.nMin = 0;
    si.nMax = 10;
    si.nPage = 20;
    si.nPos = 0;
    SetScrollInfo(ba_ctl, SB_CTL, &si, TRUE);
    printf("Window/ba_ctl_noneed\tvisible=%d enabled=%d", IsWindowVisible(ba_ctl), IsWindowEnabled(ba_ctl));
    si.fMask = SIF_ALL | SIF_DISABLENOSCROLL;
    SetScrollInfo(ba_ctl, SB_CTL, &si, TRUE);
    printf(" disable=%d,%d", IsWindowVisible(ba_ctl), IsWindowEnabled(ba_ctl));
    ba_reset();
    printf(" back=%d,%d", IsWindowVisible(ba_ctl), IsWindowEnabled(ba_ctl));
    a = ShowScrollBar(ba_ctl, SB_CTL, FALSE);
    printf(" show=%d,%d", a, IsWindowVisible(ba_ctl));
    ShowScrollBar(ba_ctl, SB_CTL, TRUE);
    EnableWindow(ba_ctl, FALSE);
    GetScrollBarInfo(ba_ctl, OBJID_CLIENT, &sb);
    printf(" window_off=%lx,%lx,%lx", (unsigned long)sb.rgstate[0], (unsigned long)sb.rgstate[1], (unsigned long)sb.rgstate[5]);
    EnableWindow(ba_ctl, TRUE);
    printf(" both=%d", EnableScrollBar(ba_ctl, SB_CTL, ESB_DISABLE_BOTH));
    printf(" enabled=%d", IsWindowEnabled(ba_ctl));
    EnableScrollBar(ba_ctl, SB_CTL, ESB_ENABLE_BOTH);
    printf(" enabled=%d\n", IsWindowEnabled(ba_ctl));
    /* 键盘 */
    {
        static const WORD keys[] = {VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_PRIOR, VK_NEXT, VK_HOME, VK_END, VK_SPACE};
        ba_reset();
        for (i = 0; i < 9; i++) {
            ba_log[0] = 0;
            ba_on = 1;
            SendMessageW(ba_ctl, WM_KEYDOWN, keys[i], 1);
            ba_put(" /");
            SendMessageW(ba_ctl, WM_KEYUP, keys[i], 1);
            ba_put(" /");
            SendMessageW(ba_v, WM_KEYDOWN, keys[i], 1);
            SendMessageW(ba_v, WM_KEYUP, keys[i], 1);
            ba_on = 0;
            printf("Window/ba_ctl_key_%d\t%s\n", i, ba_log[0] ? ba_log + 1 : "-");
        }
    }
    /* 控件上点：有没有拿焦点 */
    ba_reset();
    SetFocus(ba_top);
    GetWindowRect(ba_ctl, &r);
    BA_CLICK("ba_ctl_right", r.right - 8, r.top + 8);
    printf("Window/ba_ctl_focus\t%d\n", GetFocus() == ba_ctl);
    BA_CLICK("ba_ctl_page", r.right - 30, r.top + 8);
    ba_follow = 1;
    ba_reset();
    memset(&sb, 0, sizeof sb);
    sb.cbSize = sizeof sb;
    GetScrollBarInfo(ba_ctl, OBJID_CLIENT, &sb);
    a = r.left + (sb.xyThumbTop + sb.xyThumbBottom) / 2;
    ba_step(20, a, r.top + 8, 0);
    ba_step(40, -1, 0, MOUSEEVENTF_LEFTDOWN);
    ba_step(40, a + 20, r.top + 8, 0);
    ba_step(40, a + 40, r.top + 8, 0);
    ba_step(40, -1, 0, MOUSEEVENTF_LEFTUP);
    ba_run("ba_ctl_drag");
    printf(" pos=%d\n", GetScrollPos(ba_ctl, SB_CTL));
    SetFocus(ba_top);
    SetWindowLongW(ba_ctl, GWL_STYLE, GetWindowLongW(ba_ctl, GWL_STYLE) | WS_TABSTOP);
    BA_CLICK("ba_ctl_tabstop", r.left + 8, r.top + 8);
    printf("Window/ba_ctl_tab_focus\t%d\n", GetFocus() == ba_ctl);
    GetWindowRect(ba_v, &r);
    BA_CLICK("ba_ctl_v_up", r.left + 8, r.top + 8);
    ba_follow = 0;
    printf("Window/ba_metrics\tsizes=%d,%d,%d,%d,%d,%d,%d,%d\n", GetSystemMetrics(SM_CXVSCROLL), GetSystemMetrics(SM_CYHSCROLL), GetSystemMetrics(SM_CYVTHUMB), GetSystemMetrics(SM_CXHTHUMB), GetSystemMetrics(SM_CYVSCROLL), GetSystemMetrics(SM_CXHSCROLL), GetSystemMetrics(SM_CXMINTRACK), GetSystemMetrics(SM_CXDRAG));
    DestroyWindow(ba_ctl);
    DestroyWindow(ba_v);
    DestroyWindow(ba_top);
    ba_ctl = ba_v = ba_top = NULL;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}
