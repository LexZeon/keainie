/* SPDX-License-Identifier: MIT
 * 关窗口、点后台窗口的第一下（ADR 0276；文档「WM_SYSCOMMAND」「WM_CLOSE」「DefWindowProcW」「WM_MOUSEACTIVATE」「WM_NCHITTEST」
 * 「WM_SETCURSOR」「SendInput」）。
 * close_*：前台的 p（后面还有 q）收到 WM_SYSCOMMAND(SC_CLOSE)、WM_CLOSE 时，DefWindowProc 发什么、窗口还在不在；窗口过程不让关的；
 * 投递过来的 SC_CLOSE（Mac 窗口的关闭按钮就是投给窗口的线程）。
 * activate_*：a 是前台，用 SendInput 在后台窗口 b 的客户区点一下左键，b 对 WM_MOUSEACTIVATE 答 DefWindowProc 的、MA_ACTIVATE、
 * MA_ACTIVATEANDEAT、MA_NOACTIVATE、MA_NOACTIVATEANDEAT 时，两边按什么次序收到哪些消息、前台换没换、按键消息送没送到；
 * 点在后台窗口的子窗口上。
 * window.c 在 main 前包含这个文件，probe_destroy() 以后调 probe_close()。 */
#define CLOSE_LOG 64

static HWND close_p, close_q, close_a, close_b, close_cb;
static char close_log[CLOSE_LOG][28];
static int close_logged, close_recording;
static int close_refuse;          /* p 的窗口过程收到 WM_CLOSE 时不交给 DefWindowProc，答 0 */
static LRESULT close_mouse_answer; /* b 对 WM_MOUSEACTIVATE 答的；0 是交给 DefWindowProc */

static const char *close_name(UINT_PTR h)
{
    if (!h) return "0";
    if ((HWND)h == close_p) return "p";
    if ((HWND)h == close_q) return "q";
    if ((HWND)h == close_a) return "a";
    if ((HWND)h == close_b) return "b";
    if ((HWND)h == close_cb) return "cb";
    return "x";
}

static void close_note(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char *at;
    if (!close_recording || close_logged >= CLOSE_LOG) return;
    at = close_log[close_logged];
    switch (m) {
    case WM_SYSCOMMAND:
        snprintf(at, 28, "%s:112(%lx)", close_name((UINT_PTR)w), (unsigned long)(wp & 0xfff0));
        break;
    case WM_CLOSE:
    case WM_DESTROY:
    case WM_NCDESTROY:
    case 0x0090:
    case WM_LBUTTONDOWN:
    case WM_LBUTTONUP:
    case WM_MOUSEMOVE:
    case WM_NCHITTEST:
    case WM_CANCELMODE:
        snprintf(at, 28, "%s:%02x", close_name((UINT_PTR)w), m);
        break;
    case WM_MOUSEACTIVATE:
    case WM_SETCURSOR:
        snprintf(at, 28, "%s:%02x(%s,%u,%x)", close_name((UINT_PTR)w), m, close_name(wp), LOWORD(lp), HIWORD(lp));
        break;
    case WM_WINDOWPOSCHANGING:
    case WM_WINDOWPOSCHANGED:
        snprintf(at, 28, "%s:%02x(%x)", close_name((UINT_PTR)w), m, ((WINDOWPOS *)lp)->flags);
        break;
    case WM_ACTIVATE:
        snprintf(at, 28, "%s:06(%u,%s)", close_name((UINT_PTR)w), (unsigned)LOWORD(wp), close_name((UINT_PTR)lp));
        break;
    case WM_NCACTIVATE:
        snprintf(at, 28, "%s:86(%u)", close_name((UINT_PTR)w), (unsigned)wp);
        break;
    case WM_ACTIVATEAPP:
        snprintf(at, 28, "%s:1c(%u)", close_name((UINT_PTR)w), (unsigned)wp);
        break;
    case WM_SETFOCUS:
    case WM_KILLFOCUS:
        snprintf(at, 28, "%s:%02x(%s)", close_name((UINT_PTR)w), m, close_name(wp));
        break;
    default:
        return;
    }
    ++close_logged;
}

static LRESULT CALLBACK close_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    close_note(w, m, wp, lp);
    if (m == WM_CLOSE && w == close_p && close_refuse) return 0;
    if (m == WM_MOUSEACTIVATE && w == close_b && close_mouse_answer) return close_mouse_answer;
    return DefWindowProcW(w, m, wp, lp);
}

static void close_pump(DWORD ms)
{
    DWORD start = GetTickCount();
    MSG msg;
    do {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        Sleep(5);
    } while (GetTickCount() - start < ms);
}

static void close_start(void)
{
    close_pump(30);
    close_logged = 0;
    close_recording = 1;
}

static void close_print(const char *name, const char *tail)
{
    int i;
    close_recording = 0;
    printf("Window/%s\t", name);
    for (i = 0; i < close_logged; i++) printf("%s%s", i ? " " : "", close_log[i]);
    printf("%s%s\n", close_logged ? " " : "", tail);
}

static HWND close_make(const wchar_t *title, DWORD style, HWND parent, int x, int y, int cx, int cy)
{
    return CreateWindowExW(0, L"KeainieClose", title, style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
}

/* 前台的 p、后面的 q；p 拿到焦点 */
static void close_two(void)
{
    close_q = close_make(L"q", WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL, 300, 80, 240, 160);
    close_p = close_make(L"p", WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL, 40, 80, 240, 160);
    SetForegroundWindow(close_p);
    SetFocus(close_p);
}

static void close_tail(char *tail, size_t n, LRESULT ret)
{
    snprintf(tail, n, "| ret=%ld alive=%d foreground=%s", (long)ret, IsWindow(close_p) != 0,
             close_name((UINT_PTR)GetForegroundWindow()));
}

/* 光标挪过去那一下的 WM_MOUSEMOVE 什么时候到不一定（第一遍 2022 算进了点击里、2025 没有）：等它到了、派发完再开始记，最多等半秒 */
static void close_wait_move(HWND target)
{
    DWORD start = GetTickCount();
    MSG msg;
    int seen = 0;
    while (!seen && GetTickCount() - start < 500) {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
            seen |= msg.message == WM_MOUSEMOVE && msg.hwnd == target;
            DispatchMessageW(&msg);
        }
        Sleep(5);
    }
}

/* a 是前台、拿着焦点，光标挪到 b 的客户区（或者 b 的子窗口上）正中，点一下左键 */
static void close_click(const char *name, LRESULT answer, HWND target)
{
    RECT r;
    POINT at;
    char tail[96];
    INPUT in[2];
    SetForegroundWindow(close_a);
    SetFocus(close_a);
    GetClientRect(target, &r);
    at.x = (r.left + r.right) / 2;
    at.y = (r.top + r.bottom) / 2;
    ClientToScreen(target, &at);
    SetCursorPos(at.x, at.y);
    close_wait_move(target);
    close_mouse_answer = answer;
    close_start();
    memset(in, 0, sizeof in);
    in[0].type = in[1].type = INPUT_MOUSE;
    in[0].mi.dwFlags = MOUSEEVENTF_LEFTDOWN;
    in[1].mi.dwFlags = MOUSEEVENTF_LEFTUP;
    SendInput(2, in, sizeof in[0]);
    close_pump(150);
    snprintf(tail, sizeof tail, "| foreground=%s active=%s focus=%s", close_name((UINT_PTR)GetForegroundWindow()),
             close_name((UINT_PTR)GetActiveWindow()), close_name((UINT_PTR)GetFocus()));
    close_print(name, tail);
    close_mouse_answer = 0;
}

static void probe_close(void)
{
    WNDCLASSW wc = {0};
    char tail[96];
    LRESULT ret;
    MSG msg;
    DWORD start;

    wc.lpfnWndProc = close_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieClose";
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassW(&wc);

    /* SC_CLOSE 交给 DefWindowProc */
    close_two();
    close_start();
    ret = SendMessageW(close_p, WM_SYSCOMMAND, SC_CLOSE, 0);
    close_tail(tail, sizeof tail, ret);
    close_print("close_syscommand", tail);
    DestroyWindow(close_q);

    /* 窗口过程不让关：WM_CLOSE 答 0，不交给 DefWindowProc */
    close_two();
    close_refuse = 1;
    close_start();
    ret = SendMessageW(close_p, WM_SYSCOMMAND, SC_CLOSE, 0);
    close_tail(tail, sizeof tail, ret);
    close_print("close_refused", tail);
    close_refuse = 0;

    /* 直接发 WM_CLOSE */
    close_start();
    ret = SendMessageW(close_p, WM_CLOSE, 0, 0);
    close_tail(tail, sizeof tail, ret);
    close_print("close_message", tail);
    DestroyWindow(close_q);

    /* 投递的 SC_CLOSE：取消息时才关 */
    close_two();
    close_start();
    PostMessageW(close_p, WM_SYSCOMMAND, SC_CLOSE, 0);
    start = GetTickCount();
    while (IsWindow(close_p) && GetTickCount() - start < 1000 && PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    close_tail(tail, sizeof tail, 0);
    close_print("close_posted", tail);
    DestroyWindow(close_q);

    /* 点后台窗口：a 在左、b 在右，不重叠；cb 盖住 b 的客户区左半 */
    close_a = close_make(L"a", WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL, 40, 80, 240, 160);
    close_b = close_make(L"b", WS_OVERLAPPEDWINDOW | WS_VISIBLE, NULL, 320, 80, 240, 160);
    close_click("activate_default", 0, close_b);
    close_click("activate_activate", MA_ACTIVATE, close_b);
    close_click("activate_eat", MA_ACTIVATEANDEAT, close_b);
    close_click("activate_no", MA_NOACTIVATE, close_b);
    close_click("activate_no_eat", MA_NOACTIVATEANDEAT, close_b);
    close_cb = close_make(L"cb", WS_CHILD | WS_VISIBLE, close_b, 0, 0, 100, 100);
    close_click("activate_child", 0, close_cb);
    DestroyWindow(close_b);
    DestroyWindow(close_a);
}
