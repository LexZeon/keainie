/* SPDX-License-Identifier: MIT
 * 弹出菜单（里程碑 M7：外壳的开始菜单；文档「TrackPopupMenuEx」「TrackPopupMenu」「WM_ENTERMENULOOP」「WM_INITMENU」
 * 「WM_INITMENUPOPUP」「WM_MENUSELECT」「WM_UNINITMENUPOPUP」「WM_EXITMENULOOP」「GetMenuItemRect」「SetShellWindow」
 * 「GetShellWindow」「SystemParametersInfoW」的 SPI_SETWORKAREA）。
 * 菜单：Open 101、分隔线、More（子菜单：Alpha 401、Beta 402）、Exit 102 变灰。主线程 TrackPopupMenuEx（它自己转循环，
 * 选了或者不选了才回来），另一条线程 SendInput 点、按键；窗口过程记菜单的消息，连着一样的只记一次。每题打 TrackPopupMenuEx 答的、
 * 错误码、消息；弹出来以后菜单项在哪（相对给的那一点）另打。window.c 在 main 前包含这个文件，菜单栏几问以后调 probe_popup()。 */
static HWND pop_top;
static HMENU pop_menu, pop_more;
static char pop_text[1024];
static char pop_place[160];
static POINT pop_at;

static const char *pop_menu_name(HMENU m)
{
    if (m == NULL) return "none";
    if (m == pop_menu) return "menu";
    if (m == pop_more) return "more";
    return "other";
}

static void pop_log(const char *entry)
{
    const char *last = strrchr(pop_text, ' ');
    if (last && !strcmp(last + 1, entry)) return;
    if (strlen(pop_text) + strlen(entry) + 2 > sizeof pop_text) return;
    strcat(pop_text, " ");
    strcat(pop_text, entry);
}

static LRESULT CALLBACK pop_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char e[96];
    e[0] = 0;
    switch (m) {
    case WM_ENTERMENULOOP: sprintf(e, "enter:%lu", (unsigned long)wp); break;
    case WM_EXITMENULOOP: sprintf(e, "exit:%lu", (unsigned long)wp); break;
    case WM_INITMENU: sprintf(e, "init:%s", pop_menu_name((HMENU)wp)); break;
    case WM_INITMENUPOPUP: sprintf(e, "popup:%s:%d:%d", pop_menu_name((HMENU)wp), (int)LOWORD(lp), (int)HIWORD(lp)); break;
    case WM_UNINITMENUPOPUP: sprintf(e, "unpopup:%s", pop_menu_name((HMENU)wp)); break;
    case WM_MENUSELECT:
        sprintf(e, "sel:%x:%04x:%s", (unsigned)LOWORD(wp), (unsigned)HIWORD(wp), pop_menu_name((HMENU)lp));
        break;
    case WM_ENTERIDLE: strcpy(e, "idle"); break;
    case WM_COMMAND: sprintf(e, "cmd:%u:%u", (unsigned)LOWORD(wp), (unsigned)HIWORD(wp)); break;
    }
    if (w == pop_top && e[0]) pop_log(e);
    return DefWindowProcW(w, m, wp, lp);
}

static void pop_pump(DWORD ms)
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

static POINT pop_mid(RECT r)
{
    POINT p;
    p.x = (r.left + r.right) / 2;
    p.y = (r.top + r.bottom) / 2;
    return p;
}

/* 下面几个在点、按键的那条线程上跑 */
static void pop_click(POINT at)
{
    INPUT in[2];
    SetCursorPos(at.x, at.y);
    Sleep(60);
    memset(in, 0, sizeof in);
    in[0].type = in[1].type = INPUT_MOUSE;
    in[0].mi.dwFlags = MOUSEEVENTF_LEFTDOWN;
    in[1].mi.dwFlags = MOUSEEVENTF_LEFTUP;
    SendInput(2, in, sizeof in[0]);
}

static void pop_tap(WORD vk)
{
    INPUT in[2];
    memset(in, 0, sizeof in);
    in[0].type = in[1].type = INPUT_KEYBOARD;
    in[0].ki.wVk = in[1].ki.wVk = vk;
    in[1].ki.dwFlags = KEYEVENTF_KEYUP;
    SendInput(2, in, sizeof in[0]);
    Sleep(60);
}

/* 弹出来的菜单 m 的第 i 项在屏幕上哪；问不到答 FALSE */
static BOOL pop_item(HMENU m, int i, RECT *r)
{
    return GetMenuItemRect(NULL, m, i, r);
}

static void pop_click_item(HMENU m, int i)
{
    RECT r;
    if (pop_item(m, i, &r)) {
        pop_click(pop_mid(r));
    } else {
        pop_tap(VK_ESCAPE);
        pop_tap(VK_ESCAPE);
    }
}

/* 各项相对给的那一点在哪：第一项的左上、最后一项（第 3 项）的右下 */
static void pop_record_place(void)
{
    RECT first, last;
    int a = pop_item(pop_menu, 0, &first), b = pop_item(pop_menu, 3, &last);
    sprintf(pop_place, "ok=%d,%d first=%ld,%ld last_end=%ld,%ld", a, b, first.left - pop_at.x, first.top - pop_at.y,
            last.right - pop_at.x, last.bottom - pop_at.y);
    if (!a || !b) sprintf(pop_place, "ok=%d,%d", a, b);
}

static DWORD WINAPI pop_act(void *arg)
{
    RECT r;
    Sleep(300);
    switch ((int)(INT_PTR)arg) {
    case 0: /* 记下摆在哪，Esc */
        pop_record_place();
        pop_tap(VK_ESCAPE);
        break;
    case 1: /* 点 Open */
        pop_click_item(pop_menu, 0);
        break;
    case 2: /* 点菜单外面 */
        if (pop_item(pop_menu, 0, &r)) {
            POINT away = {r.right + 200, r.bottom + 200};
            pop_click(away);
        } else {
            pop_tap(VK_ESCAPE);
        }
        break;
    case 3: /* 点变灰的 Exit，再 Esc */
        pop_click_item(pop_menu, 3);
        Sleep(300); pop_tap(VK_ESCAPE);
        break;
    case 4: /* 点 More（子菜单弹出来），再点 Alpha */
        pop_click_item(pop_menu, 2);
        Sleep(500); pop_click_item(pop_more, 0);
        break;
    case 5: /* 键盘：下、下（跳过分隔线到 More）、右（开子菜单）、下、回车 */
        pop_tap(VK_DOWN);
        Sleep(100); pop_tap(VK_DOWN);
        Sleep(100); pop_tap(VK_RIGHT);
        Sleep(300); pop_tap(VK_DOWN);
        Sleep(100); pop_tap(VK_RETURN);
        break;
    case 6: /* 光标停在 More 上不点，等一会儿，看子菜单弹没弹，Esc、Esc */
        if (pop_item(pop_menu, 2, &r)) {
            POINT p = pop_mid(r);
            SetCursorPos(p.x, p.y);
            Sleep(60);
            SetCursorPos(p.x + 1, p.y);
        }
        Sleep(1200);
        sprintf(pop_place, "more_open=%d", pop_item(pop_more, 0, &r));
        pop_tap(VK_ESCAPE);
        Sleep(200); pop_tap(VK_ESCAPE);
        break;
    case 7: /* 子菜单开着按左：只关子菜单；再 Esc */
        pop_tap(VK_DOWN);
        Sleep(100); pop_tap(VK_DOWN);
        Sleep(100); pop_tap(VK_RIGHT);
        Sleep(300); pop_tap(VK_LEFT);
        Sleep(300);
        sprintf(pop_place, "more_open=%d", pop_item(pop_more, 0, &r));
        pop_tap(VK_ESCAPE);
        break;
    case 8: /* 助记键 o（Open） */
        pop_tap('O');
        break;
    }
    return 0;
}

static void pop_run(const char *name, int which, UINT flags)
{
    RECT c;
    POINT away;
    HANDLE t;
    BOOL got;
    DWORD err;
    GetClientRect(pop_top, &c);
    away = pop_mid(c);
    ClientToScreen(pop_top, &away);
    SetCursorPos(away.x, away.y);
    pop_pump(GetDoubleClickTime() + 100);
    SetForegroundWindow(pop_top);
    pop_text[0] = 0;
    pop_place[0] = 0;
    pop_at.x = away.x - 60;
    pop_at.y = away.y - 20;
    t = CreateThread(NULL, 0, pop_act, (void *)(INT_PTR)which, 0, NULL);
    SetLastError(0xdead);
    got = TrackPopupMenuEx(pop_menu, flags, pop_at.x, pop_at.y, pop_top, NULL);
    err = GetLastError();
    if (t) {
        WaitForSingleObject(t, 4000);
        CloseHandle(t);
    }
    pop_pump(200);
    printf("Window/popup_%s\tret=%d err=%lu %s%s%s\n", name, (int)got, err == 0xdead ? 0xdeadUL : (unsigned long)err,
           pop_text[0] ? pop_text + 1 : "none", pop_place[0] ? " | " : "", pop_place);
}

static void probe_popup(void)
{
    WNDCLASSEXW wc;
    HINSTANCE self = GetModuleHandleW(NULL);
    HWND shell;
    RECT old, set, got;
    int ok;
    char name[64];

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = pop_proc; wc.hInstance = self;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = L"KeainiePopupOwner";
    RegisterClassExW(&wc);

    pop_menu = CreatePopupMenu();
    pop_more = CreatePopupMenu();
    AppendMenuW(pop_more, MF_STRING, 401, L"&Alpha");
    AppendMenuW(pop_more, MF_STRING, 402, L"&Beta");
    AppendMenuW(pop_menu, MF_STRING, 101, L"&Open");
    AppendMenuW(pop_menu, MF_SEPARATOR, 0, NULL);
    AppendMenuW(pop_menu, MF_POPUP, (UINT_PTR)pop_more, L"&More");
    AppendMenuW(pop_menu, MF_STRING | MF_GRAYED, 102, L"E&xit");
    pop_top = CreateWindowExW(0, L"KeainiePopupOwner", L"popup", WS_OVERLAPPEDWINDOW, 160, 160, 400, 300, NULL, NULL, self, NULL);
    if (!pop_top) {
        printf("Window/popup_window\tfailed\n");
        return;
    }
    ShowWindow(pop_top, SW_SHOWNORMAL);
    SetForegroundWindow(pop_top);
    pop_pump(300);

    pop_run("place_top_left", 0, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD);
    pop_run("place_bottom_left", 0, TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD);
    pop_run("place_right", 0, TPM_RIGHTALIGN | TPM_TOPALIGN | TPM_RETURNCMD);
    pop_run("click_returncmd", 1, TPM_RETURNCMD);
    pop_run("click_notify", 1, 0);
    pop_run("click_outside", 2, TPM_RETURNCMD);
    pop_run("click_grayed", 3, TPM_RETURNCMD);
    pop_run("cascade_click", 4, TPM_RETURNCMD);
    pop_run("cascade_keys", 5, TPM_RETURNCMD);
    pop_run("cascade_hover", 6, TPM_RETURNCMD);
    pop_run("cascade_left", 7, TPM_RETURNCMD);
    pop_run("mnemonic", 8, TPM_RETURNCMD);
    pop_run("nonotify", 1, TPM_RETURNCMD | TPM_NONOTIFY);
    pop_run("nonotify_escape", 0, TPM_RETURNCMD | TPM_NONOTIFY);
    /* 不是菜单的句柄 */
    SetLastError(0xdead);
    ok = TrackPopupMenuEx((HMENU)(UINT_PTR)0x1234, TPM_RETURNCMD, 10, 10, pop_top, NULL);
    printf("Window/popup_bad_menu\tret=%d err=%lu\n", ok, GetLastError());

    /* 外壳窗口：有没有、是什么类；再登记一个（已经有了的时候答什么） */
    shell = GetShellWindow();
    name[0] = 0;
    if (shell) GetClassNameA(shell, name, sizeof name);
    printf("Window/shell_window\thave=%d class=%s\n", shell != NULL, shell ? name : "none");
    {
        HMODULE user = GetModuleHandleW(L"user32.dll");
        BOOL(WINAPI * set_shell)(HWND) = user ? (void *)GetProcAddress(user, "SetShellWindow") : NULL;
        SetLastError(0xdead);
        ok = set_shell ? set_shell(pop_top) : -1;
        printf("Window/shell_window_set\tret=%d err=%lu now_mine=%d\n", ok, GetLastError(), GetShellWindow() == pop_top);
    }

    /* 工作区：改小 40 再问，再改回去 */
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &old, 0);
    set = old;
    set.bottom -= 40;
    SetLastError(0xdead);
    ok = SystemParametersInfoW(SPI_SETWORKAREA, 0, &set, 0);
    printf("Window/workarea_set\tret=%d err=%lu", ok, ok ? 0 : GetLastError());
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &got, 0);
    printf(" same=%d\n", EqualRect(&got, &set));
    /* 比屏幕还大的：答什么、改成了什么 */
    set.left = -100; set.top = -100; set.right = GetSystemMetrics(SM_CXSCREEN) + 100; set.bottom = GetSystemMetrics(SM_CYSCREEN) + 100;
    SetLastError(0xdead);
    ok = SystemParametersInfoW(SPI_SETWORKAREA, 0, &set, 0);
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &got, 0);
    printf("Window/workarea_set_big\tret=%d err=%lu got_is_screen=%d same_as_set=%d\n", ok, ok ? 0 : GetLastError(),
           got.left == 0 && got.top == 0 && got.right == GetSystemMetrics(SM_CXSCREEN) && got.bottom == GetSystemMetrics(SM_CYSCREEN),
           EqualRect(&got, &set));
    /* 给 NULL：答什么（文档：pvParam 是 NULL 时用主显示器的大小） */
    SetLastError(0xdead);
    ok = SystemParametersInfoW(SPI_SETWORKAREA, 0, NULL, 0);
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &got, 0);
    printf("Window/workarea_set_null\tret=%d err=%lu got_is_screen=%d\n", ok, ok ? 0 : GetLastError(),
           got.left == 0 && got.top == 0 && got.right == GetSystemMetrics(SM_CXSCREEN) && got.bottom == GetSystemMetrics(SM_CYSCREEN));
    SystemParametersInfoW(SPI_SETWORKAREA, 0, &old, 0);

    DestroyWindow(pop_top);
    pop_pump(50);
}
