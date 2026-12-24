/* SPDX-License-Identifier: MIT
 * 最大化、最小化的第二批题（v5-94，接着 w_zoom.h，用它的窗口和记法）：问最大最小时给的是什么、建窗口就带着 WS_MAXIMIZE 的消息、
 * 看得见的再显示一遍、最小化以后谁在上面谁是活动窗口、主人最小化时它的弹窗、程序自己画的标题栏和右下角拖起来
 * （文档「MINMAXINFO」「CreateWindowExW」「ShowWindow」「WM_SHOWWINDOW」「WM_SYSCOMMAND」「SPI_SETDRAGFULLWINDOWS」）。
 * window.c 在 main 前包含 w_zoom.h 以后包含这个文件，调 probe_zoom2()。 */

static HWND zn_w, zn_pop;
static int zn_grip;
static char zn_info[400];

/* WINDOWPOS 的 hwndInsertAfter 是谁。别的程序、输入法的窗口（每台机器不一样）往上找到自己的一个（w 自己不算），没有就是最上面 */
static const char *zn_name(HWND h, HWND w)
{
    if (h == HWND_BOTTOM) return "bottom";
    for (; h && h != HWND_TOPMOST && h != HWND_NOTOPMOST; h = GetWindow(h, GW_HWNDPREV)) {
        if (h == w) continue;
        if (h == zm_other) return "other";
        if (h == zn_pop) return "pop";
        if (h == zn_w) return "main";
    }
    return "top";
}

static LRESULT CALLBACK zn_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char text[100], r[60];
    if (m == WM_GETMINMAXINFO && !zn_info[0]) {
        const MINMAXINFO *i = (const MINMAXINFO *)lp;
        int sw = zm_screen.right, sh = zm_screen.bottom;
        snprintf(zn_info, sizeof zn_info, "size=S%+ld%+ld pos=%ld,%ld min=%ld,%ld max=S%+ld%+ld", i->ptMaxSize.x - sw, i->ptMaxSize.y - sh, i->ptMaxPosition.x,
                 i->ptMaxPosition.y, i->ptMinTrackSize.x, i->ptMinTrackSize.y, i->ptMaxTrackSize.x - sw, i->ptMaxTrackSize.y - sh);
    }
    if (zm_on) switch (m) {
    case WM_WINDOWPOSCHANGING: case WM_WINDOWPOSCHANGED: {
        const WINDOWPOS *p = (const WINDOWPOS *)lp;
        zm_rect(r, sizeof r, p->x, p->y, p->cx, p->cy);
        snprintf(text, sizeof text, "%s%02x[%s %x %s]", w == zn_pop ? "p:" : "", m, r, p->flags,
                 zn_name(p->hwndInsertAfter, w));
        zm_add(text);
        break;
    }
    case WM_SIZE: case WM_SHOWWINDOW: case WM_ACTIVATE: case WM_NCACTIVATE: case WM_ACTIVATEAPP: case WM_QUERYOPEN: case WM_NCCALCSIZE:
        snprintf(text, sizeof text, m == WM_SHOWWINDOW ? "%s%02x(%x,%d)" : "%s%02x(%x)", w == zn_pop ? "p:" : "", m, (unsigned)LOWORD(wp), (int)lp); zm_add(text);
        break;
    case WM_SYSCOMMAND:
        snprintf(text, sizeof text, "112(%x,%d)", (unsigned)wp, lp != 0); zm_add(text);
        break;
    case WM_SIZING: case WM_MOVING:
        snprintf(text, sizeof text, "%x(%x)", m, (unsigned)wp); zm_add(text);
        break;
    case WM_MOVE: case WM_GETMINMAXINFO: case WM_SETFOCUS: case WM_KILLFOCUS: case WM_NCPAINT: case WM_ERASEBKGND: case WM_ENTERSIZEMOVE: case WM_EXITSIZEMOVE:
    case WM_CAPTURECHANGED: case WM_CREATE: case WM_NCCREATE: case WM_LBUTTONUP: case WM_NCLBUTTONDOWN: case WM_NCLBUTTONUP: case WM_LBUTTONDOWN: case WM_CANCELMODE:
        if (zn_grip && (m == WM_NCPAINT || m == WM_ERASEBKGND)) break;
        snprintf(text, sizeof text, "%s%02x", w == zn_pop ? "p:" : "", m); zm_add(text);
        break;
    default: break;
    }
    if (m == WM_LBUTTONDOWN && zn_grip) {
        /* Qt 的拖角、程序自己画的标题栏都这么做 */
        ReleaseCapture();
        if (zn_grip == 1) PostMessageW(w, WM_SYSCOMMAND, SC_SIZE | 8, 0);
        else if (zn_grip == 2) SendMessageW(w, WM_NCLBUTTONDOWN, HTCAPTION, 0);
        else if (zn_grip == 3) SendMessageW(w, WM_SYSCOMMAND, SC_MOVE | HTCAPTION, 0);
        else SendMessageW(w, WM_SYSCOMMAND, SC_SIZE | 4, 0);
        return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static HWND zn_make(DWORD style, DWORD ex, HWND parent, int log)
{
    HWND made;
    if (log) zm_begin();
    zn_info[0] = 0;
    made = CreateWindowExW(ex, L"KeainieZoom2", L"", style, 60, 50, 300, 200, parent, NULL, GetModuleHandleW(NULL), NULL);
    zm_on = 0;
    return made;
}

/* 从上往下：自己的几个窗口；活动、焦点、前台 */
static void zn_state(const char *name)
{
    HWND h = GetTopWindow(NULL), a = GetActiveWindow(), f = GetFocus(), g = GetForegroundWindow();
    char order[200] = "";
    zm_on = 0;
    for (; h; h = GetWindow(h, GW_HWNDNEXT)) if (h == zn_w || h == zn_pop || h == zm_other) strcat(order, h == zn_w ? " w" : h == zn_pop ? " p" : " o");
    printf("Window/zn_%s\torder=%s active=%s focus=%s fore=%s pop=%d | msgs%s\n", name, order + (order[0] == ' '), a == zn_w ? "w" : a == zm_other ? "o" : a == zn_pop ? "p" : a ? "?" : "-",
           f == zn_w ? "w" : f == zm_other ? "o" : f == zn_pop ? "p" : f ? "?" : "-", g == zn_w ? "w" : g == zm_other ? "o" : g == zn_pop ? "p" : g ? "?" : "-",
           zn_pop ? IsWindowVisible(zn_pop) != 0 : -1, zm_used ? zm_log : " -");
}

static void zn_show(const char *name, HWND w, int command) { zm_begin(); ShowWindow(w, command); zn_state(name); }

static void zn_drag(const char *name, int how, BOOL full)
{
    HANDLE t;
    RECT r;
    BOOL old = FALSE;
    char kept[3000] = "", last[100] = "", *word;
    SystemParametersInfoW(SPI_GETDRAGFULLWINDOWS, 0, &old, 0);
    SystemParametersInfoW(SPI_SETDRAGFULLWINDOWS, (UINT)full, NULL, 0);
    zn_w = zn_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, NULL, 0);
    SetForegroundWindow(zn_w);
    SetCursorPos(200, 150);
    zm_pump(100);
    zn_grip = how;
    zm_begin();
    t = CreateThread(NULL, 0, zm_dragger, NULL, 0, NULL);
    while (MsgWaitForMultipleObjects(1, &t, FALSE, INFINITE, QS_ALLINPUT) == WAIT_OBJECT_0 + 1) zm_pump(1);
    CloseHandle(t);
    zm_pump(100);
    zm_on = zn_grip = 0;
    GetWindowRect(zn_w, &r);
    /* 位置每回不一样：方括号里的只留标志；连着重复的一段合成一个 */
    for (word = strtok(zm_log, " "); word; word = strtok(NULL, " ")) {
        if (strchr(word, '[')) { *strchr(word, '[') = 0; }
        else if (strchr(word, ']')) continue;
        if (strstr(kept, word) && strcmp(word, "215") && strcmp(word, "202")) { if (strcmp(last, "..")) { strcat(kept, " .."); strcpy(last, ".."); } continue; }
        if (strlen(word) == 4 && strspn(word, "0123456789abcdef") == 4) continue;
        strcat(kept, " "); strcat(kept, word); snprintf(last, sizeof last, "%s", word);
    }
    printf("Window/zn_%s\trect=%ld,%ld,%ldx%ld msgs%s\n", name, r.left, r.top, r.right - r.left, r.bottom - r.top, kept);
    DestroyWindow(zn_w); zn_w = NULL;
    SystemParametersInfoW(SPI_SETDRAGFULLWINDOWS, (UINT)old, NULL, 0);
}

static void probe_zoom2(void)
{
    static const struct { const char *name; DWORD style, ex; } kinds[] = {
        {"overlapped", WS_OVERLAPPEDWINDOW, 0}, {"popup", WS_POPUP, 0}, {"popup_thick", WS_POPUP | WS_THICKFRAME, 0}, {"popup_border", WS_POPUP | WS_BORDER, 0},
        {"popup_caption_box", WS_POPUP | WS_CAPTION | WS_MAXIMIZEBOX, 0}, {"dialog", WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME}, {"tool", WS_OVERLAPPEDWINDOW, WS_EX_TOOLWINDOW}};
    WNDCLASSEXW wc;
    HWND kid, one, two;
    RECT a, b;
    WINDOWPLACEMENT p;
    size_t i;
    char rect[60];

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = zn_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieZoom2";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassExW(&wc);
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &zm_work, 0);
    SetRect(&zm_screen, 0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));

    /* 问最大最小时给的五样；最大化以后的矩形 */
    for (i = 0; i < sizeof kinds / sizeof *kinds; i++) {
        zn_w = zn_make(kinds[i].style | WS_VISIBLE, kinds[i].ex, NULL, 0);
        zn_info[0] = 0;
        ShowWindow(zn_w, SW_SHOWMAXIMIZED);
        GetWindowRect(zn_w, &a);
        zm_rect(rect, sizeof rect, a.left, a.top, a.right - a.left, a.bottom - a.top);
        printf("Window/zn_info_%s\t%s rect=%s\n", kinds[i].name, zn_info, rect);
        DestroyWindow(zn_w);
    }
    zm_other = zn_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, NULL, 0);
    SetWindowPos(zm_other, NULL, 400, 50, 200, 150, SWP_NOZORDER);
    kid = zn_make(WS_CHILD | WS_CAPTION | WS_THICKFRAME | WS_VISIBLE, 0, zm_other, 0);
    zn_info[0] = 0; ShowWindow(kid, SW_SHOWMAXIMIZED);
    printf("Window/zn_info_child\t%s\n", zn_info);
    DestroyWindow(kid);

    /* 建的时候就带着 */
    zn_w = zn_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_MAXIMIZE, 0, NULL, 1); zn_state("create_max"); DestroyWindow(zn_w);
    zn_w = zn_make(WS_OVERLAPPEDWINDOW | WS_MAXIMIZE, 0, NULL, 1); zn_state("create_max_hidden"); DestroyWindow(zn_w);
    zn_w = zn_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_MINIMIZE, 0, NULL, 1); zn_state("create_min"); DestroyWindow(zn_w);
    zn_w = zn_make(WS_OVERLAPPEDWINDOW | WS_MINIMIZE, 0, NULL, 1); zn_state("create_min_hidden"); DestroyWindow(zn_w);
    zn_w = zn_make(WS_POPUP | WS_VISIBLE | WS_MAXIMIZE, 0, NULL, 1); zn_state("create_max_popup"); DestroyWindow(zn_w);

    /* 看得见的再显示一遍：在最上面时、在别人下面时 */
    zn_w = zn_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, NULL, 0);
    zn_show("top_show", zn_w, SW_SHOW); zn_show("top_showna", zn_w, SW_SHOWNA); zn_show("top_noactivate", zn_w, SW_SHOWNOACTIVATE); zn_show("top_normal", zn_w, SW_SHOWNORMAL);
    SetForegroundWindow(zm_other); zn_show("under_show", zn_w, SW_SHOW);
    SetForegroundWindow(zm_other); zn_show("under_normal", zn_w, SW_SHOWNORMAL);
    SetForegroundWindow(zm_other); zn_show("under_restore", zn_w, SW_RESTORE);
    SetForegroundWindow(zm_other); zn_show("under_showna", zn_w, SW_SHOWNA);
    SetForegroundWindow(zm_other); zn_show("under_noactivate", zn_w, SW_SHOWNOACTIVATE);
    SetForegroundWindow(zm_other); zn_show("under_max", zn_w, SW_SHOWMAXIMIZED); ShowWindow(zn_w, SW_RESTORE);

    /* 最小化以后谁在上面、谁是活动窗口 */
    SetForegroundWindow(zn_w); zn_show("min", zn_w, SW_MINIMIZE); zn_show("min_restore", zn_w, SW_RESTORE);
    zn_show("showmin", zn_w, SW_SHOWMINIMIZED); zn_show("showmin_restore", zn_w, SW_RESTORE);
    zn_show("minnoactive", zn_w, SW_SHOWMINNOACTIVE); zn_show("minnoactive_restore", zn_w, SW_RESTORE);
    SetForegroundWindow(zm_other); zn_show("under_min", zn_w, SW_MINIMIZE); zn_show("under_min_restore", zn_w, SW_RESTORE);
    zm_begin(); CloseWindow(zn_w); zn_state("closewindow"); zm_begin(); OpenIcon(zn_w); zn_state("openicon");
    ShowWindow(zn_w, SW_MINIMIZE); zm_begin(); SetForegroundWindow(zn_w); zn_state("min_foreground");
    /* 最小化着摆 */
    zm_begin(); SetWindowPos(zn_w, NULL, 77, 88, 210, 190, SWP_NOZORDER | SWP_NOACTIVATE); zn_state("min_place");
    GetWindowRect(zn_w, &a); memset(&p, 0, sizeof p); p.length = sizeof p; GetWindowPlacement(zn_w, &p);
    printf("Window/zn_min_place_rect\t%ld,%ld,%ldx%ld show=%u min=%ld,%ld normal=%ld,%ld,%ld,%ld\n", a.left, a.top, a.right - a.left, a.bottom - a.top, p.showCmd, p.ptMinPosition.x,
           p.ptMinPosition.y, p.rcNormalPosition.left, p.rcNormalPosition.top, p.rcNormalPosition.right, p.rcNormalPosition.bottom);
    ShowWindow(zn_w, SW_RESTORE);

    /* 只剩它一个 */
    ShowWindow(zm_other, SW_HIDE); SetForegroundWindow(zn_w); zn_show("alone_min", zn_w, SW_MINIMIZE); zn_show("alone_restore", zn_w, SW_RESTORE); ShowWindow(zm_other, SW_SHOWNA);

    /* 有弹窗的主人 */
    zn_pop = CreateWindowExW(0, L"KeainieZoom2", L"", WS_POPUP | WS_CAPTION | WS_VISIBLE, 90, 90, 100, 80, zn_w, NULL, GetModuleHandleW(NULL), NULL);
    SetForegroundWindow(zn_w); zn_show("owner_min", zn_w, SW_MINIMIZE); zn_show("owner_restore", zn_w, SW_RESTORE);
    zn_show("owner_max", zn_w, SW_SHOWMAXIMIZED); zn_show("owner_max_restore", zn_w, SW_RESTORE); zn_show("owner_hide", zn_w, SW_HIDE); zn_show("owner_show", zn_w, SW_SHOW);
    zn_show("owned_min", zn_pop, SW_MINIMIZE);
    GetWindowRect(zn_pop, &a); zm_rect(rect, sizeof rect, a.left, a.top, a.right - a.left, a.bottom - a.top); printf("Window/zn_owned_min_rect\t%s\n", rect);
    DestroyWindow(zn_pop); zn_pop = NULL; DestroyWindow(zn_w); zn_w = NULL;

    /* 工具窗口最小化一个挨一个排 */
    one = zn_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, WS_EX_TOOLWINDOW, NULL, 0); two = zn_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, WS_EX_TOOLWINDOW, NULL, 0);
    ShowWindow(one, SW_MINIMIZE); ShowWindow(two, SW_MINIMIZE); GetWindowRect(one, &a); GetWindowRect(two, &b);
    printf("Window/zn_tools\t%ld,%ld,%ldx%ld %ld,%ld,%ldx%ld\n", a.left, a.top, a.right - a.left, a.bottom - a.top, b.left, b.top, b.right - b.left, b.bottom - b.top);
    DestroyWindow(one); DestroyWindow(two);

    /* 自己画的拖角、标题栏 */
    zn_drag("grip", 1, FALSE); zn_drag("grip_full", 1, TRUE); zn_drag("grip_topleft_full", 4, TRUE);
    zn_drag("own_caption", 2, FALSE); zn_drag("own_caption_full", 2, TRUE); zn_drag("own_syscommand_full", 3, TRUE);
    DestroyWindow(zm_other); zm_other = NULL;
    UnregisterClassW(L"KeainieZoom2", GetModuleHandleW(NULL));
}
