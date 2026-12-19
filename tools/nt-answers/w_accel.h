/* SPDX-License-Identifier: MIT
 * 快捷键表（里程碑 M3：SumatraPDF 的 PageDown、Ctrl+F 都走快捷键；文档「TranslateAccelerator」「CreateAcceleratorTable」「ACCEL」
 * 「Keyboard Accelerators」「WM_COMMAND」「WM_INITMENU」「WM_INITMENUPOPUP」「WM_SYSCOMMAND」）。
 * 一个顶层窗口挂菜单 File（Open 101、Find 102、Exit 103 变灰），一张快捷键表：Ctrl+O→101（FNOINVERT）、Ctrl+F→102、Ctrl+Q→103（变灰的项）、
 * PageDown→301（菜单里没有）、Shift+F3→302、Alt+X→303、字符 'a'→304（不带 FVIRTKEY）、Ctrl+Shift+F→305。
 * 另一条线程 SendInput 按键，主线程每取到一条消息先给 TranslateAcceleratorW，答非 0 的记「ta:消息号」、不再派发，答 0 的照常
 * TranslateMessage、DispatchMessage；窗口过程记收到的键盘、菜单、命令消息，连着一样的只记一次。
 * 再问提前打的字归谁：焦点在 child 上时另一条线程按 A，主线程先不取消息、等按完，把焦点挪到 child2，再取（文档「Keyboard Input」：
 * 按键先进线程的队列）。
 * 还问几样不用按键的：表是 NULL、表已经删了、窗口是 NULL、消息不是键盘的。错误码先设成 0xdead 再看。
 * window.c 在 main 前包含这个文件，probe_dibsec() 以后调 probe_accel()。 */
static HWND acc_top, acc_child, acc_child2;
static HMENU acc_bar, acc_file;
static HACCEL acc_table;
static char acc_text[1024];

static void acc_log(const char *entry)
{
    const char *last = strrchr(acc_text, ' ');
    if (last && !strcmp(last + 1, entry)) return;
    if (strlen(acc_text) + strlen(entry) + 2 > sizeof acc_text) return;
    strcat(acc_text, " ");
    strcat(acc_text, entry);
}

static const char *acc_menu_name(HMENU m)
{
    if (m == NULL) return "none";
    if (m == acc_bar) return "bar";
    if (m == acc_file) return "file";
    return "other";
}

static LRESULT CALLBACK acc_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char e[96];
    const char *who = w == acc_top ? "top" : w == acc_child ? "child" : w == acc_child2 ? "child2" : "x";
    e[0] = 0;
    switch (m) {
    case WM_KEYDOWN: sprintf(e, "%s:kd:%lx", who, (unsigned long)wp); break;
    case WM_SYSKEYDOWN: sprintf(e, "%s:skd:%lx", who, (unsigned long)wp); break;
    case WM_CHAR: sprintf(e, "%s:ch:%lx", who, (unsigned long)wp); break;
    case WM_SYSCHAR: sprintf(e, "%s:sch:%lx", who, (unsigned long)wp); break;
    case WM_COMMAND: sprintf(e, "%s:cmd:%u:%u:%d", who, (unsigned)LOWORD(wp), (unsigned)HIWORD(wp), lp != 0); break;
    case WM_SYSCOMMAND: sprintf(e, "%s:sys:%04lx", who, (unsigned long)(wp & 0xfff0)); break;
    case WM_INITMENU: sprintf(e, "%s:init:%s", who, acc_menu_name((HMENU)wp)); break;
    case WM_INITMENUPOPUP: sprintf(e, "%s:popup:%s:%d:%d", who, acc_menu_name((HMENU)wp), (int)LOWORD(lp), (int)HIWORD(lp)); break;
    case WM_MENUSELECT: sprintf(e, "%s:sel", who); break;
    case WM_ENTERMENULOOP: sprintf(e, "%s:enter", who); break;
    }
    if (e[0]) acc_log(e);
    /* Alt+X 交给 DefWindowProc 会打开菜单（SC_KEYMENU）；这里只记，不让它开菜单，免得卡住后面的题 */
    if (m == WM_SYSCHAR) return 0;
    return DefWindowProcW(w, m, wp, lp);
}

static void acc_pump(DWORD ms)
{
    DWORD start = GetTickCount();
    MSG m;
    char e[32];
    do {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            if (TranslateAcceleratorW(acc_top, acc_table, &m)) {
                sprintf(e, "ta:%x", m.message);
                acc_log(e);
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        Sleep(5);
    } while (GetTickCount() - start < ms);
}

static void acc_key(WORD vk, DWORD up)
{
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = vk;
    in.ki.dwFlags = up;
    SendInput(1, &in, sizeof in);
    Sleep(30);
}

/* 按着 mod1、mod2（0 是不按）点一下 vk */
static void acc_chord(WORD mod1, WORD mod2, WORD vk)
{
    if (mod1) acc_key(mod1, 0);
    if (mod2) acc_key(mod2, 0);
    acc_key(vk, 0);
    acc_key(vk, KEYEVENTF_KEYUP);
    if (mod2) acc_key(mod2, KEYEVENTF_KEYUP);
    if (mod1) acc_key(mod1, KEYEVENTF_KEYUP);
}

static DWORD WINAPI acc_act(void *arg)
{
    Sleep(150);
    switch ((int)(INT_PTR)arg) {
    case 0: acc_chord(VK_CONTROL, 0, 'F'); break;           /* 菜单里有、能用的项 */
    case 1: acc_chord(VK_CONTROL, 0, 'Q'); break;           /* 菜单里变灰的项 */
    case 2: acc_chord(0, 0, VK_NEXT); break;                /* 菜单里没有 */
    case 3: acc_chord(VK_SHIFT, 0, VK_F3); break;
    case 4: acc_chord(VK_MENU, 0, 'X'); break;              /* Alt 组合：WM_SYSKEYDOWN */
    case 5: acc_chord(0, 0, 'A'); break;                    /* 字符 'a' */
    case 6: acc_chord(VK_SHIFT, 0, 'A'); break;             /* 字符 'A'：分不分大小写 */
    case 7: acc_chord(VK_CONTROL, 0, 'O'); break;           /* FNOINVERT 的菜单项 */
    case 8: acc_chord(0, 0, 'F'); break;                    /* 不按 Ctrl 的 F：不该对上 */
    case 9: acc_chord(VK_CONTROL, VK_SHIFT, 'F'); break;    /* Ctrl+Shift+F 有自己的一项，不是 Ctrl+F */
    case 10: acc_chord(VK_CONTROL, VK_SHIFT, 'O'); break;   /* Ctrl+Shift+O 表里没有：多按了 Shift 对不上 Ctrl+O */
    case 11: /* 按住 PageDown 不放：第二下是重复的 */
        acc_key(VK_NEXT, 0);
        acc_key(VK_NEXT, 0);
        acc_key(VK_NEXT, KEYEVENTF_KEYUP);
        break;
    case 12: acc_chord(VK_CONTROL, 0, 'F'); break;          /* 焦点在子窗口上 */
    }
    return 0;
}

static DWORD WINAPI acc_type_a(void *arg)
{
    (void)arg;
    acc_key('A', 0);
    acc_key('A', KEYEVENTF_KEYUP);
    return 0;
}

/* 按键进了队列、程序还没取的时候焦点换了：WM_KEYDOWN 给按下时的焦点还是取的时候的焦点 */
static void acc_typeahead(void)
{
    HANDLE t;
    acc_pump(150);
    SetFocus(acc_child);
    acc_pump(50);
    acc_text[0] = 0;
    t = CreateThread(NULL, 0, acc_type_a, NULL, 0, NULL);
    if (t) {
        WaitForSingleObject(t, 3000);
        CloseHandle(t);
    }
    Sleep(200);
    SetFocus(acc_child2);
    acc_pump(400);
    printf("Window/accel_typeahead\t%s\n", acc_text[0] ? acc_text + 1 : "none");
}

static void acc_run(const char *name, int which)
{
    HANDLE t;
    acc_pump(150);
    acc_text[0] = 0;
    t = CreateThread(NULL, 0, acc_act, (void *)(INT_PTR)which, 0, NULL);
    acc_pump(900);
    if (t) {
        WaitForSingleObject(t, 3000);
        CloseHandle(t);
    }
    acc_pump(150);
    printf("Window/accel_%s\t%s\n", name, acc_text[0] ? acc_text + 1 : "none");
}

static void probe_accel(void)
{
    WNDCLASSEXW wc;
    HINSTANCE self = GetModuleHandleW(NULL);
    ACCEL keys[8] = {
        {FVIRTKEY | FCONTROL | FNOINVERT, 'O', 101},
        {FVIRTKEY | FCONTROL, 'F', 102},
        {FVIRTKEY | FCONTROL, 'Q', 103},
        {FVIRTKEY, VK_NEXT, 301},
        {FVIRTKEY | FSHIFT, VK_F3, 302},
        {FVIRTKEY | FALT, 'X', 303},
        {0, 'a', 304},
        {FVIRTKEY | FCONTROL | FSHIFT, 'F', 305},
    };
    ACCEL back[10];
    MSG fake;
    HACCEL gone;
    DWORD e;
    int r, n;

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = acc_proc; wc.hInstance = self;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = L"KeainieAccel";
    RegisterClassExW(&wc);

    acc_bar = CreateMenu();
    acc_file = CreatePopupMenu();
    AppendMenuW(acc_file, MF_STRING, 101, L"&Open\tCtrl+O");
    AppendMenuW(acc_file, MF_STRING, 102, L"&Find\tCtrl+F");
    AppendMenuW(acc_file, MF_STRING | MF_GRAYED, 103, L"E&xit\tCtrl+Q");
    AppendMenuW(acc_bar, MF_POPUP, (UINT_PTR)acc_file, L"&File");
    acc_table = CreateAcceleratorTableW(keys, 8);
    n = CopyAcceleratorTableW(acc_table, NULL, 0);
    r = CopyAcceleratorTableW(acc_table, back, 10);
    printf("Window/accel_table\tok=%d count=%d copied=%d same=%d\n", acc_table != NULL, n, r,
           r == 8 && back[1].fVirt == (FVIRTKEY | FCONTROL) && back[1].key == 'F' && back[1].cmd == 102);

    acc_top = CreateWindowExW(0, L"KeainieAccel", L"accel", WS_OVERLAPPEDWINDOW, 140, 140, 400, 240, NULL, acc_bar, self, NULL);
    acc_child = CreateWindowExW(0, L"KeainieAccel", L"child", WS_CHILD | WS_VISIBLE, 10, 10, 100, 60, acc_top, NULL, self, NULL);
    acc_child2 = CreateWindowExW(0, L"KeainieAccel", L"child2", WS_CHILD | WS_VISIBLE, 120, 10, 100, 60, acc_top, NULL, self, NULL);
    if (!acc_top || !acc_table) {
        printf("Window/accel_window\tfailed\n");
        return;
    }
    ShowWindow(acc_top, SW_SHOWNORMAL);
    SetForegroundWindow(acc_top);
    SetFocus(acc_top);
    acc_pump(300);
    printf("Window/accel_window\tforeground=%d focus=%d\n", GetForegroundWindow() == acc_top, GetFocus() == acc_top);

    /* 不用按键的：造一条 Ctrl 没按着的 PageDown 消息直接给 */
    memset(&fake, 0, sizeof fake);
    fake.hwnd = acc_top;
    fake.message = WM_KEYDOWN;
    fake.wParam = VK_NEXT;
    fake.lParam = 1;
    acc_text[0] = 0;
    SetLastError(0xdead);
    r = TranslateAcceleratorW(acc_top, acc_table, &fake);
    e = GetLastError();
    acc_pump(50);
    printf("Window/accel_direct\tret=%d error=%lu log=%s\n", r, e, acc_text[0] ? acc_text + 1 : "none");
    SetLastError(0xdead);
    r = TranslateAcceleratorW(acc_top, NULL, &fake);
    e = GetLastError();
    printf("Window/accel_bad\tnull_table=%d error=%lu", r, e);
    SetLastError(0xdead);
    r = TranslateAcceleratorW(NULL, acc_table, &fake);
    e = GetLastError();
    printf(" null_window=%d error=%lu", r, e);
    fake.message = WM_MOUSEMOVE;
    SetLastError(0xdead);
    r = TranslateAcceleratorW(acc_top, acc_table, &fake);
    e = GetLastError();
    printf(" not_key=%d error=%lu", r, e);
    fake.message = WM_KEYUP;
    SetLastError(0xdead);
    r = TranslateAcceleratorW(acc_top, acc_table, &fake);
    e = GetLastError();
    printf(" keyup=%d error=%lu", r, e);
    gone = CreateAcceleratorTableW(keys, 8);
    DestroyAcceleratorTable(gone);
    fake.message = WM_KEYDOWN;
    SetLastError(0xdead);
    r = TranslateAcceleratorW(acc_top, gone, &fake);
    e = GetLastError();
    printf(" destroyed=%d error=%lu\n", r, e);
    acc_pump(50);

    acc_run("ctrl_f", 0);
    acc_run("grayed", 1);
    acc_run("pagedown", 2);
    acc_run("shift_f3", 3);
    acc_run("alt_x", 4);
    acc_run("char_a", 5);
    acc_run("char_shift_a", 6);
    acc_run("noinvert", 7);
    acc_run("plain_f", 8);
    acc_run("ctrl_shift_f", 9);
    acc_run("extra_shift", 10);
    acc_run("repeat", 11);
    SetFocus(acc_child);
    acc_pump(50);
    acc_run("child_focus", 12);
    acc_typeahead();
    DestroyWindow(acc_top);
    DestroyAcceleratorTable(acc_table);
    acc_pump(50);
}
