/* SPDX-License-Identifier: MIT
 * 点子窗口时祖先窗口收到的 WM_PARENTNOTIFY（文档「WM_PARENTNOTIFY」「Extended Window Styles」的 WS_EX_NOPARENTNOTIFY）：
 * 谁收到、坐标照谁的客户区、和 WM_MOUSEACTIVATE、WM_SETCURSOR、按键消息谁先谁后。
 * window.c 在 main 前包含这个文件，probe_ask() 以后调 probe_notify()。 */

static HWND nf_top, nf_mid, nf_low, nf_pop;
static char nf_log[1500];
static int nf_on, nf_eat;

static LRESULT CALLBACK nf_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (nf_on && (m == WM_PARENTNOTIFY || m == WM_MOUSEACTIVATE || m == WM_SETCURSOR || (m >= WM_LBUTTONDOWN && m <= WM_XBUTTONDBLCLK) || m == WM_ACTIVATE || m == WM_NCLBUTTONDOWN)) {
        size_t at = strlen(nf_log);
        const char *n = w == nf_top ? "t" : w == nf_mid ? "m" : w == nf_low ? "l" : w == nf_pop ? "p" : "?";
        if (at < sizeof nf_log - 60) {
            if (m == WM_PARENTNOTIFY) snprintf(nf_log + at, 60, " %s:0210(%llx,%d,%d)", n, (unsigned long long)wp, (short)LOWORD(lp), (short)HIWORD(lp));
            else if (m == WM_SETCURSOR && (HWND)wp != nf_low) snprintf(nf_log + at, 60, " %s:%04x(?)", n, m);
            else snprintf(nf_log + at, 60, " %s:%04x", n, m);
        }
    }
    if (m == WM_MOUSEACTIVATE && nf_eat && w == nf_top) return nf_eat;
    return DefWindowProcW(w, m, wp, lp);
}

static void nf_click(const char *name, HWND w, int x, int y, DWORD down, DWORD up, DWORD data)
{
    INPUT in[2];
    MSG m;
    POINT p = {x, y};
    DWORD end;
    ClientToScreen(w, &p);
    nf_on = 0;
    SetCursorPos(p.x, p.y);
    end = GetTickCount() + 60;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
    nf_log[0] = 0;
    nf_on = 1;
    memset(in, 0, sizeof in);
    in[0].type = in[1].type = INPUT_MOUSE;
    in[0].mi.dwFlags = down;
    in[1].mi.dwFlags = up;
    in[0].mi.mouseData = in[1].mi.mouseData = data;
    SendInput(2, in, sizeof in[0]);
    end = GetTickCount() + 80;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
    nf_on = 0;
    printf("Window/nf_%s\t%s\n", name, nf_log + 1);
}

static void probe_notify(void)
{
    WNDCLASSEXW wc = {sizeof wc, 0, nf_proc, 0, 0, GetModuleHandleW(NULL), NULL, NULL, NULL, NULL, L"KeainieNotify", NULL};
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassExW(&wc);
    nf_top = CreateWindowExW(WS_EX_TOPMOST, L"KeainieNotify", L"", WS_POPUP | WS_VISIBLE, 40, 40, 300, 200, NULL, NULL, wc.hInstance, NULL);
    nf_mid = CreateWindowExW(0, L"KeainieNotify", L"", WS_CHILD | WS_VISIBLE, 20, 30, 200, 120, nf_top, (HMENU)0x51, wc.hInstance, NULL);
    nf_low = CreateWindowExW(0, L"KeainieNotify", L"", WS_CHILD | WS_VISIBLE | WS_VSCROLL, 10, 15, 100, 80, nf_mid, (HMENU)0x52, wc.hInstance, NULL);
    SetForegroundWindow(nf_top);
    nf_click("left", nf_low, 5, 6, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0);
    nf_click("double", nf_low, 5, 6, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0);
    nf_click("right", nf_low, 25, 6, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0);
    nf_click("middle", nf_low, 25, 36, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0);
    nf_click("x", nf_low, 45, 6, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON2);
    nf_click("top", nf_top, 5, 6, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0);
    nf_click("mid", nf_mid, 5, 6, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0);
    nf_click("bar", nf_low, 90, 40, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0);
    SetWindowLongW(nf_low, GWL_EXSTYLE, WS_EX_NOPARENTNOTIFY);
    nf_click("quiet", nf_low, 65, 6, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0);
    SetWindowLongW(nf_low, GWL_EXSTYLE, 0);
    SetWindowLongW(nf_mid, GWL_EXSTYLE, WS_EX_NOPARENTNOTIFY);
    nf_click("midquiet", nf_low, 15, 26, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0);
    SetWindowLongW(nf_mid, GWL_EXSTYLE, 0);
    SetCapture(nf_low);
    nf_click("capture", nf_low, 5, 46, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0);
    ReleaseCapture();
    /* 顶层窗口不在前台：先激活 */
    nf_pop = CreateWindowExW(WS_EX_TOPMOST, L"KeainieNotify", L"", WS_POPUP | WS_VISIBLE, 400, 40, 100, 100, NULL, NULL, wc.hInstance, NULL);
    SetForegroundWindow(nf_pop);
    nf_click("behind", nf_low, 35, 6, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0);
    SetForegroundWindow(nf_pop);
    nf_eat = MA_ACTIVATEANDEAT;
    nf_click("eaten", nf_low, 35, 26, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0);
    SetForegroundWindow(nf_pop);
    nf_eat = MA_NOACTIVATE;
    nf_click("noactivate", nf_low, 35, 46, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0);
    nf_eat = 0;
    DestroyWindow(nf_pop);
    DestroyWindow(nf_top);
}
