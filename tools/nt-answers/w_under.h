/* SPDX-License-Identifier: MIT
 * 鼠标没动、底下的窗口变了（v5-94；文档「WM_MOUSEMOVE」「WM_MOUSELEAVE」「TrackMouseEvent」没说什么时候补一条）：光标停在一点上，
 * 窗口显示、藏起来、挪过来、挪开、换前后、没了、禁用，看谁收到 WM_MOUSEMOVE、WM_NCMOUSEMOVE、WM_MOUSELEAVE。
 * window.c 在 main 前包含这个文件，调 probe_under()。 */

static HWND un_w[3];
static char un_log[600];
static size_t un_used;
static int un_on;

static LRESULT CALLBACK un_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    const char *name = w == un_w[0] ? "a" : w == un_w[1] ? "b" : "c";
    if (m == WM_MOUSEMOVE || m == WM_NCMOUSEMOVE) {
        TRACKMOUSEEVENT t = {sizeof t, TME_LEAVE, w, 0};
        if (m == WM_NCMOUSEMOVE) t.dwFlags |= TME_NONCLIENT;
        TrackMouseEvent(&t);
    }
    if (un_on && un_used + 40 < sizeof un_log && (m == WM_MOUSEMOVE || m == WM_NCMOUSEMOVE || m == WM_MOUSELEAVE || m == WM_NCMOUSELEAVE || m == WM_SETCURSOR))
        un_used += (size_t)snprintf(un_log + un_used, sizeof un_log - un_used, m == WM_MOUSEMOVE || m == WM_NCMOUSEMOVE ? " %s:%x(%d,%d)" : " %s:%x", name, m,
                                    (int)(short)LOWORD(lp), (int)(short)HIWORD(lp));
    return DefWindowProcW(w, m, wp, lp);
}

static void un_pump(DWORD ms)
{
    DWORD end = GetTickCount() + ms;
    MSG m;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
}

static void un_begin(void) { un_pump(150); un_used = 0; un_log[0] = 0; un_on = 1; }
static void un_end(const char *name) { un_pump(200); un_on = 0; printf("Window/un_%s\t%s\n", name, un_used ? un_log + 1 : "-"); }

static HWND un_make(DWORD style, int x, int y, int cx, int cy, HWND parent)
{
    return CreateWindowExW(parent && !(style & WS_CHILD) ? 0 : 0, L"KeainieUnder", L"", style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
}

static void probe_under(void)
{
    const UINT keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    WNDCLASSEXW wc;
    HWND a, b, c;
    POINT was;

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = un_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieUnder";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassExW(&wc);
    GetCursorPos(&was);
    a = un_w[0] = un_make(WS_POPUP, 100, 100, 400, 300, NULL);
    b = un_w[1] = un_make(WS_POPUP, 200, 150, 200, 200, NULL);
    ShowWindow(a, SW_SHOW); SetForegroundWindow(a);
    SetCursorPos(600, 500); un_pump(100);

    un_begin(); SetCursorPos(300, 250); un_end("enter");
    un_begin(); un_end("still");
    un_begin(); ShowWindow(b, SW_SHOWNA); un_end("show");
    un_begin(); ShowWindow(b, SW_HIDE); un_end("hide");
    SetWindowPos(b, NULL, 600, 150, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); ShowWindow(b, SW_SHOWNA);
    un_begin(); SetWindowPos(b, NULL, 200, 150, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); un_end("move_on");
    un_begin(); SetWindowPos(b, NULL, 210, 160, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); un_end("move_within");
    un_begin(); SetWindowPos(b, NULL, 0, 0, 220, 210, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); un_end("size_within");
    un_begin(); SetWindowPos(b, NULL, 0, 0, 0, 0, keep); un_end("nothing");
    un_begin(); SetWindowPos(b, NULL, 0, 0, 0, 0, keep | SWP_FRAMECHANGED); un_end("frame");
    un_begin(); SetWindowPos(b, a, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); un_end("lower");
    un_begin(); SetWindowPos(b, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); un_end("raise");
    un_begin(); SetWindowPos(b, NULL, 600, 150, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); un_end("move_off");
    un_begin(); SetWindowPos(b, NULL, 620, 150, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); un_end("elsewhere");
    un_begin(); InvalidateRect(a, NULL, TRUE); UpdateWindow(a); un_end("paint");
    un_begin(); EnableWindow(a, FALSE); un_end("disable");
    un_begin(); EnableWindow(a, TRUE); un_end("enable");
    /* 子窗口 */
    c = un_w[2] = un_make(WS_CHILD, 150, 100, 100, 100, a);
    un_begin(); ShowWindow(c, SW_SHOW); un_end("child_show");
    un_begin(); SetWindowPos(c, NULL, 300, 10, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); un_end("child_off");
    un_begin(); SetWindowPos(c, NULL, 150, 100, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); un_end("child_on");
    un_begin(); DestroyWindow(c); un_end("child_destroy");
    /* 抓着鼠标时 */
    SetWindowPos(b, HWND_TOP, 600, 150, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE); SetCapture(a);
    un_begin(); SetWindowPos(b, NULL, 200, 150, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); un_end("captured_on");
    un_begin(); ReleaseCapture(); un_end("release");
    un_begin(); ReleaseCapture(); un_end("release_none");
    un_begin(); SetCapture(b); un_end("capture_same"); ReleaseCapture(); un_pump(100);
    un_begin(); SetCapture(a); un_end("capture_other"); ReleaseCapture(); un_pump(100);
    un_begin(); SetFocus(b); un_end("focus");
    un_begin(); SetWindowPos(b, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); un_end("top_already");
    un_begin(); ShowWindow(b, SW_SHOWNA); un_end("shown_already");
    un_begin(); SetWindowLongW(b, GWL_STYLE, GetWindowLongW(b, GWL_STYLE) | WS_BORDER); un_end("style");
    un_begin(); SetWindowTextW(b, L"t"); un_end("text");
    un_begin(); { HRGN r = CreateRectRgn(0, 0, 50, 50); SetWindowRgn(b, r, TRUE); } un_end("region");
    un_begin(); SetWindowRgn(b, NULL, TRUE); un_end("region_none");
    un_begin(); SetWindowPos(b, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW); un_end("swp_hide");
    un_begin(); SetWindowPos(b, NULL, 5, 5, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); un_end("move_hidden");
    SetWindowPos(b, NULL, 620, 400, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    un_begin(); ShowWindow(b, SW_SHOWNA); un_end("show_far");
    un_begin(); ShowWindow(b, SW_HIDE); un_end("hide_far");
    un_begin(); un_w[2] = c = CreateWindowExW(0, L"KeainieUnder", L"", WS_POPUP | WS_VISIBLE, 620, 400, 50, 50, NULL, NULL, GetModuleHandleW(NULL), NULL); un_end("create_far");
    un_begin(); DestroyWindow(c); un_end("destroy_far");
    un_begin(); un_w[2] = c = un_make(WS_POPUP, 620, 400, 50, 50, NULL); un_end("create_hidden");
    un_begin(); DestroyWindow(c); un_end("destroy_hidden");
    un_begin(); un_w[2] = c = un_make(WS_CHILD | WS_VISIBLE, 150, 100, 100, 100, a); un_end("create_child");
    un_begin(); SetParent(c, b); un_end("set_parent"); DestroyWindow(c);
    SetForegroundWindow(a); un_pump(100);
    un_begin(); ScrollWindowEx(a, 0, 10, NULL, NULL, NULL, NULL, SW_INVALIDATE); un_end("scroll");
    un_begin(); PostMessageW(a, WM_NULL, 0, 0); SetWindowPos(a, NULL, 90, 90, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); SetWindowPos(a, NULL, 100, 100, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); un_end("twice");
    SetWindowPos(b, HWND_TOP, 200, 150, 0, 0, SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE);
    un_begin(); DestroyWindow(b); un_end("destroy");
    un_begin(); DestroyWindow(a); un_end("destroy_last");
    SetCursorPos(was.x, was.y);
    UnregisterClassW(L"KeainieUnder", GetModuleHandleW(NULL));
}
