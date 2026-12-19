/* SPDX-License-Identifier: MIT
 * 双击（里程碑 M2：列表里双击进文件夹；文档「Mouse Input Overview」的 Double-Click Messages、「WM_LBUTTONDBLCLK」
 * 「WM_NCLBUTTONDBLCLK」「GetDoubleClickTime」「GetSystemMetrics」的 SM_CXDOUBLECLK）。
 * 用 SendInput 点两下、三下，看队列里取到的按键消息：类带不带 CS_DBLCLKS、两下隔多远、隔多久、换了键、换了窗口、点在标题栏。
 * 按键消息只记不派发（不进 DefWindowProc），别的照常派发；每题之间等过双击时间，前一题不影响后一题。
 * 坐标打客户区的；标题栏的只打 wParam（点在哪）。window.c 在 main 前包含这个文件，滚动条几问以后调 probe_dblclk()。 */
static HWND dbl_top, dbl_plain, dbl_child, dbl_plain_top;
static char dbl_text[512];

static LRESULT CALLBACK dbl_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    return DefWindowProcW(w, m, wp, lp);
}

static const char *dbl_name(HWND w)
{
    if (w == dbl_top) return "top";
    if (w == dbl_plain) return "plain";
    if (w == dbl_child) return "child";
    if (w == dbl_plain_top) return "ptop";
    return "other";
}

static BOOL dbl_button(UINT m)
{
    return (m >= WM_LBUTTONDOWN && m <= WM_MBUTTONDBLCLK) || (m >= WM_NCLBUTTONDOWN && m <= WM_NCMBUTTONDBLCLK);
}

/* 取 ms 毫秒：按键消息记进 dbl_text，别的派发 */
static void dbl_pump(DWORD ms)
{
    DWORD start = GetTickCount();
    MSG m;
    do {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            if (!dbl_button(m.message)) {
                DispatchMessageW(&m);
                continue;
            }
            if (strlen(dbl_text) > sizeof dbl_text - 48) continue;
            if (m.message >= WM_NCLBUTTONDOWN && m.message <= WM_NCMBUTTONDBLCLK)
                sprintf(dbl_text + strlen(dbl_text), " %s:%04x:%lx", dbl_name(m.hwnd), m.message, (unsigned long)m.wParam);
            else
                sprintf(dbl_text + strlen(dbl_text), " %s:%04x:%lx:%d,%d", dbl_name(m.hwnd), m.message, (unsigned long)m.wParam,
                        (short)LOWORD(m.lParam), (short)HIWORD(m.lParam));
        }
        Sleep(5);
    } while (GetTickCount() - start < ms);
}

/* 光标放到 w 的客户区 (x, y)（屏幕坐标里的那一点），等挪那一下派发完 */
static void dbl_move(HWND w, int x, int y)
{
    POINT at;
    at.x = x; at.y = y;
    ClientToScreen(w, &at);
    SetCursorPos(at.x, at.y);
    dbl_pump(40);
}

static void dbl_press(DWORD down, DWORD up)
{
    INPUT in[2];
    memset(in, 0, sizeof in);
    in[0].type = in[1].type = INPUT_MOUSE;
    in[0].mi.dwFlags = down;
    in[1].mi.dwFlags = up;
    SendInput(2, in, sizeof in[0]);
}

/* 一题开头：等过双击时间（前一题的那下不算数），清掉队列 */
static void dbl_start(void)
{
    dbl_pump(GetDoubleClickTime() + 150);
    dbl_text[0] = 0;
}

static void dbl_print(const char *name)
{
    dbl_pump(150);
    printf("Window/dblclk_%s\t%s\n", name, dbl_text[0] ? dbl_text + 1 : "none");
}

/* 在 w 的客户区 (x, y) 点 times 下左键 */
static void dbl_clicks(const char *name, HWND w, int x, int y, int times)
{
    int i;
    dbl_start();
    dbl_move(w, x, y);
    for (i = 0; i < times; i++) dbl_press(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP);
    dbl_print(name);
}

/* 先在 w1 (x1, y1) 点一下，再在 w2 (x2, y2) 点一下 */
static void dbl_two_places(const char *name, HWND w1, int x1, int y1, HWND w2, int x2, int y2)
{
    dbl_start();
    dbl_move(w1, x1, y1);
    dbl_press(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP);
    dbl_move(w2, x2, y2);
    dbl_press(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP);
    dbl_print(name);
}

static void probe_dblclk(void)
{
    WNDCLASSEXW wc;
    HINSTANCE self = GetModuleHandleW(NULL);
    RECT r;
    POINT origin = {0, 0};

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = dbl_proc; wc.hInstance = self;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = L"KeainieDblPlain";
    RegisterClassExW(&wc);
    wc.style = CS_DBLCLKS; wc.lpszClassName = L"KeainieDbl";
    RegisterClassExW(&wc);

    printf("Window/dblclk_metrics\ttime=%u cx=%d cy=%d\n", GetDoubleClickTime(), GetSystemMetrics(SM_CXDOUBLECLK),
           GetSystemMetrics(SM_CYDOUBLECLK));

    /* 带 CS_DBLCLKS 的顶层窗口，里面左边一个不带的子窗口、紧挨着右边一个带的；另一个不带的顶层窗口 */
    dbl_top = CreateWindowExW(0, L"KeainieDbl", L"dbl", WS_OVERLAPPEDWINDOW, 100, 100, 360, 260, NULL, NULL, self, NULL);
    dbl_plain = CreateWindowExW(0, L"KeainieDblPlain", NULL, WS_CHILD | WS_VISIBLE, 0, 0, 100, 100, dbl_top, NULL, self, NULL);
    dbl_child = CreateWindowExW(0, L"KeainieDbl", NULL, WS_CHILD | WS_VISIBLE, 100, 0, 100, 100, dbl_top, NULL, self, NULL);
    dbl_plain_top =
        CreateWindowExW(0, L"KeainieDblPlain", L"plain", WS_OVERLAPPEDWINDOW, 500, 100, 300, 200, NULL, NULL, self, NULL);
    if (!dbl_top || !dbl_plain || !dbl_child || !dbl_plain_top) {
        printf("Window/dblclk_windows\tfailed\n");
        return;
    }
    ShowWindow(dbl_top, SW_SHOWNORMAL);
    SetForegroundWindow(dbl_top);
    dbl_pump(200);
    printf("Window/dblclk_windows\tforeground=%d\n", GetForegroundWindow() == dbl_top);

    /* 同一点：两下、三下、四下 */
    dbl_clicks("top_twice", dbl_top, 250, 150, 2);
    dbl_clicks("top_thrice", dbl_top, 250, 150, 3);
    dbl_clicks("top_four", dbl_top, 250, 150, 4);
    /* 不带 CS_DBLCLKS 的子窗口、带的子窗口 */
    dbl_clicks("plain_twice", dbl_plain, 50, 50, 2);
    dbl_clicks("child_twice", dbl_child, 50, 50, 2);
    /* 两下之间挪开 1、2、3 个像素（横的、竖的） */
    dbl_two_places("moved_x1", dbl_top, 250, 150, dbl_top, 251, 150);
    dbl_two_places("moved_x2", dbl_top, 250, 150, dbl_top, 252, 150);
    dbl_two_places("moved_x3", dbl_top, 250, 150, dbl_top, 253, 150);
    dbl_two_places("moved_y2", dbl_top, 250, 150, dbl_top, 250, 152);
    dbl_two_places("moved_y3", dbl_top, 250, 150, dbl_top, 250, 153);
    /* 两个窗口紧挨着的边上：左边不带的点一下、右边带的点一下；反过来 */
    dbl_two_places("across_plain_to_child", dbl_plain, 99, 50, dbl_child, 0, 50);
    dbl_two_places("across_child_to_plain", dbl_child, 0, 50, dbl_plain, 99, 50);
    /* 隔得比双击时间久 */
    dbl_start();
    dbl_move(dbl_top, 250, 150);
    dbl_press(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP);
    dbl_pump(GetDoubleClickTime() + 150);
    dbl_press(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP);
    dbl_print("slow");
    /* 右键、中键两下；左键一下接右键一下 */
    dbl_start();
    dbl_move(dbl_top, 250, 150);
    dbl_press(MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP);
    dbl_press(MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP);
    dbl_print("right_twice");
    dbl_start();
    dbl_move(dbl_top, 250, 150);
    dbl_press(MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP);
    dbl_press(MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP);
    dbl_print("middle_twice");
    dbl_start();
    dbl_move(dbl_top, 250, 150);
    dbl_press(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP);
    dbl_press(MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP);
    dbl_press(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP);
    dbl_print("left_right_left");
    /* 按下、按下（中间没放开）：第二下是不是双击 */
    dbl_start();
    dbl_move(dbl_top, 250, 150);
    dbl_press(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP);
    dbl_press(MOUSEEVENTF_LEFTDOWN, 0);
    dbl_pump(30);
    dbl_press(MOUSEEVENTF_LEFTUP, 0);
    dbl_print("held_second");

    /* 不带 CS_DBLCLKS 的顶层窗口：客户区两下；标题栏中间两下（只取不派发，不会最大化） */
    ShowWindow(dbl_plain_top, SW_SHOWNORMAL);
    SetForegroundWindow(dbl_plain_top);
    dbl_pump(200);
    dbl_clicks("plain_top_twice", dbl_plain_top, 100, 80, 2);
    GetWindowRect(dbl_plain_top, &r);
    ClientToScreen(dbl_plain_top, &origin);
    dbl_start();
    SetCursorPos((r.left + r.right) / 2, (r.top + origin.y) / 2);
    dbl_pump(40);
    dbl_press(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP);
    dbl_press(MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP);
    dbl_print("caption_twice");

    DestroyWindow(dbl_plain_top);
    DestroyWindow(dbl_top);
    dbl_pump(50);
}
