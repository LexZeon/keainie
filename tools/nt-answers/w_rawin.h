/* SPDX-License-Identifier: MIT
 * 原始输入（WM_INPUT，文档「Raw Input」「GetRawInputData」「RAWMOUSE」）：登记鼠标（页 1、用法 2）以后 SendInput 挪、按、滚，
 * 记下 WM_INPUT 和老的鼠标消息（WM_MOUSEMOVE、WM_LBUTTONDOWN…）谁先谁后、wParam，GetRawInputData 各种问法答什么。
 * 里程碑 M4：SDL2 的相对鼠标模式（DOOM Retro 转身、开枪）只认 WM_INPUT。
 * 数据要在窗口过程处理 WM_INPUT 时取（文档：句柄在那时有效），取到的整理成一行字存着，派发完再打。
 */
static int raw_recording;
static char raw_seen[512];
static char raw_first[512];
static char raw_errors[256];
static int raw_inputs;
static HRAWINPUT raw_handle;

static void raw_note(const char *text)
{
    if (strlen(raw_seen) + strlen(text) + 2 < sizeof raw_seen) {
        if (raw_seen[0]) strcat(raw_seen, ",");
        strcat(raw_seen, text);
    }
}

/* 一条 WM_INPUT 的内容：大小、头、鼠标那几项 */
static void raw_describe(HRAWINPUT h, WPARAM wp, char *out, size_t room)
{
    UINT size = 0, got_size;
    RAWINPUTHEADER head;
    RAWINPUT in;
    UINT ask_size = GetRawInputData(h, RID_INPUT, NULL, &size, sizeof(RAWINPUTHEADER));
    UINT head_size = sizeof head;
    UINT got_head;
    memset(&head, 0x5a, sizeof head);
    got_head = GetRawInputData(h, RID_HEADER, &head, &head_size, sizeof(RAWINPUTHEADER));
    memset(&in, 0x5a, sizeof in);
    got_size = sizeof in;
    got_size = GetRawInputData(h, RID_INPUT, &in, &got_size, sizeof(RAWINPUTHEADER));
    snprintf(out, room,
             "wparam=%lu ask=%d,%u head=%d type=%lu size=%lu dev=%d hwparam=%lu got=%d flags=%u buttons=%04x data=%d raw=%lu x=%ld y=%ld extra=%lx",
             (unsigned long)wp, (int)ask_size, size, (int)got_head, (unsigned long)head.dwType, (unsigned long)head.dwSize,
             head.hDevice != NULL, (unsigned long)head.wParam, (int)got_size, in.data.mouse.usFlags, in.data.mouse.usButtonFlags,
             (short)in.data.mouse.usButtonData, (unsigned long)in.data.mouse.ulRawButtons, (long)in.data.mouse.lLastX,
             (long)in.data.mouse.lLastY, (unsigned long)in.data.mouse.ulExtraInformation);
}

/* 句柄不对、头的大小不对、放不下、命令不对：各答什么、错误码 */
static void raw_bad_calls(HRAWINPUT h)
{
    char buffer[64];
    UINT size, r[6];
    DWORD e[6];
    size = sizeof buffer;
    SetLastError(0);
    r[0] = GetRawInputData((HRAWINPUT)(ULONG_PTR)0x1234, RID_INPUT, buffer, &size, sizeof(RAWINPUTHEADER));
    e[0] = GetLastError();
    size = sizeof buffer;
    SetLastError(0);
    r[1] = GetRawInputData(h, RID_INPUT, buffer, &size, sizeof(RAWINPUTHEADER) - 1);
    e[1] = GetLastError();
    size = 10;
    SetLastError(0);
    r[2] = GetRawInputData(h, RID_INPUT, buffer, &size, sizeof(RAWINPUTHEADER));
    e[2] = GetLastError();
    UINT after_small = size;
    size = sizeof buffer;
    SetLastError(0);
    r[3] = GetRawInputData(h, 0x12345, buffer, &size, sizeof(RAWINPUTHEADER));
    e[3] = GetLastError();
    SetLastError(0);
    r[4] = GetRawInputData(h, RID_INPUT, buffer, NULL, sizeof(RAWINPUTHEADER));
    e[4] = GetLastError();
    size = 10;
    SetLastError(0);
    r[5] = GetRawInputData(h, RID_HEADER, buffer, &size, sizeof(RAWINPUTHEADER));
    e[5] = GetLastError();
    snprintf(raw_errors, sizeof raw_errors,
             "bad_handle=%d,%lu bad_header=%d,%lu small=%d,%lu,%u bad_command=%d,%lu null_size=%d,%lu small_header=%d,%lu", (int)r[0],
             (unsigned long)e[0], (int)r[1], (unsigned long)e[1], (int)r[2], (unsigned long)e[2], after_small, (int)r[3],
             (unsigned long)e[3], (int)r[4], (unsigned long)e[4], (int)r[5], (unsigned long)e[5]);
}

static LRESULT CALLBACK raw_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp)
{
    if (raw_recording) {
        char text[24];
        switch (msg) {
        case WM_INPUT:
            snprintf(text, sizeof text, "input%lu", (unsigned long)wp);
            raw_note(text);
            if (raw_inputs++ == 0) {
                raw_handle = (HRAWINPUT)lp;
                raw_describe((HRAWINPUT)lp, wp, raw_first, sizeof raw_first);
                if (!raw_errors[0]) raw_bad_calls((HRAWINPUT)lp);
            }
            break;
        case WM_MOUSEMOVE: raw_note("move"); break;
        case WM_LBUTTONDOWN: raw_note("ldown"); break;
        case WM_LBUTTONUP: raw_note("lup"); break;
        case WM_MOUSEWHEEL: raw_note("wheel"); break;
        }
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

static void raw_pump(void)
{
    MSG m;
    int quiet = 0;
    while (quiet < 15) {
        if (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            DispatchMessageW(&m);
            quiet = 0;
        } else {
            Sleep(10);
            quiet++;
        }
    }
}

static void raw_mouse(DWORD flags, LONG dx, LONG dy, DWORD data)
{
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_MOUSE;
    in.mi.dx = dx;
    in.mi.dy = dy;
    in.mi.mouseData = data;
    in.mi.dwFlags = flags;
    in.mi.dwExtraInfo = 0x1234;
    SendInput(1, &in, sizeof in);
}

/* 录一段：清空、做 what、取完消息 */
static void raw_start(void)
{
    raw_seen[0] = raw_first[0] = 0;
    raw_inputs = 0;
    raw_handle = NULL;
    raw_recording = 1;
}

static BOOL raw_register(HWND target, DWORD flags)
{
    RAWINPUTDEVICE d;
    d.usUsagePage = 1;
    d.usUsage = 2;
    d.dwFlags = flags;
    d.hwndTarget = target;
    return RegisterRawInputDevices(&d, 1, sizeof d);
}

static void probe_rawin(void)
{
    WNDCLASSW wc;
    HWND w;
    BOOL ok;
    char later[96];
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = raw_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieRawIn";
    RegisterClassW(&wc);
    w = CreateWindowExW(0, L"KeainieRawIn", L"raw", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 400, 300, NULL, NULL,
                        GetModuleHandleW(NULL), NULL);
    if (!w) {
        printf("Window/rawin_move\tfailed\n");
        return;
    }
    SetForegroundWindow(w);
    SetFocus(w);
    /* 光标先放到窗口正中，挪、按都落在客户区里 */
    SetCursorPos(300, 260);
    raw_pump();

    ok = raw_register(w, 0);
    raw_start();
    raw_mouse(MOUSEEVENTF_MOVE, 7, -3, 0);
    raw_pump();
    raw_recording = 0;
    printf("Window/rawin_move\tregistered=%d seen=%s first=%s\n", ok, raw_seen, raw_first);
    printf("Window/rawin_errors\t%s\n", raw_errors);
    {
        /* 探路（不算分）：派发完以后旧句柄还问得到吗 */
        UINT size = 0;
        SetLastError(0);
        UINT r = GetRawInputData(raw_handle, RID_INPUT, NULL, &size, sizeof(RAWINPUTHEADER));
        snprintf(later, sizeof later, "ret=%d err=%lu size=%u", (int)r, (unsigned long)GetLastError(), size);
        printf("Explore/rawin_old_handle\t%s\n", later);
    }

    raw_start();
    raw_mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
    raw_pump();
    raw_recording = 0;
    printf("Window/rawin_down\tseen=%s first=%s\n", raw_seen, raw_first);
    raw_start();
    raw_mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    raw_pump();
    raw_recording = 0;
    printf("Window/rawin_up\tseen=%s first=%s\n", raw_seen, raw_first);
    raw_start();
    raw_mouse(MOUSEEVENTF_WHEEL, 0, 0, (DWORD)-120);
    raw_pump();
    raw_recording = 0;
    printf("Window/rawin_wheel\tseen=%s first=%s\n", raw_seen, raw_first);
    raw_start();
    raw_mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_LEFTDOWN, -4, 5, 0);
    raw_mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    raw_pump();
    raw_recording = 0;
    printf("Window/rawin_move_down\tseen=%s first=%s\n", raw_seen, raw_first);

    /* 不要老的鼠标消息 */
    ok = raw_register(w, RIDEV_NOLEGACY);
    raw_start();
    raw_mouse(MOUSEEVENTF_MOVE, 3, 2, 0);
    raw_mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
    raw_mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    raw_pump();
    raw_recording = 0;
    printf("Window/rawin_nolegacy\tregistered=%d seen=%s\n", ok, raw_seen);

    /* 不给窗口：给有键盘焦点的窗口 */
    ok = raw_register(NULL, 0);
    raw_start();
    raw_mouse(MOUSEEVENTF_MOVE, -2, 0, 0);
    raw_pump();
    raw_recording = 0;
    /* 老的 WM_MOUSEMOVE 有时晚到、算进下一段（真 Windows 两遍不一样），只打 WM_INPUT 有几条 */
    printf("Window/rawin_no_target\tregistered=%d inputs=%d first=%s\n", ok, raw_inputs, raw_first);

    /* 撤了登记：没有 WM_INPUT */
    ok = raw_register(NULL, RIDEV_REMOVE);
    raw_start();
    raw_mouse(MOUSEEVENTF_MOVE, 1, 1, 0);
    raw_pump();
    raw_recording = 0;
    printf("Window/rawin_removed\tremoved=%d inputs=%d\n", ok, raw_inputs);
    DestroyWindow(w);
    raw_pump();
}
