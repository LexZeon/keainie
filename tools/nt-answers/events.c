/* SPDX-License-Identifier: MIT
 * 窗口事件的钩子（文档「SetWinEventHook」「UnhookWinEvent」「NotifyWinEvent」「Event Constants」「Object Identifiers」）：
 * 做每件事报哪些事件、谁先谁后，在哪一刻叫到程序的过程，别的线程、别的进程的事件，装、卸的错误码。
 * 每行 Events/<题>\t<答案>；一个事件写成 窗口:事件:对象:孩子（对象 -4 是客户区），事件不是这条线程的后面带 !。
 * 不打的：光标的事件（看机器上的鼠标）、没写进文档的号段。参数是 child 时是子进程。库：-lgdi32 -luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static HWND top, kid, other, far_top;
static char logs[8000];
static int used, hooks_seen, show_order;
static DWORD me;
static HWINEVENTHOOK last_hook;
static DWORD last_time;

#define E(x) (SetLastError(777), (x))
static const char *err(void)
{
    static char t[8][16];
    static int i;
    DWORD e = GetLastError();
    i = (i + 1) & 7;
    sprintf(t[i], "%lu", e);
    return t[i];
}
static const char *who(HWND w) { return !w ? "0" : w == top ? "t" : w == kid ? "k" : w == other ? "o" : w == far_top ? "f" : w == GetDesktopWindow() ? "D" : "?"; }

static void CALLBACK event(HWINEVENTHOOK h, DWORD e, HWND w, LONG obj, LONG child, DWORD tid, DWORD time)
{
    hooks_seen++;
    last_hook = h, last_time = time;
    if (obj == OBJID_CURSOR || (e >= 0x4e00 && e < 0x8000) || e >= 0x7fff0000) return;
    /* 别的程序的窗口的不打 */
    if (w && !strcmp(who(w), "?")) {
        DWORD p = 0;
        WCHAR name[40] = L"";
        GetWindowThreadProcessId(w, &p);
        if (p != GetCurrentProcessId()) return;
        GetClassNameW(w, name, 40);
        if (used < 7800) used += sprintf(logs + used, " [%ls]:%lx:%ld:%ld%s", name, e, obj, child, tid == me ? "" : "!");
        return;
    }
    if (used < 7800) used += sprintf(logs + used, " %s:%lx:%ld:%ld%s", who(w), e, obj, child, tid == me ? "" : "!");
}
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m >= WM_KEYFIRST && m <= WM_KEYLAST) return 0;
    if (m == WM_USER + 5) { used += sprintf(logs + used, " <sent>"); return 5; }
    if (m == WM_USER + 6) { used += sprintf(logs + used, " <posted>"); return 6; }
    if (m == WM_USER + 7) { SetWindowTextW(w, a ? L"far" : L"near"); return 7; }
    return DefWindowProcW(w, m, a, b);
}
static void pump(void)
{
    MSG m;
    int i;
    for (i = 0; i < 4; i++) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(10);
    }
}
static void step(const char *name)
{
    pump();
    printf(" %s:%s", name, used ? logs : " -");
    /* Events/top_state 的 hide、gone。用 GetWindow 看两窗前后，用 GetWindowLongW 查置顶位。 */
    if (show_order && IsWindow(other)) {
        HWND above = GetWindow(other, GW_HWNDPREV);
        while (above && above != top) above = GetWindow(above, GW_HWNDPREV);
        printf(" [%s%s]", above ? "to" : "ot", GetWindowLongW(other, GWL_EXSTYLE) & WS_EX_TOPMOST ? "+" : "");
    }
    used = 0, logs[0] = 0;
}
static HWND make(DWORD ex, const WCHAR *class, const WCHAR *name, DWORD style, int x, int y, int cx, int cy, HWND parent)
{
    return CreateWindowExW(ex, class, name, style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
}
#define CLASS L"KeainieEvents"

static void windows(void)
{
    HWINEVENTHOOK h = E(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, event, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT));
    printf("Events/top\thook=%d,%s", h != NULL, err());
    pump();
    used = 0, logs[0] = 0;
    other = make(0, CLASS, L"o", WS_OVERLAPPEDWINDOW, 420, 100, 120, 90, NULL);
    step("create");
    ShowWindow(other, SW_SHOWNA);
    step("show");
    SetForegroundWindow(other);
    step("fore");
    MoveWindow(other, 430, 110, 120, 90, TRUE);
    step("move");
    MoveWindow(other, 430, 110, 130, 95, TRUE);
    step("size");
    MoveWindow(other, 430, 110, 130, 95, TRUE);
    step("same");
    SetWindowPos(top, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    step("lift");
    SetWindowPos(other, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    step("topmost");
    SetWindowTextW(other, L"oo");
    step("text");
    SetWindowTextW(other, L"oo");
    step("sametext");
    SetWindowLongW(other, GWL_STYLE, GetWindowLongW(other, GWL_STYLE) & ~WS_MAXIMIZEBOX);
    step("style");
    SetWindowPos(other, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    step("frame");
    SetWindowRgn(other, CreateRectRgn(0, 0, 60, 60), TRUE);
    step("region");
    EnableWindow(other, FALSE);
    step("off");
    EnableWindow(other, TRUE);
    step("on");
    printf("\nEvents/top_state\t");
    ShowWindow(other, SW_MINIMIZE);
    step("min");
    ShowWindow(other, SW_RESTORE);
    step("restore");
    ShowWindow(other, SW_MAXIMIZE);
    step("max");
    ShowWindow(other, SW_RESTORE);
    step("restore");
    ShowWindow(other, SW_HIDE);
    step("hide");
    MoveWindow(other, 440, 120, 120, 90, TRUE);
    step("movehidden");
    SetWindowTextW(other, L"o3");
    step("texthidden");
    DestroyWindow(other);
    step("destroy");
    other = make(WS_EX_TOOLWINDOW, CLASS, L"p", WS_POPUP | WS_VISIBLE, 420, 100, 50, 50, top);
    step("popup");
    DestroyWindow(other);
    step("gone");
    other = NULL;
    if (show_order) {
        puts("");
        UnhookWinEvent(h);
        return;
    }
    printf("\nEvents/kid\t");
    SetForegroundWindow(top);
    SetFocus(top);
    step("fore");
    kid = make(0, CLASS, L"k", WS_CHILD | WS_VISIBLE, 5, 5, 30, 20, top);
    step("create");
    SetFocus(kid);
    step("focus");
    MoveWindow(kid, 6, 6, 31, 21, TRUE);
    step("move");
    SetWindowTextW(kid, L"kk");
    step("text");
    EnableWindow(kid, FALSE);
    step("off");
    EnableWindow(kid, TRUE);
    step("on");
    SetCapture(kid);
    step("capture");
    ReleaseCapture();
    step("release");
    other = make(0, CLASS, L"o", WS_CHILD | WS_VISIBLE, 40, 5, 30, 20, top);
    step("second");
    BringWindowToTop(kid);
    step("lift");
    SetParent(kid, other);
    step("parent");
    SetParent(kid, top);
    step("back");
    MoveWindow(top, 101, 101, 300, 200, TRUE);
    step("movetop");
    ShowWindow(kid, SW_HIDE);
    step("hide");
    ShowWindow(kid, SW_SHOW);
    step("show");
    CreateCaret(kid, NULL, 1, 10);
    step("caret");
    SetCaretPos(3, 3);
    ShowCaret(kid);
    step("showcaret");
    SetCaretPos(5, 3);
    step("caretpos");
    HideCaret(kid);
    step("hidecaret");
    DestroyCaret();
    step("nocaret");
    DestroyWindow(other);
    step("destroy");
    DestroyWindow(kid);
    step("destroy");
    kid = other = NULL;
    printf("\nEvents/scroll\t");
    SetWindowLongW(top, GWL_STYLE, GetWindowLongW(top, GWL_STYLE) | WS_VSCROLL);
    SetWindowPos(top, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
    step("bar");
    SetScrollRange(top, SB_VERT, 0, 50, TRUE);
    step("range");
    SetScrollPos(top, SB_VERT, 10, TRUE);
    step("pos");
    SetScrollPos(top, SB_VERT, 10, TRUE);
    step("same");
    SetScrollPos(top, SB_VERT, 25, FALSE);
    step("quiet");
    ShowScrollBar(top, SB_VERT, FALSE);
    step("hide");
    ScrollWindow(top, 0, 5, NULL, NULL);
    step("scroll");
    printf("\n");
    fflush(stdout);
    UnhookWinEvent(h);
}

static HWND control(const WCHAR *class, DWORD style)
{
    HWND w = make(0, class, L"c", WS_CHILD | WS_VISIBLE | style, 5, 5, 100, 80, top);
    step("create");
    SetFocus(w);
    step("focus");
    return w;
}
/* 另可单跑这一行，逐项对真机 Events/edit，不让别的组补上漏报的分。 */
static void edit_events(void)
{
    printf("Events/edit\t");
    kid = control(L"Edit", 0);
    SendMessageW(kid, WM_SETTEXT, 0, (LPARAM)L"abc");
    step("text");
    SendMessageW(kid, WM_CHAR, 'x', 0);
    step("char");
    SendMessageW(kid, EM_SETSEL, 0, 2);
    step("select");
    DestroyWindow(kid);
    step("gone");
    kid = NULL;
}

static void button_events(void)
{
    printf("Events/button\t");
    other = NULL;
    kid = control(L"Button", BS_AUTOCHECKBOX);
    SendMessageW(kid, BM_SETCHECK, 1, 0);
    step("check");
    SendMessageW(kid, BM_SETCHECK, 1, 0);
    step("same");
    SendMessageW(kid, BM_CLICK, 0, 0);
    step("click");
    SendMessageW(kid, BM_SETSTATE, 1, 0);
    step("push");
    DestroyWindow(kid);
    step("gone");
}

static void controls(void)
{
    HWINEVENTHOOK h = SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, event, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
    HMENU menu, sub;
    pump();
    used = 0, logs[0] = 0;
    button_events();
    printf("\nEvents/listbox\t");
    kid = control(L"ListBox", LBS_NOTIFY);
    SendMessageW(kid, LB_ADDSTRING, 0, (LPARAM)L"a");
    step("add");
    SendMessageW(kid, LB_ADDSTRING, 0, (LPARAM)L"b");
    step("add");
    SendMessageW(kid, LB_SETCURSEL, 1, 0);
    step("select");
    SendMessageW(kid, LB_DELETESTRING, 0, 0);
    step("delete");
    DestroyWindow(kid);
    step("gone");
    printf("\n");
    edit_events();
    printf("\nEvents/menubar\t");
    menu = CreateMenu(), sub = CreatePopupMenu();
    AppendMenuW(sub, MF_STRING, 7, L"one");
    AppendMenuW(menu, MF_POPUP, (UINT_PTR)sub, L"File");
    SetMenu(top, menu);
    step("set");
    EnableMenuItem(sub, 7, MF_GRAYED);
    step("gray");
    CheckMenuItem(sub, 7, MF_CHECKED);
    step("check");
    DrawMenuBar(top);
    step("draw");
    SetMenu(top, NULL);
    step("off");
    DestroyMenu(menu);
    printf("\n");
    fflush(stdout);
    UnhookWinEvent(h);
}

/* 一窝窗口一起没了、父窗口藏着的时候；菜单、挪窗口的循环、对话框开头结尾的事件 */
static INT_PTR CALLBACK box(HWND w, UINT m, WPARAM a, LPARAM b)
{
    (void)a, (void)b;
    if (m == WM_INITDIALOG) { other = w; PostMessageW(w, WM_USER + 8, 0, 0); return TRUE; }
    if (m == WM_USER + 8) { EndDialog(w, 3); return TRUE; }
    return FALSE;
}
static void loop_menu(void)
{
    HMENU menu;
    printf("Events/loop_menu\t");
    menu = CreatePopupMenu();
    AppendMenuW(menu, MF_STRING, 7, L"one");
    AppendMenuW(menu, MF_STRING, 8, L"two");
    PostMessageW(top, WM_KEYDOWN, VK_DOWN, 0);
    PostMessageW(top, WM_KEYDOWN, VK_DOWN, 0);
    PostMessageW(top, WM_KEYDOWN, VK_ESCAPE, 0);
    TrackPopupMenu(menu, 0, 200, 200, 0, top, NULL);
    step("popup");
    DestroyMenu(menu);
}
static void loops(void)
{
    static const struct { DLGTEMPLATE t; WORD menu, class, title; } plain = { { WS_POPUP | WS_CAPTION | WS_VISIBLE, 0, 0, 10, 10, 60, 40 }, 0, 0, 0 };
    HWINEVENTHOOK h = SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, event, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
    pump();
    used = 0, logs[0] = 0;
    printf("Events/tree\t");
    other = make(0, CLASS, L"o", WS_OVERLAPPEDWINDOW, 420, 100, 120, 90, NULL);
    kid = make(0, CLASS, L"k", WS_CHILD | WS_VISIBLE, 5, 5, 30, 20, other);
    far_top = make(0, CLASS, L"f", WS_CHILD | WS_VISIBLE, 5, 5, 10, 10, kid);
    step("create");
    MoveWindow(kid, 7, 7, 30, 20, TRUE);
    step("move");
    ShowWindow(kid, SW_HIDE);
    step("hide");
    ShowWindow(other, SW_SHOWNA);
    step("show");
    DestroyWindow(other);
    step("destroy");
    other = far_top = NULL;
    printf("\n");
    loop_menu();
    printf("\nEvents/loop_move\t");
    PostMessageW(top, WM_KEYDOWN, VK_RIGHT, 0);
    PostMessageW(top, WM_KEYDOWN, VK_RETURN, 0);
    SendMessageW(top, WM_SYSCOMMAND, SC_MOVE, 0);
    step("move");
    printf("\nEvents/loop_dialog\t");
    DialogBoxIndirectParamW(GetModuleHandleW(NULL), &plain.t, top, box, 0);
    step("dialog");
    other = NULL;
    printf("\n");
    fflush(stdout);
    UnhookWinEvent(h);
}

/* 什么时候叫到 */
static DWORD WINAPI texts(void *p) { SetWindowTextW((HWND)p, L"thread"); return 0; }
static DWORD WINAPI unhook_there(void *p) { int a = E(UnhookWinEvent((HWINEVENTHOOK)p)); printf(" there=%d,%s", a, err()); return 0; }
static DWORD WINAPI hook_there(void *p)
{
    HWINEVENTHOOK h = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, event, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
    *(HWINEVENTHOOK *)p = h;
    return 0;
}
static void when(void)
{
    MSG m;
    HANDLE t;
    int a, b;
    HWINEVENTHOOK h = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, event, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT), h2;
    pump();
    used = 0, logs[0] = 0;
    printf("Events/when\t");
    SetWindowTextW(top, L"a");
    printf(" after:%s", used ? logs : " -");
    SendMessageW(top, WM_USER + 5, 0, 0);
    printf(" send:%s", used ? logs : " -");
    used = 0, logs[0] = 0;
    a = GetQueueStatus(QS_ALLINPUT);
    printf(" status=%x", a);
    a = MsgWaitForMultipleObjects(0, NULL, FALSE, 200, QS_ALLINPUT);
    printf(" wait=%d", a);
    printf("%s", used ? logs : " -");
    PostMessageW(top, WM_USER + 6, 0, 0);
    a = PeekMessageW(&m, NULL, WM_USER + 6, WM_USER + 6, PM_NOREMOVE);
    printf(" peek=%d:%s", a, used ? logs : " -");
    used = 0, logs[0] = 0;
    SetWindowTextW(top, L"b");
    a = PeekMessageW(&m, NULL, 0, 0, PM_REMOVE);
    printf(" next=%d,%x:%s", a, a ? m.message : 0, used ? logs : " -");
    used = 0, logs[0] = 0;
    pump();
    used = 0, logs[0] = 0;
    SetWindowTextW(top, L"c");
    a = PeekMessageW(&m, (HWND)0x1234, 0, 0, PM_NOREMOVE);
    printf(" badpeek=%d:%s", a, used ? logs : " -");
    pump();
    used = 0, logs[0] = 0;
    SetWindowTextW(top, L"d");
    SleepEx(20, TRUE);
    printf(" sleep:%s", used ? logs : " -");
    a = PeekMessageW(&m, NULL, WM_KEYFIRST, WM_KEYLAST, PM_NOREMOVE | (QS_KEY << 16));
    printf(" keys=%d:%s", a, used ? logs : " -");
    used = 0, logs[0] = 0;
    SetWindowTextW(top, L"e");
    SetTimer(top, 3, 10, NULL);
    a = GetMessageW(&m, NULL, WM_TIMER, WM_TIMER);
    KillTimer(top, 3);
    printf(" get=%d,%x:%s", a, m.message, used ? logs : " -");
    used = 0, logs[0] = 0;
    /* 别的线程等一条发来的消息的时候 */
    SetWindowTextW(top, L"f");
    a = GetTickCount();
    pump();
    b = (int)(last_time - (DWORD)a);
    printf(" time=%d same=%d", b <= 0 && b > -200, last_hook == h);
    printf("\nEvents/threads\t");
    used = 0, logs[0] = 0;
    t = CreateThread(NULL, 0, texts, top, 0, NULL);
    while (MsgWaitForMultipleObjects(1, &t, FALSE, 3000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1)
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    CloseHandle(t);
    step("bythread");
    NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, top, OBJID_CLIENT, 9);
    step("own");
    t = CreateThread(NULL, 0, unhook_there, h, 0, NULL);
    WaitForSingleObject(t, 3000);
    CloseHandle(t);
    SetWindowTextW(top, L"still");
    step("still");
    /* 两个钩子的次序，卸掉以后还没送到的 */
    h2 = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, event, 0, me, WINEVENT_OUTOFCONTEXT);
    hooks_seen = 0;
    SetWindowTextW(top, L"two");
    pump();
    printf(" both=%d last=%d", hooks_seen, last_hook == h2 ? 2 : 1);
    SetWindowTextW(top, L"three");
    used = 0, logs[0] = 0;
    a = UnhookWinEvent(h2);
    hooks_seen = 0;
    pump();
    printf(" left=%d,%d", a, hooks_seen);
    UnhookWinEvent(h);
    /* 装它的线程没了 */
    h2 = NULL;
    t = CreateThread(NULL, 0, hook_there, &h2, 0, NULL);
    WaitForSingleObject(t, 3000);
    CloseHandle(t);
    Sleep(50);
    a = E(UnhookWinEvent(h2));
    printf(" gone=%d,%d,%s\n", h2 != NULL, a, err());
    fflush(stdout);
}

static void errors(void)
{
    HWINEVENTHOOK h;
    HINSTANCE self = GetModuleHandleW(NULL);
    int a;
#define TRY(name, ...) do { h = E(SetWinEventHook(__VA_ARGS__)); a = GetLastError(); printf(" %s=%d,%d", name, h != NULL, a); if (h) UnhookWinEvent(h); } while (0)
    printf("Events/errors\t");
    TRY("order", 5, 4, NULL, event, 0, 0, 0);
    TRY("noproc", 1, 2, NULL, NULL, 0, 0, 0);
    TRY("nomodule", 1, 2, NULL, event, 0, 0, WINEVENT_INCONTEXT);
    TRY("nomodule_own", 1, 2, NULL, event, GetCurrentProcessId(), me, WINEVENT_INCONTEXT);
    TRY("incontext", 1, 2, self, event, GetCurrentProcessId(), me, WINEVENT_INCONTEXT);
    TRY("flags", 1, 2, NULL, event, 0, 0, 0x100);
    TRY("flags8", 1, 2, NULL, event, 0, 0, 0x8);
    TRY("skip", 1, 2, NULL, event, 0, 0, WINEVENT_SKIPOWNPROCESS | WINEVENT_SKIPOWNTHREAD);
    TRY("thread", 1, 2, NULL, event, 0, 0x7ffffff0, 0);
    TRY("process", 1, 2, NULL, event, 0x7ffffff0, 0, 0);
    TRY("mismatch", 1, 2, NULL, event, 0x7ffffff0, me, 0);
    TRY("both", 1, 2, NULL, event, GetCurrentProcessId(), me, 0);
    TRY("zero", 0, 0, NULL, event, 0, 0, 0);
    TRY("huge", 0x80000000, 0xffffffff, NULL, event, 0, 0, 0);
    a = E(UnhookWinEvent(NULL));
    printf(" unhook=%d,%s", a, err());
    a = E(UnhookWinEvent((HWINEVENTHOOK)top));
    printf(",%d,%s", a, err());
    a = E((NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, NULL, 0, 0), 1));
    printf(" notify=%s", err());
    a = E((NotifyWinEvent(0, top, 0, 0), 1));
    printf(",%s", err());
    a = E((NotifyWinEvent(0xffffffff, top, 0, 0), 1));
    printf(",%s", err());
    a = E(IsWinEventHookInstalled(EVENT_OBJECT_NAMECHANGE));
    printf(" there=%d,%s\n", a, err());
    fflush(stdout);
}

static void in_context(void)
{
    HINSTANCE self = GetModuleHandleW(NULL);
    HANDLE t;
    MSG m;
    HWINEVENTHOOK h = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, self, event, GetCurrentProcessId(), 0, WINEVENT_INCONTEXT);
    pump();
    used = 0, logs[0] = 0;
    printf("Events/incontext\thook=%d", h != NULL);
    SetWindowTextW(top, L"in");
    printf(" at_once:%s", used ? logs : " -");
    used = 0, logs[0] = 0;
    t = CreateThread(NULL, 0, texts, top, 0, NULL);
    while (MsgWaitForMultipleObjects(1, &t, FALSE, 3000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1)
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    CloseHandle(t);
    printf(" thread:%s", used ? logs : " -");
    printf(" un=%d\n", UnhookWinEvent(h));
    h = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, event, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNTHREAD);
    used = 0, logs[0] = 0;
    printf("Events/skip\t");
    SetWindowTextW(top, L"s");
    step("ownthread");
    NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, top, OBJID_CLIENT, 9);
    step("notify");
    UnhookWinEvent(h);
    h = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, event, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    SetWindowTextW(top, L"p");
    step("ownprocess");
    UnhookWinEvent(h);
    printf("\n");
    fflush(stdout);
}

/* 当场叫的回调里卸掉后一个、装一个新的；报给的窗口不在 */
static HWINEVENTHOOK first, added;
static int firsts, seconds, addeds, notes[2];
static DWORD noted_thread;
static void CALLBACK one(HWINEVENTHOOK h, DWORD e, HWND w, LONG o, LONG c, DWORD t, DWORD m) { (void)h, (void)e, (void)w, (void)o, (void)c, (void)t, (void)m; firsts++; }
static void CALLBACK extra(HWINEVENTHOOK h, DWORD e, HWND w, LONG o, LONG c, DWORD t, DWORD m) { (void)h, (void)e, (void)w, (void)o, (void)c, (void)t, (void)m; addeds++; }
static void CALLBACK two(HWINEVENTHOOK h, DWORD e, HWND w, LONG o, LONG c, DWORD t, DWORD m)
{
    (void)h, (void)e, (void)w, (void)o, (void)c, (void)t, (void)m;
    seconds++;
    if (first) printf(" un=%d", UnhookWinEvent(first)), first = NULL;
    else if (!added) added = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, GetModuleHandleW(NULL), extra, GetCurrentProcessId(), 0, WINEVENT_INCONTEXT);
}
static void CALLBACK note(HWINEVENTHOOK h, DWORD e, HWND w, LONG o, LONG c, DWORD t, DWORD m)
{
    (void)e, (void)w, (void)o, (void)m;
    if (c == 77) notes[h == last_hook]++, noted_thread = t;
}
static void inside(void)
{
    static const char *names[] = {"good", "bad", "null", "gone", "message", "desktop", "messageonly", "low", "broadcast", "one", "hidden"};
    HINSTANCE self = GetModuleHandleW(NULL);
    HWND w[11], gone = make(0, CLASS, L"g", WS_POPUP, 0, 0, 10, 10, NULL);
    HWINEVENTHOOK h, all;
    int i, k;
    DWORD e;
    for (k = 0; k < 2; k++) {
        DWORD flags = k ? WINEVENT_OUTOFCONTEXT : WINEVENT_INCONTEXT;
        firsts = seconds = addeds = 0, added = NULL;
        first = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, self, one, GetCurrentProcessId(), 0, flags);
        h = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, self, two, GetCurrentProcessId(), 0, flags);
        printf("Events/unhook_inside_%d\t", k);
        SetWindowTextW(top, L"u1"), pump();
        printf(" first=%d second=%d", firsts, seconds);
        SetWindowTextW(top, L"u2"), pump();
        printf(" added=%d", addeds);
        SetWindowTextW(top, L"u3"), pump();
        printf(" then=%d,%d,%d\n", firsts, seconds, addeds);
        if (added) UnhookWinEvent(added);
        UnhookWinEvent(h);
    }
    w[0] = top, w[1] = (HWND)(ULONG_PTR)0x12345678, w[2] = NULL, w[3] = gone, w[4] = HWND_MESSAGE, w[5] = GetDesktopWindow();
    w[6] = make(0, CLASS, L"m", 0, 0, 0, 0, 0, HWND_MESSAGE), w[7] = (HWND)(ULONG_PTR)((ULONG_PTR)top & 0xffff), w[8] = HWND_BROADCAST, w[9] = (HWND)1, w[10] = make(0, CLASS, L"h", WS_POPUP, 0, 0, 10, 10, NULL);
    DestroyWindow(gone);
    for (k = 0; k < 2; k++) {
        DWORD flags = k ? WINEVENT_OUTOFCONTEXT : WINEVENT_INCONTEXT;
        h = SetWinEventHook(EVENT_OBJECT_VALUECHANGE, EVENT_OBJECT_VALUECHANGE, self, note, GetCurrentProcessId(), 0, flags);
        all = SetWinEventHook(EVENT_OBJECT_VALUECHANGE, EVENT_OBJECT_VALUECHANGE, self, note, 0, 0, flags);
        last_hook = all;
        printf("Events/notify_%s\t", k ? "later" : "at_once");
        used = 0, logs[0] = 0;
        for (i = 0; i < 11; i++) {
            notes[0] = notes[1] = 0, noted_thread = 0;
            SetLastError(777);
            NotifyWinEvent(EVENT_OBJECT_VALUECHANGE, w[i], OBJID_CLIENT, 77);
            e = GetLastError();
            if (k) pump();
            if (i != 7) printf(" %s=%d,%d,%lu", names[i], notes[0], notes[1], e);
            used += sprintf(logs + used, " %s=%s", names[i], !noted_thread ? "-" : noted_thread == me ? "me" : "other");
            if (i == 7) used += sprintf(logs + used, ",%d,%d,%lu", notes[0], notes[1], e);
        }
        printf("\nEvents/notify_%s_thread\t%s\n", k ? "later" : "at_once", logs);
        used = 0, logs[0] = 0;
        UnhookWinEvent(h), UnhookWinEvent(all);
    }
    DestroyWindow(w[6]), DestroyWindow(w[10]);
    fflush(stdout);
}

/* 子进程：开一扇窗，照父进程的吩咐做，再盯着父进程的窗口 */
static int child_main(HWND theirs)
{
    HWND w;
    MSG m;
    HWINEVENTHOOK h;
    DWORD process;
    WCHAR line[80];
    HANDLE ready = OpenEventW(EVENT_ALL_ACCESS, FALSE, L"KeainieEventsReady"), done = OpenEventW(EVENT_ALL_ACCESS, FALSE, L"KeainieEventsDone");
    me = GetCurrentThreadId();
    far_top = theirs;
    GetWindowThreadProcessId(theirs, &process);
    w = top = make(0, CLASS, L"theirs", WS_POPUP | WS_VISIBLE, 500, 300, 60, 60, NULL);
    pump();
    h = E(SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, event, process, 0, WINEVENT_OUTOFCONTEXT));
    printf("Events/child\thook=%d,%s", h != NULL, err());
    used = 0, logs[0] = 0;
    PostMessageW(theirs, WM_USER + 7, 0, (LPARAM)w);
    while (!used && MsgWaitForMultipleObjects(0, NULL, FALSE, 3000, QS_ALLINPUT) == WAIT_OBJECT_0)
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    printf(" theirs:%s", used ? logs : " -");
    used = 0, logs[0] = 0;
    SetWindowTextW(w, L"mine");
    pump();
    printf(" mine:%s\n", used ? logs : " -");
    fflush(stdout);
    UnhookWinEvent(h);
    wsprintfW(line, L"%u", (unsigned)(ULONG_PTR)w);
    SetPropW(theirs, L"theirs", (HANDLE)w);
    SetEvent(ready);
    while (MsgWaitForMultipleObjects(1, &done, FALSE, 10000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1)
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    return 0;
}
static void elsewhere(void)
{
    WCHAR line[600], self[300];
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    MSG m;
    HWINEVENTHOOK h;
    DWORD_PTR r;
    HANDLE ready = CreateEventW(NULL, TRUE, FALSE, L"KeainieEventsReady"), done = CreateEventW(NULL, TRUE, FALSE, L"KeainieEventsDone");
    GetModuleFileNameW(NULL, self, 300);
    wsprintfW(line, L"\"%s\" child %u", self, (unsigned)(ULONG_PTR)top);
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    fflush(stdout);
    if (!CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return;
    while (MsgWaitForMultipleObjects(1, &ready, FALSE, 20000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1)
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    far_top = (HWND)GetPropW(top, L"theirs");
    /* 盯着那个进程的 */
    h = E(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, event, pi.dwProcessId, 0, WINEVENT_OUTOFCONTEXT));
    printf("Events/abroad\thook=%d,%s", h != NULL, err());
    pump();
    used = 0, logs[0] = 0;
    SendMessageTimeoutW(far_top, WM_USER + 7, 1, 0, SMTO_ABORTIFHUNG, 3000, &r);
    Sleep(50);
    step("text");
    SetWindowPos(far_top, NULL, 510, 310, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    Sleep(50);
    step("move");
    ShowWindow(far_top, SW_HIDE);
    Sleep(50);
    step("hide");
    NotifyWinEvent(EVENT_OBJECT_VALUECHANGE, far_top, OBJID_CLIENT, 3);
    step("notify");
    SetWindowTextW(top, L"mine");
    step("mine");
    UnhookWinEvent(h);
    /* 替那边的窗口报：算谁的 */
    h = SetWinEventHook(EVENT_OBJECT_VALUECHANGE, EVENT_OBJECT_VALUECHANGE, NULL, note, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
    last_hook = SetWinEventHook(EVENT_OBJECT_VALUECHANGE, EVENT_OBJECT_VALUECHANGE, NULL, note, pi.dwProcessId, 0, WINEVENT_OUTOFCONTEXT);
    notes[0] = notes[1] = 0, noted_thread = 0;
    SetLastError(777);
    NotifyWinEvent(EVENT_OBJECT_VALUECHANGE, far_top, OBJID_CLIENT, 77);
    r = GetLastError();
    pump();
    printf(" theirs=%d,%d,%lu,%s", notes[0], notes[1], (DWORD)r, noted_thread == pi.dwThreadId ? "them" : noted_thread == me ? "me" : "-");
    UnhookWinEvent(h), UnhookWinEvent(last_hook);
    /* 盯着那条线程的；盯着所有的 */
    h = E(SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, event, 0, pi.dwThreadId, WINEVENT_OUTOFCONTEXT));
    printf(" thread=%d,%s", h != NULL, err());
    SendMessageTimeoutW(far_top, WM_USER + 7, 1, 0, SMTO_ABORTIFHUNG, 3000, &r);
    Sleep(50);
    step("text");
    UnhookWinEvent(h);
    h = E(SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, event, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS));
    printf(" all=%d,%s", h != NULL, err());
    SetWindowTextW(top, L"mine2");
    SendMessageTimeoutW(far_top, WM_USER + 7, 0, 0, SMTO_ABORTIFHUNG, 3000, &r);
    Sleep(50);
    step("text");
    SetEvent(done);
    UnhookWinEvent(h);
    WaitForSingleObject(pi.hProcess, 5000);
    h = E(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, event, pi.dwProcessId, 0, WINEVENT_OUTOFCONTEXT));
    printf(" dead=%d,%s\n", h != NULL, err());
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

int main(int c, char **v)
{
    WNDCLASSW wc;
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = CLASS;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    if (c > 2 && !strcmp(v[1], "child")) return child_main((HWND)(ULONG_PTR)strtoul(v[2], NULL, 10));
    me = GetCurrentThreadId();
    top = make(0, CLASS, L"t", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 300, 200, NULL);
    SetForegroundWindow(top);
    pump();
    if (c == 2 && !strcmp(v[1], "order")) {
        show_order = 1;
        windows();
        return 0;
    }
    /* 单跑 Events/button，核对从建窗到销毁的整行。 */
    if (c == 2 && !strcmp(v[1], "button")) {
        HWINEVENTHOOK hook = SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, event, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
        if (!hook) return 1;
        button_events();
        puts("");
        return !UnhookWinEvent(hook);
    }
    /* 单跑菜单，不起子进程。按两份 Events/loop_menu 原卷核对整条事件序列。 */
    if (c == 2 && !strcmp(v[1], "menu")) {
        HWINEVENTHOOK hook = SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, event, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
        if (!hook) return 1;
        loop_menu();
        puts("");
        return !UnhookWinEvent(hook);
    }
    /* 单跑 Events/errors，末项是撤掉所有订阅后查名称变化。 */
    if (c == 2 && !strcmp(v[1], "errors"))
    {
        errors();
        return 0;
    }
    if (c == 2 && !strcmp(v[1], "edit"))
    {
        HWINEVENTHOOK hook;
        /* 原卷 Events/kid 留在线程里的位置（Window/mo_caret）。从原点起步就少一次移动。 */
        if (!CreateCaret(top, NULL, 1, 10) || !SetCaretPos(5, 3) || !DestroyCaret()) return 1;
        hook = SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, event, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
        if (!hook) return 1;
        edit_events();
        printf("\n");
        return !UnhookWinEvent(hook);
    }
    /* 单跑本进程撤订和代报，和两种位数原卷的末六条同进程答案对照。 */
    if (c == 2 && !strcmp(v[1], "notify"))
    {
        inside();
        return 0;
    }
    windows();
    controls();
    loops();
    when();
    errors();
    in_context();
    inside();
    if (c != 2 || strcmp(v[1], "local")) elsewhere();
    fflush(stdout);
    return 0;
}
