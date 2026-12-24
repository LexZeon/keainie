/* SPDX-License-Identifier: MIT
 * 鼠标的侧键、横着的滚轮（文档「WM_XBUTTONDOWN」「WM_XBUTTONUP」「WM_NCXBUTTONDOWN」「WM_APPCOMMAND」「WM_MOUSEHWHEEL」「MOUSEINPUT」）：
 * 消息的 wParam、lParam；DefWindowProc 拿 WM_XBUTTONUP 变出来的 WM_APPCOMMAND 给谁、带什么；键盘上的浏览器键。
 * window.c 在 main 前包含这个文件，probe_notify() 以后调 probe_side()。 */

static HWND sd_top, sd_kid;
static char sd_log[1500];
static int sd_on, sd_take;

static LRESULT CALLBACK sd_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (sd_on && ((m >= WM_XBUTTONDOWN && m <= WM_MOUSEHWHEEL) || m == WM_MOUSEWHEEL || (m >= WM_NCXBUTTONDOWN && m <= WM_NCXBUTTONDBLCLK) || m == WM_APPCOMMAND || m == WM_KEYDOWN || m == WM_KEYUP || m == WM_SYSCOMMAND)) {
        size_t at = strlen(sd_log);
        WPARAM shown = m == WM_APPCOMMAND ? (WPARAM)((HWND)wp == sd_top ? 0xAA : (HWND)wp == sd_kid ? 0xBB : 0xCC) : wp;
        if (at < sizeof sd_log - 60) snprintf(sd_log + at, 60, " %s:%04x(%llx,%llx)", w == sd_top ? "t" : "k", m, (unsigned long long)shown, (unsigned long long)(ULONG)lp);
    }
    if (m == WM_APPCOMMAND && sd_take) return TRUE;
    return DefWindowProcW(w, m, wp, lp);
}

static void sd_pump(int ms)
{
    MSG m;
    DWORD end = GetTickCount() + ms;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
}

static void sd_mouse(const char *name, int x, int y, DWORD down, DWORD up, DWORD data, int twice)
{
    INPUT in[4];
    int i, n = 0;
    sd_on = 0;
    SetCursorPos(x, y);
    sd_pump(60);
    sd_log[0] = 0;
    sd_on = 1;
    memset(in, 0, sizeof in);
    for (i = 0; i <= twice; i++) {
        in[n].type = INPUT_MOUSE;
        in[n].mi.mouseData = data;
        in[n++].mi.dwFlags = down;
        if (up) {
            in[n].type = INPUT_MOUSE;
            in[n].mi.mouseData = data;
            in[n++].mi.dwFlags = up;
        }
    }
    SendInput(n, in, sizeof in[0]);
    sd_pump(80);
    sd_on = 0;
    printf("Window/sd_%s\t%s\n", name, sd_log + 1);
}

static void sd_key(const char *name, WORD vk)
{
    INPUT in[2];
    memset(in, 0, sizeof in);
    in[0].type = in[1].type = INPUT_KEYBOARD;
    in[0].ki.wVk = in[1].ki.wVk = vk;
    in[0].ki.dwFlags = KEYEVENTF_EXTENDEDKEY;
    in[1].ki.dwFlags = KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP;
    sd_log[0] = 0;
    sd_on = 1;
    SendInput(2, in, sizeof in[0]);
    sd_pump(80);
    sd_on = 0;
    printf("Window/sd_%s\t%s\n", name, sd_log + 1);
}

static void probe_side(void)
{
    WNDCLASSW wc = {0};
    wc.style = CS_DBLCLKS;
    wc.lpfnWndProc = sd_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieSide";
    RegisterClassW(&wc);
    sd_top = CreateWindowExW(WS_EX_TOPMOST, L"KeainieSide", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 300, 200, NULL, NULL, wc.hInstance, NULL);
    sd_kid = CreateWindowExW(0, L"KeainieSide", L"", WS_CHILD | WS_VISIBLE, 20, 30, 100, 80, sd_top, NULL, wc.hInstance, NULL);
    SetForegroundWindow(sd_top);
    SetFocus(sd_top);
    sd_mouse("x1", 250, 150, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1, 0);
    sd_mouse("x2", 250, 150, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON2, 0);
    sd_mouse("x_both", 250, 150, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1 | XBUTTON2, 0);
    sd_mouse("x_none", 250, 150, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 0, 0);
    sd_mouse("x1_twice", 252, 152, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1, 1);
    sd_mouse("kid", 100, 130, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1, 0);
    sd_mouse("caption", 150, 52, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON2, 0);
    sd_take = 1;
    sd_mouse("kid_taken", 100, 130, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, XBUTTON1, 0);
    sd_take = 0;
    sd_mouse("hwheel", 250, 150, MOUSEEVENTF_HWHEEL, 0, 120, 0);
    sd_mouse("hwheel_left", 100, 130, MOUSEEVENTF_HWHEEL, 0, (DWORD)-120, 0);
    sd_mouse("wheel", 100, 130, MOUSEEVENTF_WHEEL, 0, (DWORD)-120, 0);
    sd_key("back_key", VK_BROWSER_BACK);
    sd_key("forward_key", VK_BROWSER_FORWARD);
    printf("Window/sd_metrics\t%d,%d,%d,%d\n", GetSystemMetrics(SM_CMOUSEBUTTONS), GetSystemMetrics(SM_MOUSEWHEELPRESENT), GetSystemMetrics(SM_MOUSEHORIZONTALWHEELPRESENT), GetSystemMetrics(SM_MOUSEPRESENT));
    DestroyWindow(sd_top);
}
