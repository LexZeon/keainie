/* SPDX-License-Identifier: MIT
 * 钩子（里程碑 M5：Notepad++ 主窗口建好就给本线程装 WH_CALLWNDPROC，装不上就报错退出；保存对话框装 WH_KEYBOARD、WH_CALLWNDPROC，
 * 拖停靠面板装 WH_MOUSE_LL、WH_KEYBOARD_LL。文档「SetWindowsHookExW」「CallNextHookEx」「UnhookWindowsHookEx」
 * 「CallWndProc」「CallWndRetProc」「GetMsgProc」「KeyboardProc」「MouseProc」「LowLevelMouseProc」「LowLevelKeyboardProc」
 * 「CWPSTRUCT」「CWPRETSTRUCT」「MOUSEHOOKSTRUCT」「MSLLHOOKSTRUCT」「KBDLLHOOKSTRUCT」）。
 * 一个顶层窗口 top、一个子窗口 child；窗口过程只记几种消息（WM_USER+1..5、焦点、按键、鼠标），钩子也只记这几种，连着一样的只记一次。
 * 按键、鼠标由另一条线程 SendInput，主线程取消息（PeekMessage PM_REMOVE、TranslateMessage、DispatchMessage）。
 * 只装本线程的钩子和低级钩子：别的类型的全局钩子会注进别的进程，不问。错误码先设成 0xdead 再看。
 * window.c 在 main 前包含这个文件，probe_rawin() 以后调 probe_hook()。 */
static HWND hk_top, hk_child;
static char hk_text[1024];
static HHOOK hk_a, hk_b;
static int hk_block;  /* 钩子要拦的：键盘钩子拦这个虚拟键、低级鼠标钩子拦左键按下 */

static void hk_log(const char *entry)
{
    const char *last = strrchr(hk_text, ' ');
    if (last && !strcmp(last + 1, entry)) return;
    if (strlen(hk_text) + strlen(entry) + 2 > sizeof hk_text) return;
    strcat(hk_text, " ");
    strcat(hk_text, entry);
}

static const char *hk_who(HWND w)
{
    return w == hk_top ? "top" : w == hk_child ? "child" : w == NULL ? "null" : "x";
}

/* 记哪几种消息 */
static int hk_kept(UINT m)
{
    return (m >= WM_USER + 1 && m <= WM_USER + 5) || m == WM_SETFOCUS || m == WM_KILLFOCUS || m == WM_KEYDOWN
        || m == WM_KEYUP || m == WM_CHAR || m == WM_LBUTTONDOWN || m == WM_LBUTTONUP;
}

static LRESULT CALLBACK hk_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char e[64];
    if (hk_kept(m)) {
        if (m >= WM_USER + 1 && m <= WM_USER + 5) sprintf(e, "%s:%x:%lx:%lx", hk_who(w), m, (unsigned long)wp, (unsigned long)lp);
        else sprintf(e, "%s:%x", hk_who(w), m);
        hk_log(e);
    }
    if (m == WM_USER + 1) return 0x77;
    return DefWindowProcW(w, m, wp, lp);
}

static LRESULT CALLBACK hk_cwp(int code, WPARAM wp, LPARAM lp)
{
    const CWPSTRUCT *c = (const CWPSTRUCT *)lp;
    char e[96];
    /* 焦点消息的 wParam 是另一个窗口的句柄，每次不一样：只记是哪个窗口 */
    if (c && (c->message == WM_SETFOCUS || c->message == WM_KILLFOCUS)) {
        sprintf(e, "cwp:%d:%s:%x:%s:%lx:s%d", code, hk_who(c->hwnd), c->message, hk_who((HWND)c->wParam), (unsigned long)c->lParam,
                wp != 0);
        hk_log(e);
    } else if (c && hk_kept(c->message)) {
        sprintf(e, "cwp:%d:%s:%x:%lx:%lx:s%d", code, hk_who(c->hwnd), c->message, (unsigned long)c->wParam, (unsigned long)c->lParam,
                wp != 0);
        hk_log(e);
    }
    return CallNextHookEx(NULL, code, wp, lp);
}

static LRESULT CALLBACK hk_cwpr(int code, WPARAM wp, LPARAM lp)
{
    const CWPRETSTRUCT *c = (const CWPRETSTRUCT *)lp;
    char e[96];
    if (c && hk_kept(c->message)) {
        sprintf(e, "ret:%d:%s:%x:%lx:s%d", code, hk_who(c->hwnd), c->message, (unsigned long)c->lResult, wp != 0);
        hk_log(e);
    }
    return CallNextHookEx(NULL, code, wp, lp);
}

/* 取消息的钩子：WM_USER+4 改成 WM_USER+5，看窗口收到哪个 */
static LRESULT CALLBACK hk_getmsg(int code, WPARAM wp, LPARAM lp)
{
    MSG *m = (MSG *)lp;
    char e[96];
    if (m && hk_kept(m->message)) {
        sprintf(e, "gm:%d:%s:%x:r%lu", code, hk_who(m->hwnd), m->message, (unsigned long)wp);
        hk_log(e);
        if (m->message == WM_USER + 4) m->message = WM_USER + 5;
    }
    return CallNextHookEx(NULL, code, wp, lp);
}

/* 键盘钩子：lParam 的高 16 位是扫描码和标志（第 24 位扩展键、29 Alt、30 之前是否按着、31 是否松开），低 16 位是重复次数 */
static LRESULT CALLBACK hk_kbd(int code, WPARAM wp, LPARAM lp)
{
    char e[96];
    sprintf(e, "kb:%d:%lx:%lx", code, (unsigned long)wp, (unsigned long)(lp & 0xff00ffff));
    hk_log(e);
    if (code == HC_ACTION && (int)wp == hk_block) return 1;
    return CallNextHookEx(NULL, code, wp, lp);
}

static LRESULT CALLBACK hk_mouse(int code, WPARAM wp, LPARAM lp)
{
    const MOUSEHOOKSTRUCT *m = (const MOUSEHOOKSTRUCT *)lp;
    char e[96];
    if (wp == WM_LBUTTONDOWN || wp == WM_LBUTTONUP || wp == WM_MOUSEMOVE) {
        sprintf(e, "ms:%d:%lx:%s:ht%u", code, (unsigned long)wp, m ? hk_who(m->hwnd) : "-", m ? m->wHitTestCode : 99);
        hk_log(e);
    }
    return CallNextHookEx(NULL, code, wp, lp);
}

static LRESULT CALLBACK hk_mouse_ll(int code, WPARAM wp, LPARAM lp)
{
    const MSLLHOOKSTRUCT *m = (const MSLLHOOKSTRUCT *)lp;
    char e[96];
    if (wp == WM_LBUTTONDOWN || wp == WM_LBUTTONUP || wp == WM_MOUSEMOVE) {
        sprintf(e, "mll:%d:%lx:f%lx:x%lu", code, (unsigned long)wp, m ? (unsigned long)m->flags : 99,
                m ? (unsigned long)m->dwExtraInfo : 99);
        hk_log(e);
        if (code == HC_ACTION && hk_block && wp == WM_LBUTTONDOWN) return 1;
    }
    return CallNextHookEx(NULL, code, wp, lp);
}

static LRESULT CALLBACK hk_keyboard_ll(int code, WPARAM wp, LPARAM lp)
{
    const KBDLLHOOKSTRUCT *k = (const KBDLLHOOKSTRUCT *)lp;
    char e[96];
    if (k) {
        sprintf(e, "kll:%d:%lx:%lx:f%lx:x%lu", code, (unsigned long)wp, (unsigned long)k->vkCode, (unsigned long)k->flags,
                (unsigned long)k->dwExtraInfo);
        hk_log(e);
        if (code == HC_ACTION && (int)k->vkCode == hk_block) return 1;
    }
    return CallNextHookEx(NULL, code, wp, lp);
}

/* 连着装的两个：后装的 b 先叫；b 看 hk_block 决定传不传下去 */
static LRESULT CALLBACK hk_first(int code, WPARAM wp, LPARAM lp)
{
    const CWPSTRUCT *c = (const CWPSTRUCT *)lp;
    if (c && c->message == WM_USER + 1) hk_log("a");
    return CallNextHookEx(hk_a, code, wp, lp);
}

static LRESULT CALLBACK hk_second(int code, WPARAM wp, LPARAM lp)
{
    const CWPSTRUCT *c = (const CWPSTRUCT *)lp;
    if (c && c->message == WM_USER + 1) {
        hk_log("b");
        if (hk_block) return 0;
    }
    return CallNextHookEx(hk_b, code, wp, lp);
}

static void hk_pump(DWORD ms)
{
    DWORD start = GetTickCount();
    MSG m;
    do {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        Sleep(5);
    } while (GetTickCount() - start < ms);
}

static void hk_key(WORD vk, DWORD up)
{
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = vk;
    in.ki.dwFlags = up;
    in.ki.dwExtraInfo = 0x55;
    SendInput(1, &in, sizeof in);
    Sleep(30);
}

static void hk_mouse_input(DWORD flags, LONG dx, LONG dy)
{
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_MOUSE;
    in.mi.dx = dx;
    in.mi.dy = dy;
    in.mi.dwFlags = flags;
    in.mi.dwExtraInfo = 0x66;
    SendInput(1, &in, sizeof in);
    Sleep(30);
}

static DWORD WINAPI hk_act(void *arg)
{
    Sleep(100);
    switch ((int)(INT_PTR)arg) {
    case 0: /* 按一下 A */
    case 2:
        hk_key('A', 0);
        hk_key('A', KEYEVENTF_KEYUP);
        break;
    case 1: /* 鼠标挪一下、点一下 */
        hk_mouse_input(MOUSEEVENTF_MOVE, 3, 0);
        hk_mouse_input(MOUSEEVENTF_LEFTDOWN, 0, 0);
        hk_mouse_input(MOUSEEVENTF_LEFTUP, 0, 0);
        break;
    case 3: /* 别的线程发给 top */
        SendMessageW(hk_top, WM_USER + 1, 7, 8);
        break;
    }
    return 0;
}

/* 另一条线程做 which，主线程一直取消息 */
static void hk_drive(int which)
{
    HANDLE t;
    hk_pump(100);
    hk_text[0] = 0;
    t = CreateThread(NULL, 0, hk_act, (void *)(INT_PTR)which, 0, NULL);
    hk_pump(600);
    if (t) {
        WaitForSingleObject(t, 3000);
        CloseHandle(t);
    }
    hk_pump(100);
}

static void hk_say(const char *name)
{
    printf("Window/hook_%s\t%s\n", name, hk_text[0] ? hk_text + 1 : "none");
    hk_text[0] = 0;
}

static void hk_errors(void)
{
    HINSTANCE self = GetModuleHandleW(NULL);
    DWORD tid = GetCurrentThreadId(), e;
    HHOOK h;
    BOOL ok;

    printf("Window/hook_errors\t");
    SetLastError(0xdead);
    h = SetWindowsHookExW(99, hk_cwp, NULL, tid);
    e = GetLastError();
    printf("bad_id=%d error=%lu", h != NULL, e);
    if (h) UnhookWindowsHookEx(h);
    SetLastError(0xdead);
    h = SetWindowsHookExW(WH_CALLWNDPROC, NULL, NULL, tid);
    e = GetLastError();
    printf(" null_proc=%d error=%lu", h != NULL, e);
    if (h) UnhookWindowsHookEx(h);
    SetLastError(0xdead);
    h = SetWindowsHookExW(WH_CALLWNDPROC, hk_cwp, NULL, 0);
    e = GetLastError();
    printf(" global_no_module=%d error=%lu", h != NULL, e);
    if (h) UnhookWindowsHookEx(h);
    SetLastError(0xdead);
    h = SetWindowsHookExW(WH_CALLWNDPROC, hk_cwp, NULL, 0x7ffffff0);
    e = GetLastError();
    printf(" no_thread=%d error=%lu", h != NULL, e);
    if (h) UnhookWindowsHookEx(h);
    SetLastError(0xdead);
    h = SetWindowsHookExW(WH_MOUSE_LL, hk_mouse_ll, self, tid);
    e = GetLastError();
    printf(" ll_thread=%d error=%lu", h != NULL, e);
    if (h) UnhookWindowsHookEx(h);
    SetLastError(0xdead);
    h = SetWindowsHookExW(WH_MOUSE_LL, hk_mouse_ll, NULL, 0);
    e = GetLastError();
    printf(" ll_no_module=%d error=%lu", h != NULL, e);
    if (h) UnhookWindowsHookEx(h);
    /* 本线程的钩子给了模块也行（Notepad++ 就这样） */
    SetLastError(0xdead);
    h = SetWindowsHookExW(WH_CALLWNDPROC, hk_cwp, self, tid);
    e = GetLastError();
    printf(" thread_with_module=%d error=%lu", h != NULL, e);
    SetLastError(0xdead);
    ok = UnhookWindowsHookEx(h);
    e = GetLastError();
    printf(" unhook=%d error=%lu", ok, e);
    SetLastError(0xdead);
    ok = UnhookWindowsHookEx(h);
    e = GetLastError();
    printf(" again=%d error=%lu", ok, e);
    SetLastError(0xdead);
    ok = UnhookWindowsHookEx(NULL);
    e = GetLastError();
    printf(" null=%d error=%lu\n", ok, e);
}

static void probe_hook(void)
{
    WNDCLASSEXW wc;
    HINSTANCE self = GetModuleHandleW(NULL);
    DWORD tid = GetCurrentThreadId();
    HHOOK h, h2;
    LRESULT r;
    RECT rc;

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = hk_proc; wc.hInstance = self;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = L"KeainieHook";
    RegisterClassExW(&wc);
    hk_top = CreateWindowExW(0, L"KeainieHook", L"hook", WS_OVERLAPPEDWINDOW, 160, 160, 400, 240, NULL, NULL, self, NULL);
    hk_child = CreateWindowExW(0, L"KeainieHook", L"child", WS_CHILD | WS_VISIBLE, 10, 10, 100, 60, hk_top, NULL, self, NULL);
    if (!hk_top) {
        printf("Window/hook_window\tfailed\n");
        return;
    }
    ShowWindow(hk_top, SW_SHOWNORMAL);
    SetForegroundWindow(hk_top);
    SetFocus(hk_top);
    hk_pump(300);
    printf("Window/hook_window\tforeground=%d focus=%d\n", GetForegroundWindow() == hk_top, GetFocus() == hk_top);

    hk_errors();

    /* WH_CALLWNDPROC、WH_CALLWNDPROCRET：本线程发的、post 的、改焦点时系统自己发的、别的线程发的 */
    h = SetWindowsHookExW(WH_CALLWNDPROC, hk_cwp, NULL, tid);
    h2 = SetWindowsHookExW(WH_CALLWNDPROCRET, hk_cwpr, NULL, tid);
    printf("Window/hook_installed\tcwp=%d ret=%d\n", h != NULL, h2 != NULL);
    hk_text[0] = 0;
    r = SendMessageW(hk_top, WM_USER + 1, 5, 6);
    hk_log(r == 0x77 ? "result" : "wrong_result");
    hk_say("send");
    PostMessageW(hk_top, WM_USER + 2, 1, 2);
    hk_pump(50);
    hk_say("post");
    SetFocus(hk_child);
    hk_say("focus");
    SetFocus(hk_top);
    hk_text[0] = 0;
    hk_drive(3);
    hk_say("other_thread");
    UnhookWindowsHookEx(h);
    UnhookWindowsHookEx(h2);
    SendMessageW(hk_top, WM_USER + 1, 5, 6);
    hk_say("after_unhook");

    /* 两个一起：后装的先叫，CallNextHookEx 传给先装的；不传，先装的就叫不到，窗口过程照样收到 */
    hk_a = SetWindowsHookExW(WH_CALLWNDPROC, hk_first, NULL, tid);
    hk_b = SetWindowsHookExW(WH_CALLWNDPROC, hk_second, NULL, tid);
    hk_block = 0;
    SendMessageW(hk_top, WM_USER + 1, 5, 6);
    hk_say("chain");
    hk_block = 1;
    SendMessageW(hk_top, WM_USER + 1, 5, 6);
    hk_say("chain_stop");
    hk_block = 0;
    UnhookWindowsHookEx(hk_b);
    SendMessageW(hk_top, WM_USER + 1, 5, 6);
    hk_say("chain_first_left");
    UnhookWindowsHookEx(hk_a);

    /* WH_GETMESSAGE：先看不取、再取；钩子改了消息号，窗口收到改过的 */
    h = SetWindowsHookExW(WH_GETMESSAGE, hk_getmsg, NULL, tid);
    {
        MSG m;
        PostMessageW(hk_top, WM_USER + 3, 0, 0);
        PeekMessageW(&m, NULL, WM_USER + 3, WM_USER + 3, PM_NOREMOVE);
        PeekMessageW(&m, NULL, WM_USER + 3, WM_USER + 3, PM_REMOVE);
        DispatchMessageW(&m);
        hk_say("getmessage");
        PostMessageW(hk_top, WM_USER + 4, 0, 0);
        hk_pump(50);
        hk_say("getmessage_change");
        SendMessageW(hk_top, WM_USER + 1, 5, 6);
        hk_say("getmessage_send");
    }
    UnhookWindowsHookEx(h);

    /* WH_KEYBOARD：取消息时叫；答非 0 的那个按键窗口收不到 */
    SetFocus(hk_top);
    h = SetWindowsHookExW(WH_KEYBOARD, hk_kbd, NULL, tid);
    hk_block = 0;
    hk_drive(0);
    hk_say("keyboard");
    {
        MSG m;
        HANDLE t;
        hk_text[0] = 0;
        t = CreateThread(NULL, 0, hk_act, (void *)(INT_PTR)2, 0, NULL);
        if (t) {
            WaitForSingleObject(t, 3000);
            CloseHandle(t);
        }
        Sleep(100);
        PeekMessageW(&m, NULL, WM_KEYDOWN, WM_KEYDOWN, PM_NOREMOVE);
        hk_pump(200);
        hk_say("keyboard_noremove");
    }
    hk_block = 'A';
    hk_drive(0);
    hk_say("keyboard_block");
    hk_block = 0;
    UnhookWindowsHookEx(h);

    /* WH_MOUSE：光标放在 top 的客户区中间 */
    GetWindowRect(hk_top, &rc);
    SetCursorPos(rc.left + 300, rc.top + 150);
    hk_pump(100);
    h = SetWindowsHookExW(WH_MOUSE, hk_mouse, NULL, tid);
    hk_drive(1);
    hk_say("mouse");
    UnhookWindowsHookEx(h);

    /* 低级钩子：装的线程取消息时叫，带「注入的」标志和额外信息；答非 0 的那一下窗口收不到 */
    h = SetWindowsHookExW(WH_MOUSE_LL, hk_mouse_ll, self, 0);
    hk_drive(1);
    hk_say("mouse_ll");
    hk_block = 1;
    hk_drive(1);
    hk_say("mouse_ll_block");
    hk_block = 0;
    UnhookWindowsHookEx(h);
    h = SetWindowsHookExW(WH_KEYBOARD_LL, hk_keyboard_ll, self, 0);
    hk_drive(0);
    hk_say("keyboard_ll");
    hk_block = 'A';
    hk_drive(0);
    hk_say("keyboard_ll_block");
    hk_block = 0;
    UnhookWindowsHookEx(h);

    DestroyWindow(hk_top);
    hk_pump(50);
}
