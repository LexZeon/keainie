/* SPDX-License-Identifier: MIT
 * 键盘、鼠标输入（ADR 0271；文档「SendInput」「KEYBDINPUT」「MOUSEINPUT」「Keyboard Input Overview」里的 Keystroke Message Flags、
 * 「WM_KEYDOWN」「WM_SYSKEYDOWN」「GetKeyState」「GetAsyncKeyState」「GetKeyboardState」「WM_LBUTTONDOWN」「WM_MOUSEWHEEL」
 * 「SetCursorPos」「GetMessagePos」「MSG」「About Messages and Message Queues」）。
 * 用 SendInput 造按键、点鼠标，看自己前台窗口的队列里取到什么：消息号、wParam、lParam 的每一位，取到之前之后键的状态，
 * 投递的和输入谁先取，鼠标消息的坐标、MSG 里的 pt。
 * 只打和机器无关的：鼠标坐标打客户区里的（窗口里固定的一点），屏幕坐标只打对不对得上。按键消息不交给 DefWindowProc
 * （Alt、F10 会进菜单的模态循环）；最后所有键都放开。window.c 在 main 前包含这个文件，原始输入几问以后调 probe_input()。 */
#define INPUT_APP (WM_APP + 0x371)

static HWND input_window;
static MSG input_got[24];
static int input_count;
static POINT input_target;

static LRESULT CALLBACK input_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    return DefWindowProcW(w, m, wp, lp);
}

static BOOL input_kind(UINT m)
{
    return (m >= WM_KEYFIRST && m <= WM_KEYLAST) || (m >= WM_MOUSEFIRST && m <= WM_MOUSELAST) || m == INPUT_APP;
}

static BOOL input_key_message(UINT m)
{
    return m >= WM_KEYFIRST && m <= WM_KEYLAST;
}

static BOOL input_button_message(UINT m)
{
    return m >= WM_LBUTTONDOWN && m <= WM_MOUSELAST;
}

/* 取一条：输入和自己投的记下，别的（WM_PAINT 这些）交给窗口过程 */
static BOOL input_take_one(void)
{
    MSG m;
    if (!PeekMessageW(&m, input_window, 0, 0, PM_REMOVE)) return FALSE;
    if (input_kind(m.message)) {
        if (input_count < (int)(sizeof(input_got) / sizeof(input_got[0]))) input_got[input_count++] = m;
    } else {
        DispatchMessageW(&m);
    }
    return TRUE;
}

/* 取到 count 条 counted 认的为止（最多 0.3 秒），再把已经在队列里的取完 */
static void input_collect(int count, BOOL (*counted)(UINT))
{
    DWORD start = GetTickCount();
    int seen = 0, i;
    input_count = 0;
    while (seen < count && GetTickCount() - start < 300) {
        if (!input_take_one()) { Sleep(5); continue; }
        for (seen = 0, i = 0; i < input_count; i++) seen += counted(input_got[i].message) != 0;
    }
    while (input_take_one()) {}
}

/* 队列里有 flags 那几种了（不取走），最多等 0.3 秒 */
static BOOL input_wait(UINT flags)
{
    DWORD start = GetTickCount();
    while (!(LOWORD(GetQueueStatus(flags)) & flags)) {
        if (GetTickCount() - start > 300) return FALSE;
        Sleep(5);
    }
    return TRUE;
}

/* 清空：取到的都不记，按键消息也不交给窗口过程 */
static void input_drain(DWORD ms)
{
    DWORD start = GetTickCount();
    MSG m;
    do {
        while (PeekMessageW(&m, input_window, 0, 0, PM_REMOVE))
            if (!input_kind(m.message)) DispatchMessageW(&m);
        Sleep(10);
    } while (GetTickCount() - start < ms);
}

static UINT input_key(WORD vk, WORD scan, DWORD flags)
{
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = vk; in.ki.wScan = scan; in.ki.dwFlags = flags;
    return SendInput(1, &in, sizeof in);
}

static UINT input_mouse(DWORD flags, DWORD data)
{
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_MOUSE;
    in.mi.dwFlags = flags; in.mi.mouseData = data;
    return SendInput(1, &in, sizeof in);
}

static int input_same(POINT a, POINT b)
{
    return a.x == b.x && a.y == b.y;
}

/* 一条一条打：消息号:wParam:lParam；鼠标的 lParam 拆成客户区坐标，滚轮的（屏幕坐标）只打对不对得上 */
static void input_print(const char *id, const char *before)
{
    int i;
    printf("Window/input_%s\t%s", id, before);
    for (i = 0; i < input_count; i++) {
        const MSG *m = &input_got[i];
        printf(i || *before ? " " : "");
        if (m->message == WM_MOUSEWHEEL) {
            POINT at;
            at.x = (short)LOWORD(m->lParam); at.y = (short)HIWORD(m->lParam);
            printf("%04x:%lx:screen=%d", m->message, (unsigned long)m->wParam, input_same(at, input_target));
        } else if (m->message >= WM_MOUSEFIRST && m->message <= WM_MOUSELAST) {
            printf("%04x:%lx:%d,%d", m->message, (unsigned long)m->wParam, (short)LOWORD(m->lParam), (short)HIWORD(m->lParam));
        } else if (m->message == INPUT_APP) {
            printf("app");
        } else {
            printf("%04x:%lx:%08lx", m->message, (unsigned long)m->wParam, (unsigned long)m->lParam);
        }
    }
    printf("\n");
}

/* 按下再放开一个键，打两条消息 */
static void input_press(const char *id, WORD vk, WORD scan, DWORD flags)
{
    char sent[16];
    UINT down = input_key(vk, scan, flags), up = input_key(vk, scan, flags | KEYEVENTF_KEYUP);
    input_collect(2, input_key_message);
    sprintf(sent, "sent=%u%u", down, up);
    input_print(id, sent);
}

/* 这条线程看到的（GetKeyState、GetKeyboardState）和此刻的（GetAsyncKeyState）按没按着 */
static void input_state(char *out, int vk)
{
    BYTE board[256];
    memset(board, 0, sizeof board);
    GetKeyboardState(board);
    sprintf(out, "%d%d%d", (GetKeyState(vk) & 0x8000) != 0, (GetAsyncKeyState(vk) & 0x8000) != 0, (board[vk] & 0x80) != 0);
}

static void probe_input(void)
{
    WNDCLASSEXW wc;
    POINT origin = {0, 0}, now = {0, 0};
    char a[8], b[8], c[8], d[8];
    int toggle;
    UINT status;

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = input_proc; wc.hInstance = GetModuleHandleW(NULL);
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.lpszClassName = L"KeainieInputProbe";
    RegisterClassExW(&wc);
    input_window = CreateWindowExW(0, wc.lpszClassName, L"input", WS_OVERLAPPEDWINDOW, 100, 100, 320, 240, NULL, NULL, wc.hInstance, NULL);
    if (!input_window) { printf("Window/input_window\tfailed\n"); return; }
    ShowWindow(input_window, SW_SHOWNORMAL);
    SetForegroundWindow(input_window);
    input_drain(200);
    printf("Window/input_window\tforeground=%d focus=%d\n", GetForegroundWindow() == input_window, GetFocus() == input_window);

    /* 按键：只给虚拟键、给了扫描码、只给扫描码；方向键带不带扩展位 */
    input_press("key_vk", 'A', 0, 0);
    input_press("key_vk_scan", 'A', 0x1E, 0);
    input_press("key_scancode", 0, 0x1E, KEYEVENTF_SCANCODE);
    input_press("key_right", VK_RIGHT, 0, 0);
    input_press("key_right_extended", VK_RIGHT, 0, KEYEVENTF_EXTENDEDKEY);
    input_press("key_f10", VK_F10, 0, 0);
    input_press("key_space", VK_SPACE, 0, 0);
    input_press("key_return", VK_RETURN, 0, 0);

    /* 左右 Shift：消息里是哪个键，按着时三个问法各答什么 */
    input_key(VK_LSHIFT, 0, 0);
    input_collect(1, input_key_message);
    input_print("lshift_down", "");
    input_state(a, VK_SHIFT); input_state(b, VK_LSHIFT); input_state(c, VK_RSHIFT);
    printf("Window/input_lshift_state\tshift=%s lshift=%s rshift=%s\n", a, b, c);
    input_key(VK_LSHIFT, 0, KEYEVENTF_KEYUP);
    input_collect(1, input_key_message);
    input_print("lshift_up", "");
    input_press("rshift", VK_RSHIFT, 0, 0);
    /* 右 Shift 按着：消息里扫描码是 0，线程看到的还分不分得清左右 */
    input_key(VK_RSHIFT, 0, 0);
    input_collect(1, input_key_message);
    input_state(a, VK_SHIFT); input_state(b, VK_LSHIFT); input_state(c, VK_RSHIFT);
    printf("Window/input_rshift_state\tshift=%s lshift=%s rshift=%s\n", a, b, c);
    input_key(VK_RSHIFT, 0, KEYEVENTF_KEYUP);
    input_collect(1, input_key_message);
    input_press("control", VK_CONTROL, 0, 0);

    /* Alt 按着按 A：四条各是什么消息、第 29 位 */
    input_key(VK_MENU, 0, 0); input_key('A', 0, 0); input_key('A', 0, KEYEVENTF_KEYUP); input_key(VK_MENU, 0, KEYEVENTF_KEYUP);
    input_collect(4, input_key_message);
    input_print("alt_a", "");

    /* 只按一下 Alt 就松开（中间没按别的键）：松开是哪种消息 */
    input_key(VK_MENU, 0, 0); input_key(VK_MENU, 0, KEYEVENTF_KEYUP);
    input_collect(2, input_key_message);
    input_print("alt_alone", "");

    /* Ctrl、Alt 一起按着按 A */
    input_key(VK_CONTROL, 0, 0); input_key(VK_MENU, 0, 0); input_key('A', 0, 0); input_key('A', 0, KEYEVENTF_KEYUP);
    input_key(VK_MENU, 0, KEYEVENTF_KEYUP); input_key(VK_CONTROL, 0, KEYEVENTF_KEYUP);
    input_collect(6, input_key_message);
    input_print("ctrl_alt_a", "");

    /* 按住不放：第二次按下时第 30 位 */
    input_key('A', 0, 0); input_key('A', 0, 0); input_key('A', 0, KEYEVENTF_KEYUP);
    input_collect(3, input_key_message);
    input_print("repeat", "");

    /* 键的状态：GetKeyState、GetKeyboardState 跟着取到的消息变，GetAsyncKeyState 跟着输入变；最低位每按一次翻一下 */
    toggle = GetKeyState('A') & 1;
    input_key('A', 0, 0); input_wait(QS_KEY);
    input_state(a, 'A');
    input_collect(1, input_key_message);
    input_state(b, 'A');
    input_key('A', 0, KEYEVENTF_KEYUP); input_wait(QS_KEY);
    input_state(c, 'A');
    input_collect(1, input_key_message);
    input_state(d, 'A');
    printf("Window/input_state\tdown_before_take=%s down_after_take=%s up_before_take=%s up_after_take=%s toggled=%d\n", a, b, c, d,
           (GetKeyState('A') & 1) != toggle);

    /* 投递的和输入：输入先到、再投一条，队列里两种都在，谁先取 */
    input_key('A', 0, 0); input_wait(QS_KEY);
    PostMessageW(input_window, INPUT_APP, 0, 0);
    /* 高 16 位是队列里现在有的，低 16 位是上次问过以后新来的（文档「GetQueueStatus」） */
    status = GetQueueStatus(QS_KEY | QS_POSTMESSAGE);
    input_collect(2, input_kind);
    {
        char text[16];
        sprintf(text, "status=%x", status);
        input_print("order", text);
    }
    /* 只要按键范围的：投递的那条留着不动 */
    input_key('A', 0, KEYEVENTF_KEYUP); input_wait(QS_KEY);
    PostMessageW(input_window, INPUT_APP, 0, 0);
    {
        MSG m;
        BOOL got = PeekMessageW(&m, input_window, WM_KEYFIRST, WM_KEYLAST, PM_REMOVE);
        UINT first = got ? m.message : 0;
        got = PeekMessageW(&m, input_window, 0, 0, PM_REMOVE);
        printf("Window/input_order_filtered\tkeys_only=%04x then=%s\n", first, got && m.message == INPUT_APP ? "app" : "other");
    }
    input_drain(50);

    /* 鼠标：光标放到客户区 (40, 30)；SetCursorPos 以后队列里有什么 */
    ClientToScreen(input_window, &origin);
    input_target.x = origin.x + 40; input_target.y = origin.y + 30;
    SetCursorPos(input_target.x, input_target.y);
    GetCursorPos(&now);
    printf("Window/input_cursor\tset=%d moved_message=%d\n", input_same(now, input_target), input_wait(QS_MOUSEMOVE));
    input_collect(1, input_kind);
    input_print("cursor_moves", "");

    /* 左键、右键；MSG 的 pt、time，GetMessagePos */
    input_mouse(MOUSEEVENTF_LEFTDOWN, 0); input_mouse(MOUSEEVENTF_LEFTUP, 0);
    input_collect(2, input_button_message);
    input_print("left", "");
    {
        int i, pt = 0, timely = 0, n = 0;
        DWORD tick = GetTickCount(), at = GetMessagePos();
        POINT last;
        for (i = 0; i < input_count; i++) {
            if (!input_button_message(input_got[i].message)) continue;
            n++;
            pt += input_same(input_got[i].pt, input_target);
            timely += tick - input_got[i].time < 5000;
        }
        last.x = (short)LOWORD(at); last.y = (short)HIWORD(at);
        printf("Window/input_left_fields\tbuttons=%d pt_is_cursor=%d time_recent=%d message_pos=%d\n", n, pt, timely, input_same(last, input_target));
    }
    input_mouse(MOUSEEVENTF_RIGHTDOWN, 0); input_mouse(MOUSEEVENTF_RIGHTUP, 0);
    input_collect(2, input_button_message);
    input_print("right", "");

    /* Shift 按着点左键：wParam 里的 MK_ 位 */
    input_key(VK_SHIFT, 0, 0);
    input_mouse(MOUSEEVENTF_LEFTDOWN, 0); input_mouse(MOUSEEVENTF_LEFTUP, 0);
    input_key(VK_SHIFT, 0, KEYEVENTF_KEYUP);
    input_collect(4, input_kind);
    input_print("shift_left", "");

    /* 滚轮往前、往后一格 */
    input_mouse(MOUSEEVENTF_WHEEL, 120); input_mouse(MOUSEEVENTF_WHEEL, (DWORD)-120);
    input_collect(2, input_button_message);
    input_print("wheel", "");

    /* 同一个方向滚两格：一条还是两条 */
    input_mouse(MOUSEEVENTF_WHEEL, 120); input_mouse(MOUSEEVENTF_WHEEL, 120);
    input_collect(1, input_button_message);
    input_print("wheel_twice", "");

    /* 光标连挪两次，中间不取：一条还是两条、坐标是哪一次的 */
    SetCursorPos(origin.x + 10, origin.y + 20);
    SetCursorPos(origin.x + 20, origin.y + 25);
    input_wait(QS_MOUSEMOVE);
    input_collect(1, input_kind);
    input_print("two_moves", "");

    /* 光标挪到客户区 (60, 50)：有没有 WM_MOUSEMOVE、坐标 */
    SetCursorPos(origin.x + 60, origin.y + 50);
    input_wait(QS_MOUSEMOVE);
    input_collect(1, input_kind);
    input_print("cursor_moves_again", "");

    DestroyWindow(input_window);
    input_drain(20);
    printf("Window/input_after\tA=%d shift=%d menu=%d\n", (GetAsyncKeyState('A') & 0x8000) != 0, (GetAsyncKeyState(VK_SHIFT) & 0x8000) != 0,
           (GetAsyncKeyState(VK_MENU) & 0x8000) != 0);
}
