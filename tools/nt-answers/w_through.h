/* SPDX-License-Identifier: MIT
 * 窗口答「这一点透过去」（文档「WM_NCHITTEST」的 HTTRANSPARENT、「WindowFromPoint」「ChildWindowFromPoint」「RealChildWindowFromPoint」）：
 * 鼠标消息给底下哪个，问哪几个窗口、问几次、别的消息带谁。标签盖在编辑框上、分组框盖在单选钮上都靠它。
 * 每题摆几个自己的窗口（字母是名字），线程里 SendInput 挪过去、点一下，记每个窗口收到的。window.c 在 main 前包含这个文件，调 probe_through()。 */
static HWND th_w[8]; /* 字母见 th_name */
static int th_clear[8]; /* 这个窗口答什么：0 照 DefWindowProc，99 是 HTNOWHERE，别的照它 */
static char th_text[4000];
static int th_on;

static char th_name(HWND w)
{
    int i;
    if (!w) return '0';
    for (i = 0; i < 8; i++) if (th_w[i] == w) return "PABGQRST"[i];
    return '?';
}

static LRESULT CALLBACK th_proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    int i; size_t n = strlen(th_text);
    for (i = 0; i < 7 && th_w[i] != w; i++) {}
    if (m == WM_NCHITTEST) {
        LRESULT hit = th_w[i] == w && th_clear[i] ? th_clear[i] % 99 : DefWindowProcW(w, m, a, b);
        if (th_on) snprintf(th_text + n, sizeof th_text - n, " %c:hit=%d", th_name(w), (int)hit);
        return hit;
    }
    if (th_on && (m == WM_SETCURSOR || m == WM_MOUSEACTIVATE))
        snprintf(th_text + n, sizeof th_text - n, " %c:%04x(%c,%d,%04x)", th_name(w), m, th_name((HWND)a), (short)LOWORD(b), HIWORD(b));
    else if (th_on && ((m >= 0x200 && m <= 0x210) || (m >= 0xa0 && m <= 0xad)))
        snprintf(th_text + n, sizeof th_text - n, " %c:%04x(%llx,%d,%d)", th_name(w), m, (unsigned long long)a, (short)LOWORD(b), (short)HIWORD(b));
    if (m == WM_MOUSEACTIVATE) return MA_NOACTIVATE;
    return DefWindowProcW(w, m, a, b);
}

static void th_pump(int ms)
{
    DWORD end = GetTickCount() + ms; MSG m;
    do {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    } while (GetTickCount() < end);
}

static HWND th_make(int i, DWORD style, int x, int y, int w, int h, HWND parent)
{
    if (th_w[i]) DestroyWindow(th_w[i]);
    th_clear[i] = 0;
    return th_w[i] = CreateWindowExW(parent ? 0 : WS_EX_TOPMOST, L"KeainieThrough", L"", (parent ? WS_CHILD : WS_POPUP) | WS_VISIBLE | style, x, y, w, h, parent, NULL, GetModuleHandleW(NULL), NULL);
}

/* 挪到 (x, y)，点一下左键 */
static void th_click(const char *name, int x, int y)
{
    INPUT in[2] = {{0}}; POINT p = {x, y}; HWND found;
    SetCursorPos(5, 5); th_pump(30);
    th_text[0] = 0; th_on = 1;
    found = WindowFromPoint(p);
    printf("Window/through_%s\tfrom=%c asked:%s", name, th_name(found), th_text);
    th_text[0] = 0; SetCursorPos(x, y); th_pump(40);
    printf(" | move:%s", th_text);
    th_text[0] = 0; in[0].type = in[1].type = INPUT_MOUSE; in[0].mi.dwFlags = MOUSEEVENTF_LEFTDOWN; in[1].mi.dwFlags = MOUSEEVENTF_LEFTUP;
    SendInput(2, in, sizeof in[0]); th_pump(40);
    printf(" | click:%s", th_text);
    th_text[0] = 0; in[0].mi.dwFlags = MOUSEEVENTF_WHEEL; in[0].mi.mouseData = 120;
    SendInput(1, in, sizeof in[0]); th_pump(40);
    th_on = 0;
    printf(" | wheel:%s\n", th_text);
}

static void probe_through(void)
{
    WNDCLASSW wc = {0}; POINT p; HWND label, edit, group, radio, plain; int i;
    wc.lpfnWndProc = th_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieThrough"; wc.hbrBackground = (HBRUSH)GetStockObject(WHITE_BRUSH);
    RegisterClassW(&wc);
    th_make(4, 0, 100, 100, 200, 160, NULL);                /* Q：底下的顶层窗口 */
    th_make(0, 0, 100, 100, 200, 160, NULL);                /* P：上面的顶层窗口 */
    th_make(1, 0, 10, 10, 100, 60, th_w[0]);                /* A 盖着 B */
    th_make(2, 0, 20, 20, 100, 60, th_w[0]);
    th_make(3, 0, 5, 5, 60, 40, th_w[1]);                   /* G 在 A 里 */
    th_pump(50);
    th_click("nobody", 130, 130);
    th_clear[3] = HTTRANSPARENT; th_click("inner", 130, 130);
    th_clear[1] = HTTRANSPARENT; th_click("inner_outer", 130, 130);
    th_clear[3] = 0; th_click("outer_only", 130, 130);
    ShowWindow(th_w[3], SW_HIDE); th_click("sibling", 130, 130);
    th_clear[2] = HTTRANSPARENT; th_click("both", 130, 130);
    th_clear[0] = HTTRANSPARENT; th_click("all", 130, 130);
    th_clear[4] = HTTRANSPARENT; th_click("all_under", 130, 130);
    th_clear[1] = th_clear[2] = th_clear[4] = 0; th_click("top_only", 130, 130);
    th_clear[0] = 0; th_clear[1] = 99; th_click("nowhere", 130, 130);
    th_clear[1] = HTERROR; th_click("error", 130, 130);
    th_clear[1] = HTTRANSPARENT; EnableWindow(th_w[2], FALSE); th_click("sibling_disabled", 130, 130); EnableWindow(th_w[2], TRUE);
    SetCapture(th_w[1]); th_click("captured", 130, 130); ReleaseCapture();
    p.x = 30; p.y = 30;
    th_text[0] = 0; th_on = 1;
    printf("Window/through_child_from\tchild=%c", th_name(ChildWindowFromPoint(th_w[0], p)));
    printf(" ex=%c real=%c", th_name(ChildWindowFromPointEx(th_w[0], p, CWP_ALL)), th_name(RealChildWindowFromPoint(th_w[0], p)));
    printf(" asked:%s\n", th_text); th_on = 0;
    for (i = 0; i < 8; i++) if (th_w[i]) { if (IsWindow(th_w[i])) DestroyWindow(th_w[i]); th_w[i] = NULL; }
    /* 系统控件：标签盖着编辑框、分组框盖着单选钮 */
    plain = CreateWindowExW(WS_EX_TOPMOST, L"KeainieThrough", L"", WS_POPUP | WS_VISIBLE, 100, 100, 200, 160, NULL, NULL, wc.hInstance, NULL);
    label = CreateWindowExW(0, L"Static", L"x", WS_CHILD | WS_VISIBLE, 10, 10, 80, 30, plain, NULL, wc.hInstance, NULL);
    edit = CreateWindowExW(0, L"Edit", L"", WS_CHILD | WS_VISIBLE, 12, 12, 76, 26, plain, NULL, wc.hInstance, NULL);
    group = CreateWindowExW(0, L"Button", L"g", WS_CHILD | WS_VISIBLE | BS_GROUPBOX, 10, 60, 120, 60, plain, NULL, wc.hInstance, NULL);
    radio = CreateWindowExW(0, L"Button", L"r", WS_CHILD | WS_VISIBLE | BS_AUTOCHECKBOX, 20, 80, 90, 20, plain, NULL, wc.hInstance, NULL);
    p.x = 130; p.y = 125;
    printf("Window/through_controls\tlabel=%d group=%d", (int)SendMessageW(label, WM_NCHITTEST, 0, MAKELPARAM(130, 125)), (int)SendMessageW(group, WM_NCHITTEST, 0, MAKELPARAM(130, 190)));
    printf(" at_edit=%s", WindowFromPoint(p) == edit ? "edit" : WindowFromPoint(p) == label ? "label" : "other");
    p.y = 190; printf(" at_radio=%s", WindowFromPoint(p) == radio ? "radio" : WindowFromPoint(p) == group ? "group" : "other");
    SetWindowLongPtrW(label, GWL_STYLE, GetWindowLongPtrW(label, GWL_STYLE) | SS_NOTIFY);
    p.y = 125; printf(" notify=%d,%s", (int)SendMessageW(label, WM_NCHITTEST, 0, MAKELPARAM(130, 125)), WindowFromPoint(p) == label ? "label" : "other");
    SetWindowLongPtrW(label, GWL_STYLE, GetWindowLongPtrW(label, GWL_STYLE) & ~SS_NOTIFY);
    SetForegroundWindow(plain); SetCursorPos(130, 125); th_pump(30); mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0); mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0); th_pump(60);
    printf(" focus=%s", GetFocus() == edit ? "edit" : "other");
    SetCursorPos(130, 190); th_pump(30); mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0); mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0); th_pump(60);
    printf(" checked=%d\n", (int)SendMessageW(radio, BM_GETCHECK, 0, 0));
    DestroyWindow(plain); th_pump(20);
}
