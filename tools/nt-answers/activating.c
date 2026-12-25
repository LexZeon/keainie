/* SPDX-License-Identifier: MIT
 * 窗口自己接了 WM_ACTIVATE、不交给 DefWindowProc 时，键盘焦点归谁（文档「WM_ACTIVATE」只说 DefWindowProc 会把焦点给它；
 * 「SetFocus」「SetActiveWindow」「GetFocus」）。每一行：先后收到的消息（谁、哪条、当时的焦点），最后的活动窗口和焦点。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

#define WM_DO (WM_USER + 1)
enum { PASS, EAT, EAT_CHILD, EAT_NONE, EAT_OTHER, PASS_NONE, EAT_DISABLE, EAT_HIDE, PASS_CHILD };
static HWND a, b, c, ac, bc, helper; static DWORD here; static int how, busy, on, both, act; static char line[8000];
static const char *who(HWND h) { return !h ? "0" : h == a ? "a" : h == b ? "b" : h == ac ? "ac" : h == bc ? "bc" : h == c ? "c" : "?"; }
static void add(const char *s) { if (strlen(line) + strlen(s) + 1 < sizeof line) strcat(line, s); }
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (GetCurrentThreadId() != here) return DefWindowProcW(h, m, w, l);
    if (on && (m == WM_ACTIVATE || m == WM_SETFOCUS || m == WM_KILLFOCUS || m == WM_NCACTIVATE)) {
        char s[96]; snprintf(s, sizeof s, "%s:%s%lx", who(h), m == WM_ACTIVATE ? "ACT" : m == WM_SETFOCUS ? "SET" : m == WM_KILLFOCUS ? "KILL" : "NC", (unsigned long)(m == WM_ACTIVATE || m == WM_NCACTIVATE ? w : 0)); add(s);
        if (m == WM_SETFOCUS || m == WM_KILLFOCUS) { add("/"); add(who((HWND)w)); } add("("); add(who(GetFocus())); add(") ");
    }
    if (m == WM_ACTIVATE && h == a && both) return 0;
    if (m == WM_ACTIVATE && h == b && LOWORD(w) && !busy) {
        LRESULT r = 0; busy = 1;
        switch (how) {
        case EAT_CHILD: SetFocus(bc); break;
        case EAT_NONE: SetFocus(NULL); break;
        case EAT_OTHER: SetActiveWindow(a); break;
        case EAT_DISABLE: EnableWindow(b, FALSE); break;
        case EAT_HIDE: ShowWindow(b, SW_HIDE); break;
        case PASS_NONE: r = DefWindowProcW(h, m, w, l); SetFocus(NULL); break;
        case PASS_CHILD: SetFocus(bc); r = DefWindowProcW(h, m, w, l); break;
        case PASS: r = DefWindowProcW(h, m, w, l); break;
        case 100: SendMessageW(helper, WM_DO, act, 0); break;
        case 101: SetFocus(bc); EnableWindow(bc, FALSE); break;
        }
        busy = 0; add("| "); return r;
    }
    return DefWindowProcW(h, m, w, l);
}
static HWND make(HWND parent, DWORD style) { return CreateWindowExW(0, L"act", L"", style, 10, 10, 200, 150, parent, 0, GetModuleHandleW(NULL), NULL); }
static void pump(void) { MSG m; while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); }
static void start(int focus_child) { on = 0; a = make(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE); ac = make(a, WS_CHILD | WS_VISIBLE); b = make(0, WS_OVERLAPPEDWINDOW); bc = make(b, WS_CHILD | WS_VISIBLE); SetForegroundWindow(a); SetFocus(focus_child ? ac : a); pump(); line[0] = 0; on = 1; }
static void done(const char *name, int k) { pump(); on = 0; printf("Activating/%s_%d\t%sactive=%s focus=%s\n", name, k, line, who(GetActiveWindow()), who(GetFocus())); how = PASS; DestroyWindow(b); DestroyWindow(a); pump(); }

/* 另一条线程的窗口占着前台：这条线程一个活动窗口也没有、焦点是 0 */
static HANDLE ready, over;
static DWORD WINAPI front(void *p)
{
    MSG m; c = make(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE); SetForegroundWindow(c); while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    SetEvent(ready); (void)p;
    while (MsgWaitForMultipleObjects(1, &over, FALSE, INFINITE, QS_ALLINPUT) != WAIT_OBJECT_0) while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    DestroyWindow(c); return 0;
}
static void behind(int k, int active, const char *name)
{
    HANDLE t; start(1); ShowWindow(b, SW_SHOWNA); ready = CreateEventW(0, 0, 0, 0); over = CreateEventW(0, 0, 0, 0); t = CreateThread(0, 0, front, 0, 0, 0);
    while (MsgWaitForMultipleObjects(1, &ready, FALSE, INFINITE, QS_ALLINPUT) != WAIT_OBJECT_0) pump();
    Sleep(50); pump(); line[0] = 0; add(who(GetActiveWindow())); add(","); add(who(GetFocus())); add(": "); how = k;
    if (active) SetActiveWindow(b); else SetForegroundWindow(b);
    done(name, k); SetEvent(over); WaitForSingleObject(t, INFINITE); CloseHandle(t); CloseHandle(ready); CloseHandle(over);
}

/* 两条线程连着输入（AttachThreadInput）：b 激活时，另一条线程动了焦点；或者另一条线程来激活、b 自己动 */
static LRESULT CALLBACK help(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m != WM_DO) return DefWindowProcW(h, m, w, l);
    switch (w) { case 0: SetFocus(NULL); break; case 1: SetFocus(bc); break; case 2: SetFocus(bc); SetFocus(NULL); break; case 3: SetActiveWindow(b); break; }
    return 0;
}
static DWORD WINAPI helping(void *p) { MSG m; helper = CreateWindowExW(0, L"help", L"", 0, 0, 0, 9, 9, HWND_MESSAGE, 0, NULL, NULL); (void)p; SetEvent(ready); while (GetMessageW(&m, 0, 0, 0) > 0) DispatchMessageW(&m); DestroyWindow(helper); return 0; }
static void two(void)
{
    DWORD id; HANDLE t; int k; ready = CreateEventW(0, 0, 0, 0); t = CreateThread(0, 0, helping, 0, 0, &id); WaitForSingleObject(ready, INFINITE); AttachThreadInput(id, here, TRUE);
    for (k = 0; k < 8; k++) {
        /* 0～2：b 收 WM_ACTIVATE 时请另一条线程动焦点；3：谁也不动；4～7：另一条线程来激活 */
        start(1); ShowWindow(b, SW_SHOWNA); act = k < 3 ? k : -1; how = k < 3 ? 100 : k == 5 ? EAT_NONE : k == 6 ? EAT_CHILD : k == 7 ? 101 : EAT;
        if (k < 4) SetActiveWindow(b); else SendMessageW(helper, WM_DO, 3, 0);
        done("two", k);
    }
    AttachThreadInput(id, here, FALSE); PostThreadMessageW(id, WM_QUIT, 0, 0); WaitForSingleObject(t, INFINITE); CloseHandle(t); CloseHandle(ready);
}

int main(void)
{
    WNDCLASSW k0; int k; memset(&k0, 0, sizeof k0); k0.lpfnWndProc = proc; k0.hInstance = GetModuleHandleW(NULL); k0.lpszClassName = L"act"; RegisterClassW(&k0); k0.lpfnWndProc = help; k0.lpszClassName = L"help"; RegisterClassW(&k0); here = GetCurrentThreadId();
    for (k = PASS; k <= PASS_CHILD; k++) {
        start(1); how = k; ShowWindow(b, SW_SHOW); done("show", k);
        start(1); ShowWindow(b, SW_SHOWNA); how = k; SetActiveWindow(b); done("active", k);
        start(0); ShowWindow(b, SW_SHOWNA); how = k; SetForegroundWindow(b); done("foreground", k);
        start(1); ShowWindow(b, SW_SHOWNA); how = k; SetFocus(bc); done("focus_child", k);
        start(1); ShowWindow(b, SW_SHOWNA); how = k; SetFocus(b); done("focus_self", k);
        start(1); ShowWindow(b, SW_SHOWNA); how = k; SetWindowPos(b, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); done("pos", k);
        start(1); ShowWindow(b, SW_SHOWMINNOACTIVE); how = k; ShowWindow(b, SW_RESTORE); done("restore", k);
        start(1); how = k; ShowWindow(b, SW_SHOWMINIMIZED); done("minimized", k);
        start(1); ShowWindow(b, SW_SHOWMINNOACTIVE); how = k; SetActiveWindow(b); done("active_min", k);
        start(1); ShowWindow(b, SW_SHOWNA); EnableWindow(b, FALSE); how = k; SetActiveWindow(b); done("disabled", k);
        start(1); how = k; SetActiveWindow(b); done("hidden", k);
        start(1); ShowWindow(b, SW_SHOWNA); SetFocus(NULL); how = k; SetActiveWindow(b); done("from_none", k);
        start(1); ShowWindow(b, SW_SHOWNA); how = k; SetActiveWindow(b); on = 0; SetFocus(NULL); on = 1; SetActiveWindow(b); done("again", k);
        start(1); ShowWindow(b, SW_SHOWNA); how = k; SetActiveWindow(b); on = 0; SetFocus(bc); SetActiveWindow(a); on = 1; line[0] = 0; SetActiveWindow(b); done("back", k);
    }
    /* SetFocus 给一个收不了键盘的：答什么、错误码、焦点去了哪 */
    for (k = 0; k < 14; k++) {
        HWND to, r; DWORD e; char s[64]; start(1); if (k / 2 != 5) ShowWindow(b, SW_SHOWNA); to = k & 1 ? bc : b;
        switch (k / 2) {
        case 1: EnableWindow(b, FALSE); break;
        case 2: EnableWindow(to, FALSE); break;
        case 3: ShowWindow(b, SW_SHOWMINNOACTIVE); break;
        case 4: how = EAT_OTHER; break;
        case 6: EnableWindow(ac, FALSE); to = k & 1 ? ac : a; SetFocus(a); break;
        }
        line[0] = 0; SetLastError(0xdead); r = SetFocus(to); e = GetLastError(); snprintf(s, sizeof s, "ret=%s err=%lx ", who(r), e); add(s); done("setfocus", k);
    }
    for (k = PASS; k <= PASS_CHILD; k++) {
        behind(k, 0, "behind"); behind(k, 1, "behind_active");
        start(1); both = 1; ShowWindow(b, SW_SHOWNA); how = k; SetActiveWindow(b); done("both", k); both = 0;
        start(1); both = 1; ShowWindow(b, SW_SHOWNA); SetActiveWindow(b); line[0] = 0; how = k; SetActiveWindow(a); SetFocus(ac); SetActiveWindow(b); done("both_back", k); both = 0;
    }
    two(); printf("Activating/END\tok\n"); return 0;
}
