/* SPDX-License-Identifier: MIT
 * 系统自己转着循环、盯着鼠标、等着别人给的时候，程序插一手（文档「WM_VSCROLL」「WM_CANCELMODE」「ReleaseCapture」「EnableWindow」
 * 「ShowWindow」「TrackMouseEvent」「WM_NCHITTEST」「SetTimer」「WM_TIMER」「WM_RENDERFORMAT」「WM_RENDERALLFORMATS」）：
 * - wh_bar_*：按住滚动条，程序在头一条（名字带 2 的在拖起来以后）WM_VSCROLL 里禁用、藏起、毁掉窗口，放开鼠标，弹出错框；
 * - wh_grab_*：抓着鼠标的窗口藏起来、没了；
 * - wh_hover_*：自己画标题栏的窗口（WM_NCHITTEST 答 HTCAPTION）盯鼠标；
 * - wh_drag_timers：拖着窗口的时候计时器照样走；
 * - wh_clip_*：说好要了才给的剪贴板，主人是子窗口、主人很慢、主人在忙。
 * 按键、挪光标由另一条线程发（SendInput），窗口置顶。window.c 在 main 前包含这个文件，probe_under() 以后调 probe_while()；
 * 剪贴板的读者是另一个进程（--while-child）。单独拿去问真 Windows 时带上 -DWHILE_ALONE，它自己有 main。 */

static CRITICAL_SECTION wh_lock;
static char wh_log[2000];
static HWND wh_top, wh_child, wh_far;
static int wh_on, wh_count, wh_clicks;
static const char *wh_how;

static void wh_say(const char *format, ...)
{
    size_t at;
    va_list args;
    EnterCriticalSection(&wh_lock);
    at = strlen(wh_log);
    va_start(args, format);
    if (wh_on && at + 80 < sizeof wh_log) vsnprintf(wh_log + at, sizeof wh_log - at, format, args);
    va_end(args);
    LeaveCriticalSection(&wh_lock);
}

static void wh_pump(DWORD ms)
{
    DWORD end = GetTickCount() + ms;
    MSG m;
    while ((int)(end - GetTickCount()) > 0) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
}

static void wh_begin(void) { wh_log[0] = 0; wh_on = 1; }
static void wh_end(const char *name) { wh_on = 0; printf("Window/wh_%s\t%s\n", name, wh_log[0] ? wh_log + 1 : "-"); }

static void wh_mouse(DWORD flags)
{
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_MOUSE;
    in.mi.dwFlags = flags;
    SendInput(1, &in, sizeof in);
}

static void wh_return(void)
{
    INPUT in[2];
    memset(in, 0, sizeof in);
    in[0].type = in[1].type = INPUT_KEYBOARD;
    in[0].ki.wVk = in[1].ki.wVk = VK_RETURN;
    in[1].ki.dwFlags = KEYEVENTF_KEYUP;
    SendInput(2, in, sizeof in[0]);
}

static ATOM wh_class(const WCHAR *name, WNDPROC proc)
{
    WNDCLASSEXW wc;
    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = name;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    return RegisterClassExW(&wc);
}

static HWND wh_make(const WCHAR *class, DWORD ex, DWORD style, int x, int y, int cx, int cy, HWND parent)
{
    return CreateWindowExW(ex, class, L"while", style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
}

/* 按住滚动条。v5:12c 是 WM_VSCROLL、SB_ 号、位置、那一刻自己抓着鼠标 */
static const char *wh_mine(void) { return wh_top && GetCapture() == wh_top ? "c" : ""; }

static LRESULT CALLBACK wh_bar_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    LRESULT r;
    if (w == wh_far && m == WM_LBUTTONDOWN) { wh_clicks++; return 0; }
    if (w == wh_top) switch (m) {
    case WM_LBUTTONDOWN: case WM_LBUTTONUP: case WM_NCLBUTTONUP: wh_say(" %04x", m); return 0;
    case WM_CANCELMODE: wh_say(" cancel%s", wh_mine()); break;
    case WM_CAPTURECHANGED: wh_say(" changed(%s)%s", (HWND)lp == wh_top ? "self" : lp ? "?" : "0", wh_mine()); break;
    case WM_DESTROY: wh_say(" destroy"); break;
    case WM_NCLBUTTONDOWN:
        r = DefWindowProcW(w, m, wp, lp);
        wh_say(" back%s", wh_mine());
        return r;
    case WM_VSCROLL:
        wh_say(" v%d:%d%s", LOWORD(wp), HIWORD(wp), wh_mine());
        if ((LOWORD(wp) == SB_THUMBTRACK || LOWORD(wp) == SB_LINEDOWN) && wh_count++ == (strchr(wh_how, '2') != NULL)) {
            if (strstr(wh_how, "box")) MessageBoxW(w, L"no", L"while", MB_OK);
            if (strstr(wh_how, "disable")) EnableWindow(w, FALSE);
            if (strstr(wh_how, "hide")) ShowWindow(w, SW_HIDE);
            if (strstr(wh_how, "release")) ReleaseCapture();
            if (strstr(wh_how, "destroy")) DestroyWindow(w);
            wh_say(" did%s", wh_mine());
        }
        return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static DWORD wh_thread;
static volatile LONG wh_done;

/* 另一条线程看那边抓着鼠标的是谁 */
static const char *wh_held(void)
{
    GUITHREADINFO g;
    memset(&g, 0, sizeof g);
    g.cbSize = sizeof g;
    GetGUIThreadInfo(wh_thread, &g);
    return !g.hwndCapture ? "none" : g.hwndCapture == wh_top ? "main" : "other";
}

static DWORD CALLBACK wh_hand(void *p)
{
    int line = strstr(wh_how, "line") != NULL, k;
    (void)p;
    Sleep(150);
    SetCursorPos(392, line ? 392 : 128); Sleep(60);
    wh_mouse(MOUSEEVENTF_LEFTDOWN); Sleep(200);
    wh_say(" |%s", wh_held());
    if (!line) {
        SetCursorPos(392, 160); Sleep(80);
        SetCursorPos(392, 190); Sleep(80);
        wh_say(" |%s", wh_held());
    }
    if (strstr(wh_how, "held")) {
        wh_return(); Sleep(250);
        SetCursorPos(392, 220); Sleep(80);
        wh_say(" |%s", wh_held());
    }
    wh_mouse(MOUSEEVENTF_LEFTUP); Sleep(120);
    wh_say(" |up,%s", wh_held());
    if (strstr(wh_how, "box") && !strstr(wh_how, "held")) { wh_return(); Sleep(250); wh_say(" |closed,%s", wh_held()); }
    SetCursorPos(392, 240); Sleep(80);
    for (k = 0; k < 2; k++) { SetCursorPos(600, 150); Sleep(50); wh_mouse(MOUSEEVENTF_LEFTDOWN); Sleep(30); wh_mouse(MOUSEEVENTF_LEFTUP); Sleep(80); }
    wh_say(" |%s far=%d", wh_held(), wh_clicks);
    if (wh_held()[0] == 'm') { /* 卡在循环里出不来的：放它出来，别耽误后面的题 */
        EnableWindow(wh_top, TRUE);
        SetCursorPos(200, 200); Sleep(50); wh_mouse(MOUSEEVENTF_LEFTDOWN); Sleep(50); wh_mouse(MOUSEEVENTF_LEFTUP);
    }
    InterlockedExchange(&wh_done, 1);
    return 0;
}

static void wh_bar(const char *how)
{
    SCROLLINFO info = {sizeof info, SIF_ALL, 0, 100, 10, 0, 0};
    char name[40];
    DWORD start = GetTickCount();
    HANDLE hand;
    wh_how = how, wh_count = wh_clicks = 0, wh_done = 0, wh_thread = GetCurrentThreadId();
    SetCursorPos(20, 500);
    wh_far = wh_make(L"KeainieWhileBar", WS_EX_TOPMOST | WS_EX_NOACTIVATE, WS_POPUP | WS_VISIBLE, 500, 100, 200, 100, NULL);
    wh_top = wh_make(L"KeainieWhileBar", WS_EX_TOPMOST, WS_POPUP | WS_VSCROLL | WS_VISIBLE, 100, 100, 300, 300, NULL);
    SetScrollInfo(wh_top, SB_VERT, &info, TRUE);
    SetForegroundWindow(wh_top);
    wh_pump(80);
    wh_begin();
    hand = CreateThread(NULL, 0, wh_hand, NULL, 0, NULL);
    while (!wh_done && GetTickCount() - start < 15000) wh_pump(20);
    WaitForSingleObject(hand, 5000);
    CloseHandle(hand);
    snprintf(name, sizeof name, "bar_%s", how);
    wh_end(name);
    DestroyWindow(wh_top);
    DestroyWindow(wh_far);
    wh_top = wh_far = NULL;
    wh_pump(30);
}

/* 抓着鼠标的窗口（t 顶层，c 它的子窗口）藏起来、没了。小写的 c 结尾是那一刻它还抓着 */
static LRESULT CALLBACK wh_grab_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    const char *who = w == wh_top ? "t" : "c", *what = NULL;
    switch (m) {
    case WM_CANCELMODE: what = "cancel"; break;
    case WM_CAPTURECHANGED: what = "changed"; break;
    case WM_WINDOWPOSCHANGING: what = "changing"; break;
    case WM_WINDOWPOSCHANGED: what = "pos"; break;
    case WM_DESTROY: what = "destroy"; break;
    case WM_NCDESTROY: what = "gone"; break;
    }
    if (what) wh_say(" %s:%s(%s)", who, what, GetCapture() == wh_top ? "t" : GetCapture() ? "c" : "");
    return DefWindowProcW(w, m, wp, lp);
}

static void wh_grab(const char *name, int child, int what)
{
    const UINT keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    HWND held;
    char full[40];
    wh_top = wh_make(L"KeainieWhileGrab", WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 300, 300, NULL);
    wh_child = wh_make(L"KeainieWhileGrab", 0, WS_CHILD | WS_VISIBLE, 10, 10, 100, 100, wh_top);
    held = child ? wh_child : wh_top;
    SetCapture(held);
    wh_begin();
    switch (what) {
    case 0: ShowWindow(wh_top, SW_HIDE); break;
    case 1: SetWindowPos(wh_top, NULL, 0, 0, 0, 0, keep | SWP_HIDEWINDOW); break;
    case 2: ShowWindow(wh_child, SW_HIDE); break;
    case 3: DestroyWindow(wh_top); break;
    case 4: DestroyWindow(wh_child); break;
    case 5: ShowWindow(wh_top, SW_MINIMIZE); break;
    case 6: EnableWindow(wh_top, FALSE); break;
    }
    wh_say(" |%s", GetCapture() == wh_top ? "t" : GetCapture() ? "c" : "none");
    snprintf(full, sizeof full, "grab_%s", name);
    wh_end(full);
    ReleaseCapture();
    DestroyWindow(wh_top);
    wh_top = wh_child = NULL;
}

/* 自己画标题栏的窗口：上面 30 点答 HTCAPTION */
static int wh_outside;

static LRESULT CALLBACK wh_hover_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_NCHITTEST) return (short)HIWORD(lp) < 80 ? HTCAPTION : HTCLIENT;
    if (m == WM_NCMOUSEMOVE || m == WM_MOUSEMOVE) {
        int nc = m == WM_NCMOUSEMOVE;
        wh_say(nc ? " nc" : " move");
        if (!nc || wh_outside) {
            TRACKMOUSEEVENT q = {sizeof q, TME_QUERY, 0, 0}, t = {sizeof t, nc ? TME_LEAVE | TME_HOVER | TME_NONCLIENT : TME_LEAVE, w, 100};
            TrackMouseEvent(&q);
            wh_say(",%lx", (unsigned long)q.dwFlags);
            TrackMouseEvent(&t);
            memset(&q, 0, sizeof q);
            q.cbSize = sizeof q, q.dwFlags = TME_QUERY;
            TrackMouseEvent(&q);
            wh_say(",%lx", (unsigned long)q.dwFlags);
        }
    }
    if (m == WM_NCMOUSELEAVE) wh_say(" nc_leave");
    if (m == WM_MOUSELEAVE) wh_say(" leave");
    if (m == WM_NCMOUSEHOVER) wh_say(" nc_hover(%d)", (int)wp);
    if (m == WM_MOUSEHOVER) wh_say(" hover");
    return DefWindowProcW(w, m, wp, lp);
}

static void wh_hover(const char *name, int outside)
{
    int i;
    wh_outside = outside;
    SetCursorPos(900, 500);
    wh_pump(50);
    wh_top = wh_make(L"KeainieWhileHover", WS_EX_TOPMOST, WS_POPUP | WS_VISIBLE, 50, 50, 300, 200, NULL);
    wh_pump(200);
    wh_begin();
    SetCursorPos(100, 150); wh_pump(60);
    SetCursorPos(102, 150); wh_pump(60);
    wh_say(" /caption");
    for (i = 0; i < 3; i++) { SetCursorPos(100 + i * 5, 60); wh_pump(60); }
    wh_say(" /rest"); wh_pump(300);
    wh_say(" /client"); SetCursorPos(100, 150); wh_pump(80);
    wh_say(" /caption"); SetCursorPos(100, 60); wh_pump(80);
    wh_say(" /away"); SetCursorPos(900, 500); wh_pump(200);
    wh_end(name);
    DestroyWindow(wh_top);
    wh_top = NULL;
}

/* 拖着窗口时的计时器：带回调的、没有窗口的、普通的 */
static int wh_ticks[4];
static void CALLBACK wh_tick(HWND w, UINT m, UINT_PTR id, DWORD t) { (void)m; (void)id; (void)t; wh_ticks[w ? 0 : 1]++; }

static LRESULT CALLBACK wh_drag_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_TIMER) wh_ticks[lp ? 3 : 2]++;
    if (m == WM_LBUTTONDOWN) {
        memset(wh_ticks, 0, sizeof wh_ticks);
        ReleaseCapture();
        SendMessageW(w, WM_NCLBUTTONDOWN, HTCAPTION, (LPARAM)GetMessagePos());
        printf("Window/wh_drag_timers\tcallback=%d no_window=%d plain=%d callback_to_procedure=%d\n", wh_ticks[0] > 3, wh_ticks[1] > 3,
               wh_ticks[2] > 3, wh_ticks[3]);
        return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static DWORD CALLBACK wh_drag_hand(void *p)
{
    int k;
    (void)p;
    Sleep(150);
    SetCursorPos(150, 150); Sleep(60);
    wh_mouse(MOUSEEVENTF_LEFTDOWN);
    for (k = 0; k < 8; k++) { Sleep(60); wh_mouse(MOUSEEVENTF_MOVE); SetCursorPos(150 + k, 150 + k); }
    wh_mouse(MOUSEEVENTF_LEFTUP);
    return 0;
}

/* 剪贴板 */
static int wh_slow, wh_asked;

static HGLOBAL wh_text(const char *text)
{
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, strlen(text) + 1);
    strcpy(GlobalLock(h), text);
    GlobalUnlock(h);
    return h;
}

static LRESULT CALLBACK wh_clip_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    const char *who = w == wh_top ? "top" : w == wh_child ? "child" : "grand";
    switch (m) {
    case WM_RENDERFORMAT:
        wh_asked++;
        Sleep(wh_slow);
        wh_say(" given=%d", SetClipboardData((UINT)wp, wh_text("kept")) != NULL);
        return 0;
    case WM_RENDERALLFORMATS:
        wh_say(" %s:all(visible=%d)", who, IsWindowVisible(wh_top));
        if (OpenClipboard(w)) { SetClipboardData(CF_TEXT, wh_text("kept")); CloseClipboard(); }
        return 0;
    case WM_DESTROY: wh_say(" %s:destroy(owner=%d)", who, GetClipboardOwner() != NULL); break;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void wh_owe(HWND w)
{
    int i;
    for (i = 0; i < 100 && !OpenClipboard(w); i++) Sleep(10);
    EmptyClipboard();
    SetClipboardData(CF_TEXT, NULL);
    CloseClipboard();
    wh_asked = 0;
}

/* 读一回：答等了几个半秒，字写进 text */
static DWORD wh_read(char *text)
{
    DWORD start;
    HANDLE h;
    int i;
    for (i = 0; i < 200 && !OpenClipboard(NULL); i++) Sleep(10);
    start = GetTickCount();
    h = GetClipboardData(CF_TEXT);
    strcpy(text, h ? "text" : "none");
    if (h && strcmp(GlobalLock(h), "kept")) strcpy(text, "?");
    start = GetTickCount() - start;
    CloseClipboard();
    return start / 500;
}

static void wh_clip_gone(const char *name, int which)
{
    char text[8], full[40];
    HWND grand;
    wh_top = wh_make(L"KeainieWhileClip", 0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 300, 200, NULL);
    wh_child = wh_make(L"KeainieWhileClip", 0, WS_CHILD | WS_VISIBLE, 0, 0, 100, 100, wh_top);
    grand = wh_make(L"KeainieWhileClip", 0, WS_CHILD | WS_VISIBLE, 0, 0, 50, 50, wh_child);
    wh_owe(which == 0 ? wh_top : which == 1 ? wh_child : grand);
    wh_begin();
    DestroyWindow(wh_top);
    wh_say(" owner=%d n=%d", GetClipboardOwner() != NULL, CountClipboardFormats());
    wh_read(text);
    wh_say(" %s", text);
    snprintf(full, sizeof full, "clip_%s", name);
    wh_end(full);
    wh_top = wh_child = NULL;
}

/* 读的人，另一个进程：n 次为止，读到就走。退出码：头一次等了几个半秒 + 100 * 第几次读到的 */
static int while_child(void)
{
    char text[8];
    DWORD first = 0, took;
    int i;
    for (i = 1; i <= 20; i++) {
        took = wh_read(text);
        if (i == 1) first = took;
        if (!strcmp(text, "text")) ExitProcess(first + 100 * i);
        Sleep(400);
    }
    ExitProcess(9999);
}

static DWORD CALLBACK wh_reader(void *p) { char text[8]; DWORD took = wh_read(text); (void)p; return took + (strcmp(text, "text") ? 0 : 100); }

static HANDLE wh_start(void)
{
    WCHAR self[MAX_PATH], line[MAX_PATH + 32];
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wsprintfW(line, L"\"%s\" --while-child", self);
    if (!CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return NULL;
    CloseHandle(pi.hThread);
    return pi.hProcess;
}

static DWORD wh_wait(HANDLE what, int process)
{
    DWORD code = 0, start = GetTickCount();
    while (WaitForSingleObject(what, 0) != WAIT_OBJECT_0 && GetTickCount() - start < 30000) wh_pump(20);
    if (process) GetExitCodeProcess(what, &code); else GetExitCodeThread(what, &code);
    CloseHandle(what);
    return code;
}

static void probe_while(void)
{
    static const char *const bars[] = {"plain", "disable", "release", "hide", "destroy", "box", "held_box", "disable2", "release2", "box2",
                                       "line_disable", "line_release", "line_destroy"};
    HANDLE who;
    DWORD code;
    POINT was;
    size_t i;

    InitializeCriticalSection(&wh_lock);
    GetCursorPos(&was);
    wh_class(L"KeainieWhileBar", wh_bar_proc);
    wh_class(L"KeainieWhileGrab", wh_grab_proc);
    wh_class(L"KeainieWhileHover", wh_hover_proc);
    wh_class(L"KeainieWhileDrag", wh_drag_proc);
    wh_class(L"KeainieWhileClip", wh_clip_proc);

    wh_grab("hide", 0, 0);
    wh_grab("hide_child_holds", 1, 0);
    wh_grab("pos_hide", 0, 1);
    wh_grab("child_hide", 1, 2);
    wh_grab("child_hide_top_holds", 0, 2);
    wh_grab("destroy", 0, 3);
    wh_grab("destroy_child_holds", 1, 3);
    wh_grab("child_destroy", 1, 4);
    wh_grab("child_destroy_top_holds", 0, 4);
    wh_grab("minimize", 0, 5);
    wh_grab("disable_child_holds", 1, 6);

    for (i = 0; i < sizeof bars / sizeof *bars; i++) wh_bar(bars[i]);

    wh_hover("hover_client", 0);
    wh_hover("hover_both", 1);

    wh_top = wh_make(L"KeainieWhileDrag", WS_EX_TOPMOST, WS_POPUP | WS_VISIBLE, 50, 50, 300, 200, NULL);
    SetTimer(wh_top, 1, 20, wh_tick);
    SetTimer(wh_top, 2, 20, NULL);
    i = SetTimer(NULL, 0, 20, wh_tick);
    who = CreateThread(NULL, 0, wh_drag_hand, NULL, 0, NULL);
    wh_wait(who, 0);
    wh_pump(50);
    KillTimer(NULL, i);
    DestroyWindow(wh_top);

    wh_clip_gone("top_gone", 0);
    wh_clip_gone("child_gone", 1);
    wh_clip_gone("grand_gone", 2);

    /* 主人做一份要 3.5 秒，读的是别的程序；做一份要 5.5 秒，读的是自己别的线程 */
    wh_top = wh_make(L"KeainieWhileClip", 0, WS_POPUP, 0, 0, 10, 10, NULL);
    wh_owe(wh_top);
    wh_slow = 3500;
    wh_begin();
    code = wh_wait(wh_start(), 1);
    wh_say(" waited=%lu read=%lu asked=%d", code % 100, code / 100, wh_asked);
    wh_end("clip_slow");
    wh_owe(wh_top);
    wh_slow = 5500;
    wh_begin();
    code = wh_wait(CreateThread(NULL, 0, wh_reader, NULL, 0, NULL), 0);
    wh_say(" waited=%lu read=%lu asked=%d", code % 100, code / 100, wh_asked);
    wh_end("clip_slow_thread");
    /* 主人先忙 4 秒不收消息：读的人后来读得到，主人只收到一次。中间有没有白读几次不比（我们不让 Mac 的程序等满 30 秒） */
    wh_owe(wh_top);
    wh_slow = 0;
    wh_begin();
    who = wh_start();
    Sleep(4000);
    code = wh_wait(who, 1);
    wh_say(" read=%d asked=%d", code != 9999 && code >= 100, wh_asked);
    wh_end("clip_busy");
    DestroyWindow(wh_top);
    wh_top = NULL;

    SetCursorPos(was.x, was.y);
    DeleteCriticalSection(&wh_lock);
    UnregisterClassW(L"KeainieWhileBar", NULL);
    UnregisterClassW(L"KeainieWhileGrab", NULL);
    UnregisterClassW(L"KeainieWhileHover", NULL);
    UnregisterClassW(L"KeainieWhileDrag", NULL);
    UnregisterClassW(L"KeainieWhileClip", NULL);
}

#ifdef WHILE_ALONE
int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (wcsstr(GetCommandLineW(), L"--while-child")) return while_child();
    probe_while();
    printf("END\tok\n");
    return 0;
}
#endif
