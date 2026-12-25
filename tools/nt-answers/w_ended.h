/* SPDX-License-Identifier: MIT
 * 菜单开着时主人没了、有人叫关（文档「TrackPopupMenuEx」「EndMenu」「DestroyWindow」）：主人窗口在 WM_TIMER、WM_INITMENUPOPUP、
 * WM_ENTERMENULOOP、WM_MENUSELECT 里毁掉自己，跟着父窗口没了，菜单栏的窗口没了，TrackPopupMenu 什么时候回来、答什么；EndMenu 以后紧接着再弹一个，
 * 第二个弹不弹、头一个关不关。1.2 秒还没回来的由另一个计时器叫 EndMenu（rescued）。window.c 在 probe_paintlast() 以后调 probe_ended()。 */
static HWND gone_owner, gone_main, gone_parent;
static HMENU gone_menu, gone_sub, gone_other, gone_bar;
static char gone_text[600];
static int gone_when, gone_nested, gone_step;
static DWORD gone_at, gone_flags;

static void gone_log(const char *format, ...)
{
    char one[100];
    va_list args;
    va_start(args, format); vsnprintf(one, sizeof(one), format, args); va_end(args);
    if (strlen(gone_text) + strlen(one) + 2 < sizeof(gone_text)) { strcat(gone_text, " "); strcat(gone_text, one); }
}

/* 毁掉主人（或者它的父窗口）；gone_nested 是叫关以后马上再弹一个 */
static void gone_act(HWND w)
{
    int kind = gone_nested, answer;
    gone_when = 0; gone_at = GetTickCount();
    if (kind == 5) { gone_nested = 0; gone_log("hidden:%d", ShowWindow(w, SW_HIDE)); return; }
    if (!kind) { gone_log("gone:%d", DestroyWindow(gone_parent ? gone_parent : gone_owner)); return; }
    gone_nested = 0;
    if (kind == 2) SendMessageW(w, WM_CANCELMODE, 0, 0);
    else if (kind != 4) gone_log("end:%d", EndMenu());
    if (kind == 3) { SendMessageW(w, WM_SYSCOMMAND, SC_KEYMENU, 'f'); gone_log("bar_back"); return; }
    gone_log("("); SetLastError(0xdead); answer = TrackPopupMenu(gone_other, TPM_RETURNCMD, 300, 260, 0, w, NULL); gone_log(") again=%d,%lu", answer, GetLastError());
}

static LRESULT CALLBACK gone_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    const char *who = w == gone_owner ? "A" : w == gone_main ? "M" : "Q", *what = m == WM_ENTERMENULOOP ? "enter" : m == WM_EXITMENULOOP ? "exit" : m == WM_INITMENU ? "init" : m == WM_INITMENUPOPUP ? "popup" :
        m == WM_UNINITMENUPOPUP ? "unpopup" : m == WM_MENUSELECT ? "sel" : m == WM_CANCELMODE ? "cancel" : m == WM_DESTROY ? "destroy" : m == WM_COMMAND ? "cmd" : m == 0x0090 ? "0090" : NULL;
    if (m == WM_WINDOWPOSCHANGING && ((WINDOWPOS *)lp)->flags & SWP_HIDEWINDOW) what = "hide";
    if (what) gone_log("%s%s", who, what);
    if (what && gone_when && gone_when == (int)m) gone_act(w);
    return DefWindowProcW(w, m, wp, lp);
}

static void CALLBACK gone_tick(HWND w, UINT m, UINT_PTR id, DWORD t)
{
    (void)m; (void)t;
    if (id == 6) { if (!gone_step++) gone_log("rescued"); EndMenu(); return; }
    if (gone_when == WM_TIMER && gone_step-- == 0) { KillTimer(w, id); gone_step = 0; gone_act(gone_owner); }
}

static HWND gone_make(HWND parent, DWORD style, HMENU bar)
{
    return CreateWindowW(L"KeainieEnded", L"", style | WS_VISIBLE, 60, 60, 220, 160, parent, bar, GetModuleHandleW(NULL), NULL);
}

/* when：哪条消息里动手；how：0 弹菜单，1 带 TPM_RETURNCMD，2 开着子菜单，3 主人是子窗口、毁的是它的父窗口，4 菜单栏的，6 菜单的主人归另一个窗口拥有、
 * 毁的是那一个；nested：0 毁，1 到 4 叫关以后再弹一个，5 藏起来 */
static void gone_run(const char *name, int when, int how, int nested)
{
    int answer = -1;
    DWORD error, took;
    HWND left = NULL;
    MSG m;
    gone_main = gone_make(NULL, WS_POPUP, NULL); gone_parent = how == 3 || how == 6 ? gone_make(NULL, WS_POPUP, NULL) : NULL;
    gone_owner = how == 3 ? gone_make(gone_parent, WS_CHILD, NULL) : gone_make(how == 6 ? gone_parent : NULL, WS_OVERLAPPEDWINDOW, how == 4 || nested == 3 ? gone_bar : NULL);
    SetForegroundWindow(how == 3 ? gone_parent : gone_owner); SetCursorPos(5, 5); bar_pump(60);
    gone_text[0] = 0; gone_when = when; gone_nested = nested; gone_step = 1; gone_at = GetTickCount(); gone_flags = how == 1 ? TPM_RETURNCMD : 0;
    SetTimer(gone_main, 5, 80, gone_tick); SetTimer(gone_main, 6, 1200, gone_tick);
    if (how == 2) { PostMessageW(gone_owner, WM_KEYDOWN, VK_DOWN, 1); PostMessageW(gone_owner, WM_KEYDOWN, VK_RIGHT, 1); }
    SetLastError(0xdead);
    if (how == 4) SendMessageW(gone_owner, WM_SYSCOMMAND, SC_KEYMENU, 'f');
    else answer = TrackPopupMenu(gone_menu, gone_flags, 300, 200, 0, gone_owner, NULL);
    error = GetLastError(); took = GetTickCount() - gone_at;
    KillTimer(gone_main, 5); KillTimer(gone_main, 6); gone_when = 0;
    gone_log("| ret=%d", answer); if (how != 4) gone_log("err=%lu", error);
    gone_log("%s", took < 600 ? "soon" : "late");
    while ((left = FindWindowExW(NULL, left, L"#32768", NULL)) != NULL) if (IsWindowVisible(left)) gone_log("menu_left");
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    printf("Window/ended_%s\t%s\n", name, gone_text);
    if (IsWindow(gone_owner)) DestroyWindow(gone_owner);
    if (gone_parent && IsWindow(gone_parent)) DestroyWindow(gone_parent);
    DestroyWindow(gone_main); gone_owner = gone_main = gone_parent = NULL; bar_pump(30);
}

/* 主人是别的线程的窗口 */
static HANDLE gone_up;
static DWORD WINAPI gone_far(void *p)
{
    MSG m;
    (void)p; gone_main = gone_make(NULL, WS_POPUP, NULL); SetEvent(gone_up);
    while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
    DestroyWindow(gone_main);
    return 0;
}
static void gone_other_thread(void)
{
    DWORD id, error;
    int answer;
    HANDLE t;
    gone_up = CreateEventW(NULL, FALSE, FALSE, NULL); t = CreateThread(NULL, 0, gone_far, NULL, 0, &id); WaitForSingleObject(gone_up, 5000);
    gone_owner = gone_make(NULL, WS_POPUP, NULL); bar_pump(50); gone_text[0] = 0; gone_step = 0; SetTimer(gone_owner, 6, 300, gone_tick);
    SetLastError(0xdead); answer = TrackPopupMenu(gone_menu, 0, 300, 200, 0, gone_main, NULL); error = GetLastError(); KillTimer(gone_owner, 6);
    printf("Window/ended_other_thread\t%s | ret=%d err=%lu\n", gone_text, answer, error);
    DestroyWindow(gone_owner); PostThreadMessageW(id, WM_QUIT, 0, 0); WaitForSingleObject(t, 5000); CloseHandle(t); CloseHandle(gone_up); gone_owner = gone_main = NULL; bar_pump(30);
}

static void probe_ended(void)
{
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = gone_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieEnded"; wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassW(&wc);
    gone_sub = CreatePopupMenu(); AppendMenuW(gone_sub, MF_STRING, 7, L"&In"); gone_menu = CreatePopupMenu(); AppendMenuW(gone_menu, MF_POPUP, (UINT_PTR)gone_sub, L"&Sub"); AppendMenuW(gone_menu, MF_STRING, 5, L"&One");
    gone_other = CreatePopupMenu(); AppendMenuW(gone_other, MF_STRING, 6, L"&Two");
#define GONE_BAR() (gone_bar = CreateMenu(), AppendMenuW(gone_bar, MF_POPUP, (UINT_PTR)CreatePopupMenu(), L"&File"), AppendMenuW(GetSubMenu(gone_bar, 0), MF_STRING, 8, L"&Open"))
    gone_run("timer", WM_TIMER, 0, 0); gone_run("timer_cmd", WM_TIMER, 1, 0); gone_run("sub", WM_TIMER, 2, 0); gone_run("child", WM_TIMER, 3, 0);
    GONE_BAR(); gone_run("bar", WM_TIMER, 4, 0);
    gone_run("owned", WM_TIMER, 6, 0); gone_run("hide", WM_TIMER, 0, 5);
    gone_run("in_enter", WM_ENTERMENULOOP, 0, 0); gone_run("in_init", WM_INITMENU, 0, 0); gone_run("in_popup", WM_INITMENUPOPUP, 0, 0); gone_run("in_select", WM_MENUSELECT, 2, 0);
    gone_run("again", WM_TIMER, 1, 1); gone_run("again_cancel", WM_TIMER, 1, 2); gone_run("again_plain", WM_TIMER, 1, 4); gone_run("again_select", WM_MENUSELECT, 2, 1);
    GONE_BAR(); gone_run("again_bar", WM_TIMER, 1, 3); gone_other_thread();
    DestroyMenu(gone_menu); DestroyMenu(gone_other);
}
