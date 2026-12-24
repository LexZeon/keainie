/* SPDX-License-Identifier: MIT
 * 有主人的顶层窗口（弹窗、对话框）和主人谁在上面（文档「Window Features」的 Owned Windows：被拥有的一直在主人上面；「SetWindowPos」：
 * 主人置顶、挪到底，拥有的跟着）：激活主人、SetWindowPos 以后各窗口的次序、收到的 WM_WINDOWPOSCHANGING / CHANGED。
 * 不是自己的窗口打成 ?（真 Windows 上 HWND_TOP 换成的最下面那个置顶窗口）。
 * window.c 在 main 前包含这个文件，probe_notify() 以后调 probe_order()。 */

static HWND od_w[5];
static const char od_n[] = "tpqux";
static char od_log[2500];
static int od_on;

static char od_name(HWND w)
{
    int i;
    for (i = 0; i < 5; i++) if (od_w[i] == w) return od_n[i];
    return w == NULL ? '0' : w == HWND_TOPMOST ? 'T' : w == HWND_NOTOPMOST ? 'N' : w == HWND_BOTTOM ? 'B' : '?';
}

static LRESULT CALLBACK od_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (od_on && (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED)) {
        const WINDOWPOS *p = (const WINDOWPOS *)lp;
        size_t at = strlen(od_log);
        if (at < sizeof od_log - 40) snprintf(od_log + at, 40, " %c:%02x(%c,%04x)", od_name(w), m, od_name(p->hwndInsertAfter), p->flags);
    }
    if (od_on && (m == WM_ACTIVATE || m == WM_SHOWWINDOW)) {
        size_t at = strlen(od_log);
        if (at < sizeof od_log - 40) snprintf(od_log + at, 40, " %c:%02x(%d)", od_name(w), m, (int)LOWORD(wp));
    }
    return DefWindowProcW(w, m, wp, lp);
}

/* 从上到下是哪几个（只列自己的），置顶的后面加 ^ */
static void od_show(const char *name)
{
    HWND w = GetTopWindow(NULL);
    od_on = 0;
    printf("Window/od_%s\torder=", name);
    for (; w != NULL; w = GetWindow(w, GW_HWNDNEXT)) {
        if (od_name(w) == '?') continue;
        printf("%c%s%s", od_name(w), GetWindowLongW(w, GWL_EXSTYLE) & WS_EX_TOPMOST ? "^" : "", IsWindowVisible(w) ? "" : "-");
    }
    printf(" active=%c%s\n", od_name(GetActiveWindow()), od_log);
    od_log[0] = 0;
    od_on = 1;
}

static DWORD WINAPI od_thread(LPVOID none)
{
    WNDCLASSW wc = {0};
    int i, a, b;
    /* 每条线程的默认输入法窗口也是有主人的，会夹在中间：这条线程不要它（文档「ImmDisableIME」） */
    BOOL(WINAPI *off)(DWORD) = (BOOL(WINAPI *)(DWORD))(void *)GetProcAddress(LoadLibraryW(L"imm32.dll"), "ImmDisableIME");
    (void)none;
    if (off) off(0);
    wc.lpfnWndProc = od_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieOrder";
    RegisterClassW(&wc);
    /* t 是主人，p、q 是它的（q 是 p 的），u 是别的，x 是 t 的、藏着 */
    od_w[0] = CreateWindowExW(0, L"KeainieOrder", L"", WS_POPUP | WS_VISIBLE, 10, 10, 200, 100, NULL, NULL, wc.hInstance, NULL);
    od_w[1] = CreateWindowExW(0, L"KeainieOrder", L"", WS_POPUP | WS_VISIBLE, 20, 20, 100, 100, od_w[0], NULL, wc.hInstance, NULL);
    od_w[2] = CreateWindowExW(0, L"KeainieOrder", L"", WS_POPUP | WS_VISIBLE, 30, 30, 100, 100, od_w[1], NULL, wc.hInstance, NULL);
    od_w[4] = CreateWindowExW(0, L"KeainieOrder", L"", WS_POPUP, 30, 30, 100, 100, od_w[0], NULL, wc.hInstance, NULL);
    od_w[3] = CreateWindowExW(0, L"KeainieOrder", L"", WS_POPUP | WS_VISIBLE, 40, 40, 100, 100, NULL, NULL, wc.hInstance, NULL);
    SetForegroundWindow(od_w[3]);
    od_log[0] = 0;
    od_show("start");
    SetActiveWindow(od_w[0]);
    od_show("activate_owner");
    SetActiveWindow(od_w[1]);
    od_show("activate_middle");
    SetActiveWindow(od_w[2]);
    od_show("activate_last");
    SetActiveWindow(od_w[0]);
    od_show("activate_owner_again");
    SetWindowPos(od_w[3], HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    od_show("other_top");
    SetWindowPos(od_w[1], HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    od_show("middle_top");
    SetWindowPos(od_w[0], HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    od_show("owner_top");
    SetWindowPos(od_w[0], HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    od_show("owner_top_again");
    SetWindowPos(od_w[2], od_w[3], 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    od_show("last_after_other");
    SetWindowPos(od_w[1], HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    od_show("middle_bottom");
    SetWindowPos(od_w[0], HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    od_show("owner_topmost");
    SetWindowPos(od_w[0], HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    od_show("owner_notopmost");
    SetWindowPos(od_w[1], HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    od_show("middle_topmost");
    SetWindowPos(od_w[1], HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    od_show("middle_notopmost");
    SetWindowPos(od_w[0], HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    od_show("owner_top_noowner");
    SetWindowPos(od_w[0], HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    od_show("owner_bottom");
    SetWindowPos(od_w[1], NULL, 5, 5, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER);
    od_show("middle_moved");
    ShowWindow(od_w[4], SW_SHOW);
    od_show("hidden_shown");
    ShowWindow(od_w[0], SW_HIDE);
    od_show("owner_hidden");
    ShowWindow(od_w[0], SW_SHOW);
    od_show("owner_shown");
    a = BringWindowToTop(od_w[3]);
    b = BringWindowToTop(od_w[0]);
    printf("Window/od_bring_answers\t%d,%d\n", a, b);
    od_show("bring");
    DestroyWindow(od_w[1]);
    od_show("middle_destroyed");
    for (i = 0; i < 5; i++) if (IsWindow(od_w[i])) DestroyWindow(od_w[i]);
    return 0;
}

static void probe_order(void)
{
    HANDLE t = CreateThread(NULL, 0, od_thread, NULL, 0, NULL);
    WaitForSingleObject(t, 20000);
    CloseHandle(t);
}
