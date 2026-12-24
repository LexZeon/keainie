/* SPDX-License-Identifier: MIT
 * 最大化、最小化、还原（v5-94；文档「ShowWindow」「WM_SYSCOMMAND」「WM_SIZE」「WM_GETMINMAXINFO」「MINMAXINFO」「GetWindowPlacement」
 * 「WINDOWPLACEMENT」「IsZoomed」「IsIconic」「WM_NCLBUTTONDBLCLK」「WM_ENTERSIZEMOVE」「WM_SIZING」「WM_MOVING」）。
 * 每题做一件事，打：做的那一下答什么；窗口的矩形（盖满工作区的记成 W 加离工作区四边差多少，别的是屏幕坐标）、客户区多大、
 * 样式里有 X（WS_MAXIMIZE）、N（WS_MINIMIZE）、V（WS_VISIBLE）；GetWindowPlacement 的 showCmd、flags、平常的位置；收到的消息。
 * zm_drag_*：按住标题栏、右下角拖，由另一条线程用 SendInput 动鼠标，拖的那几下只数有没有。
 * window.c 在 main 前包含这个文件，调 probe_zoom()。 */

static HWND zm_w, zm_other;
static char zm_log[3000];
static size_t zm_used;
static int zm_on, zm_limit, zm_brief, zm_sizing, zm_moving;
static RECT zm_work, zm_screen;

static void zm_rect(char *out, size_t room, int x, int y, int cx, int cy)
{
    int ww = zm_work.right - zm_work.left, wh = zm_work.bottom - zm_work.top;
    int sw = zm_screen.right - zm_screen.left, sh = zm_screen.bottom - zm_screen.top;
    if (cx == sw && cy == sh && x == zm_screen.left && y == zm_screen.top) snprintf(out, room, "S");
    else if (cx >= ww && cy >= wh - 60) snprintf(out, room, "W%+d%+d%+d%+d", x - (int)zm_work.left, y - (int)zm_work.top, x + cx - (int)zm_work.right, y + cy - (int)zm_work.bottom);
    else snprintf(out, room, "%d,%d,%dx%d", x, y, cx, cy);
}

static void zm_add(const char *text)
{
    size_t n = strlen(text);
    if (zm_used + n + 2 < sizeof zm_log) { zm_log[zm_used++] = ' '; memcpy(zm_log + zm_used, text, n + 1); zm_used += n; }
}

static LRESULT CALLBACK zm_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char text[100], r[60];
    LRESULT back;
    if (zm_limit && m == WM_GETMINMAXINFO) {
        MINMAXINFO *i = (MINMAXINFO *)lp;
        i->ptMaxPosition.x = 11; i->ptMaxPosition.y = 22; i->ptMaxSize.x = 333; i->ptMaxSize.y = 244;
        if (zm_limit > 1) { i->ptMaxTrackSize.x = 300; i->ptMaxTrackSize.y = 200; }
        return 0;
    }
    if (zm_on && w == zm_w) switch (m) {
    case WM_WINDOWPOSCHANGING: case WM_WINDOWPOSCHANGED: {
        const WINDOWPOS *p = (const WINDOWPOS *)lp;
        if (zm_brief) { if (m == WM_WINDOWPOSCHANGING) break; zm_add("47"); break; }
        zm_rect(r, sizeof r, p->x, p->y, p->cx, p->cy);
        snprintf(text, sizeof text, "%02x[%s %x]", m, r, p->flags); zm_add(text);
        break;
    }
    case WM_SIZE: case WM_SHOWWINDOW: case WM_ACTIVATE: case WM_NCACTIVATE: case WM_ACTIVATEAPP: case WM_QUERYOPEN: case WM_NCCALCSIZE:
        snprintf(text, sizeof text, "%02x(%x)", m, (unsigned)LOWORD(wp)); zm_add(text);
        break;
    case WM_SYSCOMMAND:
        snprintf(text, sizeof text, "112(%x,%d)", (unsigned)wp, lp != 0); zm_add(text);
        break;
    case WM_SIZING:
        if (!zm_sizing++) { snprintf(text, sizeof text, "214(%x)", (unsigned)wp); zm_add(text); }
        break;
    case WM_MOVING:
        if (!zm_moving++) zm_add("216");
        break;
    case WM_NCLBUTTONDOWN: case WM_NCLBUTTONUP: case WM_NCLBUTTONDBLCLK:
        snprintf(text, sizeof text, "%02x(%x)", m, (unsigned)wp); zm_add(text);
        break;
    case WM_MOVE: case WM_GETMINMAXINFO: case WM_SETFOCUS: case WM_KILLFOCUS: case WM_ENTERSIZEMOVE: case WM_EXITSIZEMOVE:
    case WM_CAPTURECHANGED: case WM_CLOSE: case WM_LBUTTONUP: case WM_ENTERIDLE: case WM_NCPAINT: case WM_ERASEBKGND:
        if (zm_brief && (m == WM_GETMINMAXINFO || m == WM_NCPAINT || m == WM_ERASEBKGND)) break;
        snprintf(text, sizeof text, "%02x", m); zm_add(text);
        break;
    default: break;
    }
    if (m == WM_CLOSE) return 0;
    back = DefWindowProcW(w, m, wp, lp);
    return back;
}

static void zm_pump(int ms)
{
    DWORD until = GetTickCount() + (DWORD)ms;
    MSG m;
    do {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    } while ((int)(until - GetTickCount()) > 0);
}

static HWND zm_make(DWORD style, DWORD ex)
{
    if (zm_w) DestroyWindow(zm_w);
    zm_on = 0; zm_limit = 0;
    zm_w = CreateWindowExW(ex, L"KeainieZoom", L"", style, 60, 50, 300, 200, NULL, NULL, GetModuleHandleW(NULL), NULL);
    zm_pump(30);
    return zm_w;
}

static void zm_begin(void) { zm_pump(20); zm_used = 0; zm_log[0] = 0; zm_sizing = zm_moving = 0; zm_on = 1; }

static void zm_end(const char *name, long long answer)
{
    WINDOWPLACEMENT p;
    RECT w, c;
    LONG style;
    char rect[60];
    zm_on = 0;
    memset(&p, 0, sizeof p); p.length = sizeof p;
    GetWindowRect(zm_w, &w); GetClientRect(zm_w, &c); GetWindowPlacement(zm_w, &p);
    style = GetWindowLongW(zm_w, GWL_STYLE);
    zm_rect(rect, sizeof rect, w.left, w.top, w.right - w.left, w.bottom - w.top);
    printf("Window/zm_%s\tret=%lld rect=%s client=%s%ldx%ld %s%s%s zoomed=%d iconic=%d | show=%u flags=%x normal=%ld,%ld,%ld,%ld min=%ld,%ld max=%ld,%ld | msgs%s\n", name, answer, rect,
           c.right >= zm_work.right - zm_work.left ? "W" : "", c.right >= zm_work.right - zm_work.left ? c.right - (zm_work.right - zm_work.left) : c.right,
           c.right >= zm_work.right - zm_work.left ? c.bottom - (zm_work.bottom - zm_work.top) : c.bottom,
           style & WS_VISIBLE ? "V" : "", style & WS_MAXIMIZE ? "X" : "", style & WS_MINIMIZE ? "N" : "", IsZoomed(zm_w) != 0, IsIconic(zm_w) != 0,
           p.showCmd, p.flags, p.rcNormalPosition.left, p.rcNormalPosition.top, p.rcNormalPosition.right, p.rcNormalPosition.bottom,
           p.ptMinPosition.x, p.ptMinPosition.y, p.ptMaxPosition.x, p.ptMaxPosition.y, zm_used ? zm_log : " -");
}

static void zm_show(const char *name, int command)
{
    long long answer;
    zm_begin();
    answer = ShowWindow(zm_w, command) != 0;
    zm_end(name, answer);
}

static void zm_command(const char *name, UINT m, WPARAM wp, LPARAM lp)
{
    long long answer;
    zm_begin();
    answer = SendMessageW(zm_w, m, wp, lp);
    zm_end(name, answer);
}

static void zm_mouse(DWORD flags) { INPUT in; memset(&in, 0, sizeof in); in.type = INPUT_MOUSE; in.mi.dwFlags = flags; SendInput(1, &in, sizeof in); }

static DWORD WINAPI zm_dragger(void *how)
{
    int i, corner = (int)(INT_PTR)how;
    POINT p;
    GetCursorPos(&p);
    Sleep(60);
    zm_mouse(MOUSEEVENTF_LEFTDOWN);
    Sleep(80);
    for (i = 1; i <= 10; i++) { SetCursorPos(p.x + 4 * i, p.y + 3 * i); Sleep(15); }
    if (corner == 2) { keybd_event(VK_ESCAPE, 1, 0, 0); keybd_event(VK_ESCAPE, 1, KEYEVENTF_KEYUP, 0); Sleep(60); }
    zm_mouse(MOUSEEVENTF_LEFTUP);
    return 0;
}

static void zm_drag(const char *name, int x, int y, int how)
{
    HANDLE t;
    zm_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0);
    SetForegroundWindow(zm_w);
    SetCursorPos(x, y);
    zm_pump(100);
    zm_brief = 1;
    zm_begin();
    t = CreateThread(NULL, 0, zm_dragger, (void *)(INT_PTR)how, 0, NULL);
    while (MsgWaitForMultipleObjects(1, &t, FALSE, INFINITE, QS_ALLINPUT) == WAIT_OBJECT_0 + 1) zm_pump(1);
    CloseHandle(t);
    zm_pump(100);
    /* 拖的时候收到几次说不准：连着重复的合成一个 */
    {
        char kept[3000] = "", last[100] = "", *word = strtok(zm_log, " ");
        for (; word; word = strtok(NULL, " ")) if (strcmp(word, last)) { strcat(kept, " "); strcat(kept, word); snprintf(last, sizeof last, "%s", word); }
        strcpy(zm_log, kept); zm_used = strlen(kept);
    }
    zm_end(name, 0);
    zm_brief = 0;
}

static void probe_zoom(void)
{
    WNDCLASSEXW wc;
    BOOL full = 9;
    HWND kid;
    WINDOWPLACEMENT p;

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.style = CS_DBLCLKS; wc.lpfnWndProc = zm_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieZoom";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassExW(&wc);
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &zm_work, 0);
    SetRect(&zm_screen, 0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    SystemParametersInfoW(SPI_GETDRAGFULLWINDOWS, 0, &full, 0);
    printf("Window/zm_metrics\tfull_drag=%d work_at=%ld,%ld bar=%d\n", full, zm_work.left, zm_work.top, zm_screen.bottom != zm_work.bottom);
    zm_other = CreateWindowExW(0, L"KeainieZoom", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 400, 50, 200, 150, NULL, NULL, GetModuleHandleW(NULL), NULL);

    /* 看得见的：最大化、再最大化、还原、再还原；最小化、还原；最大化以后最小化、还原两次 */
    zm_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0); zm_end("start", 0);
    zm_show("max", SW_SHOWMAXIMIZED); zm_show("max_again", SW_SHOWMAXIMIZED); zm_show("restore", SW_RESTORE); zm_show("restore_again", SW_RESTORE);
    zm_show("min", SW_MINIMIZE); zm_show("min_again", SW_MINIMIZE); zm_show("min_restore", SW_RESTORE);
    zm_show("max2", SW_MAXIMIZE); zm_show("max_min", SW_MINIMIZE); zm_show("max_min_restore", SW_RESTORE); zm_show("max_normal", SW_SHOWNORMAL);
    zm_show("showmin", SW_SHOWMINIMIZED); zm_show("showmin_max", SW_SHOWMAXIMIZED); zm_show("then_restore", SW_RESTORE);
    zm_show("minnoactive", SW_SHOWMINNOACTIVE); zm_show("min_noactivate", SW_SHOWNOACTIVATE);
    zm_show("min3", SW_MINIMIZE); zm_show("min_show", SW_SHOW); zm_show("min_showna", SW_SHOWNA); zm_show("min_hide", SW_HIDE); zm_show("min_hidden_restore", SW_RESTORE);
    zm_show("forcemin", SW_FORCEMINIMIZE);
    /* 看不见的直接最大化、最小化；最大化着藏起来再显示 */
    zm_make(WS_OVERLAPPEDWINDOW, 0); zm_show("hidden_max", SW_SHOWMAXIMIZED); zm_show("max_hide", SW_HIDE); zm_show("max_hidden_show", SW_SHOW); zm_show("max_hide2", SW_HIDE); zm_show("max_hidden_normal", SW_SHOWNORMAL);
    zm_make(WS_OVERLAPPEDWINDOW, 0); zm_show("hidden_min", SW_SHOWMINIMIZED);
    zm_make(WS_OVERLAPPEDWINDOW, 0); zm_show("hidden_restore", SW_RESTORE);
    /* 建的时候就带 WS_MAXIMIZE、WS_MINIMIZE */
    zm_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_MAXIMIZE, 0); zm_end("create_max", 0); zm_show("create_max_restore", SW_RESTORE);
    zm_make(WS_OVERLAPPEDWINDOW | WS_MAXIMIZE, 0); zm_end("create_max_hidden", 0); zm_show("create_max_hidden_show", SW_SHOW);
    zm_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_MINIMIZE, 0); zm_end("create_min", 0); zm_show("create_min_restore", SW_RESTORE);
    /* 别的样式：没有标题栏的、没有最大化按钮的、工具窗口 */
    zm_make(WS_POPUP | WS_VISIBLE, 0); zm_show("popup_max", SW_SHOWMAXIMIZED); zm_show("popup_restore", SW_RESTORE);
    zm_make(WS_POPUP | WS_VISIBLE | WS_MAXIMIZEBOX, 0); zm_show("popup_box_max", SW_SHOWMAXIMIZED);
    zm_make(WS_POPUP | WS_VISIBLE | WS_THICKFRAME, 0); zm_show("popup_thick_max", SW_SHOWMAXIMIZED);
    zm_make(WS_CAPTION | WS_SYSMENU | WS_VISIBLE, 0); zm_show("caption_max", SW_SHOWMAXIMIZED);
    zm_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, WS_EX_TOOLWINDOW); zm_show("tool_max", SW_SHOWMAXIMIZED); zm_show("tool_min", SW_MINIMIZE);
    /* 程序自己说最大化多大 */
    zm_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0); zm_limit = 1; zm_show("limit_max", SW_SHOWMAXIMIZED); zm_limit = 1; zm_show("limit_restore", SW_RESTORE);
    zm_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0); zm_limit = 2; zm_show("limit_track_max", SW_SHOWMAXIMIZED); zm_limit = 0;
    /* 最大化着再摆 */
    zm_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0); ShowWindow(zm_w, SW_SHOWMAXIMIZED);
    zm_begin(); SetWindowPos(zm_w, NULL, 70, 80, 260, 180, SWP_NOZORDER | SWP_NOACTIVATE); zm_end("max_place", 0); zm_show("max_place_restore", SW_RESTORE);
    /* 摆的位置：SetWindowPlacement */
    memset(&p, 0, sizeof p); p.length = sizeof p; p.showCmd = SW_SHOWMAXIMIZED; SetRect(&p.rcNormalPosition, 90, 95, 390, 295); p.ptMinPosition.x = p.ptMinPosition.y = p.ptMaxPosition.x = p.ptMaxPosition.y = -1;
    zm_begin(); SetWindowPlacement(zm_w, &p); zm_end("placement_max", 0);
    p.showCmd = SW_SHOWNORMAL; SetRect(&p.rcNormalPosition, 80, 85, 380, 285); zm_begin(); SetWindowPlacement(zm_w, &p); zm_end("placement_normal", 0);
    p.showCmd = SW_SHOWMINIMIZED; p.flags = WPF_RESTORETOMAXIMIZED; zm_begin(); SetWindowPlacement(zm_w, &p); zm_end("placement_min_to_max", 0); zm_show("placement_min_to_max_restore", SW_RESTORE);
    /* 标题栏命令 */
    zm_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0);
    zm_command("sc_max", WM_SYSCOMMAND, SC_MAXIMIZE, 0); zm_command("sc_restore", WM_SYSCOMMAND, SC_RESTORE, 0); zm_command("sc_min", WM_SYSCOMMAND, SC_MINIMIZE, 0); zm_command("sc_min_restore", WM_SYSCOMMAND, SC_RESTORE, 0);
    zm_command("dbl_caption", WM_NCLBUTTONDBLCLK, HTCAPTION, MAKELPARAM(150, 60)); zm_command("dbl_caption_max", WM_NCLBUTTONDBLCLK, HTCAPTION, MAKELPARAM(150, 10));
    zm_command("dbl_sysmenu", WM_NCLBUTTONDBLCLK, HTSYSMENU, MAKELPARAM(70, 60)); zm_command("dbl_top", WM_NCLBUTTONDBLCLK, HTTOP, MAKELPARAM(150, 50));
    zm_make(WS_CAPTION | WS_SYSMENU | WS_VISIBLE, 0); zm_command("dbl_nobox", WM_NCLBUTTONDBLCLK, HTCAPTION, MAKELPARAM(150, 60)); zm_command("sc_max_nobox", WM_SYSCOMMAND, SC_MAXIMIZE, 0);
    /* 子窗口：盖满父窗口的客户区 */
    zm_make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0); kid = zm_w; zm_w = NULL;
    zm_w = CreateWindowExW(0, L"KeainieZoom", L"", WS_CHILD | WS_CAPTION | WS_THICKFRAME | WS_VISIBLE, 10, 10, 100, 60, kid, NULL, GetModuleHandleW(NULL), NULL);
    zm_show("child_max", SW_SHOWMAXIMIZED); zm_show("child_restore", SW_RESTORE); zm_show("child_min", SW_MINIMIZE);
    DestroyWindow(kid); zm_w = NULL;
    /* 按住拖 */
    zm_drag("drag_caption", 200, 65, 0);
    zm_drag("drag_corner", 356, 246, 1);
    zm_drag("drag_escape", 356, 246, 2);
    DestroyWindow(zm_w); DestroyWindow(zm_other); zm_w = zm_other = NULL;
    UnregisterClassW(L"KeainieZoom", GetModuleHandleW(NULL));
}
