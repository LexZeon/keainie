/* SPDX-License-Identifier: MIT
 * 两个进程的窗口在一张桌面上（文档「SetWindowPos」「Window Features」的 Z-Order、「IsWindow」「TerminateProcess」）：
 *   rise   后台的进程轮流把自己的两扇提到最上面六十回：盖不盖得过前台那扇
 *   msg    有一扇置顶的消息窗口、别的桌面上的置顶窗口：不置顶的照样提得到最上面
 *   crowd  后台的进程好些扇在别的进程最下面那扇下面一扇跟一扇，再送一扇到最下面、摆一扇到它下面、把头一扇送到最下面：从上往下是谁
 *   after  摆到别的进程的窗口下面、别的进程的摆到自己的下面；没了的句柄
 *   dead   进程强行结束、等到它没了，马上问它的窗口
 *   busy   那边不停改自己的窗口，这边不停问：一回也不该说没有
 *   reuse  同一格开关很多回以后进程没了，下一个进程的窗口和它的旧句柄不一样
 * 不给参数就一样样接着问。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { volatile LONG op, answer, stop; HWND w[32]; INT64 a[4], r; DWORD e; } SHARED;
static SHARED *s; static HANDLE go, done, process; static HINSTANCE inst;
enum { NEW, FRONT, LIFT, POS, OTHER, SPIN, NUDGE, CHURN, LEAVE };

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }
static HWND make(DWORD ex, HWND parent, int show)
{
    HWND h = CreateWindowExW(ex, L"OrderWindow", L"", WS_OVERLAPPEDWINDOW, 60, 60, 200, 150, parent, NULL, inst, NULL);
    if (show) ShowWindow(h, show);
    return h;
}
static void pump(DWORD ms)
{
    DWORD until = GetTickCount() + ms; MSG m;
    for (;;) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        int left = (int)(until - GetTickCount()); if (left <= 0) return;
        MsgWaitForMultipleObjects(0, NULL, FALSE, left, QS_ALLINPUT);
    }
}
static int child(void)
{
    for (;;) {
        MSG m;
        if (MsgWaitForMultipleObjects(1, &go, FALSE, INFINITE, QS_ALLINPUT) != WAIT_OBJECT_0) {
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
            continue;
        }
        SetLastError(777);
        switch (s->op) {
        case NEW: s->w[s->a[0]] = make((DWORD)s->a[1], (HWND)(INT_PTR)s->a[2], (int)s->a[3]); break;
        case FRONT: s->r = SetForegroundWindow(s->w[s->a[0]]); break;
        case LIFT: s->r = s->a[1] ? BringWindowToTop(s->w[s->a[0]]) : SetWindowPos(s->w[s->a[0]], HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); break;
        case POS: s->r = SetWindowPos((HWND)(INT_PTR)s->a[0], (HWND)(INT_PTR)s->a[1], 33, 44, 155, 166, (UINT)s->a[2]); break;
        case OTHER: { HDESK d = CreateDesktopW(L"order-other", NULL, NULL, 0, GENERIC_ALL, NULL); s->r = d && SetThreadDesktop(d); s->w[s->a[0]] = make(WS_EX_TOPMOST, NULL, SW_SHOWNA); break; }
        /* 不停改，直到叫停：SPIN 是改记着的一个数，NUDGE 是每毫秒挪一下 */
        case SPIN: SetEvent(done); for (LONG_PTR i = 0; !s->stop; i++) SetWindowLongPtrW(s->w[0], GWLP_USERDATA, i); continue;
        case NUDGE: SetEvent(done); for (int i = 0; !s->stop; i++) { SetWindowPos(s->w[0], NULL, 60 + i % 50, 60, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); pump(1); } continue;
        /* 开了又关 a[0] 回，留下最后一扇 */
        case CHURN: for (int i = 1; i < s->a[0]; i++) DestroyWindow(make(0, NULL, 0)); s->w[0] = make(0, NULL, 0); break;
        case LEAVE: SetEvent(done); return 0;
        }
        s->e = GetLastError(); SetEvent(done);
    }
}
static INT64 ask(int op, INT64 a, INT64 b, INT64 c, INT64 d)
{
    HANDLE both[2] = { done, process }; MSG m;
    s->op = op; s->a[0] = a; s->a[1] = b; s->a[2] = c; s->a[3] = d; SetEvent(go);
    for (;;) {
        DWORD w = MsgWaitForMultipleObjects(2, both, FALSE, 20000, QS_ALLINPUT);
        if (w == WAIT_OBJECT_0 || w == WAIT_OBJECT_0 + 1) return s->r;
        if (w == WAIT_TIMEOUT) { printf("ORD/ 没答\n"); fflush(stdout); return -9; }
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    }
}
static void open_child(void)
{
    char path[300], line[600]; STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; GetModuleFileNameA(NULL, path, sizeof(path));
    snprintf(line, sizeof(line), "\"%s\" child %lu", path, GetCurrentProcessId());
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { printf("ORD/ 开不起来\n"); return; }
    CloseHandle(pi.hThread); process = pi.hProcess; WaitForSingleObject(done, 20000);
}
static void close_child(void) { TerminateProcess(process, 9); WaitForSingleObject(process, 5000); CloseHandle(process); }
/* 从上往下数，h 排在第几；看不见的（输入法的那些）不算 */
static int rank(HWND h) { int i = 0; for (HWND w = GetTopWindow(NULL); w; w = GetWindow(w, GW_HWNDNEXT)) { if (w == h) return i; i += IsWindowVisible(w); } return -1; }
static const char *place(HWND a, HWND b) { int x = rank(a), y = rank(b); return x < 0 || y < 0 ? "no" : x < y ? "over" : x == y + 1 ? "just under" : "under"; }

static void rise(int how, int came)
{
    HWND p = make(0, NULL, SW_SHOW); int first = 0, over = 0; SetForegroundWindow(p); pump(100);
    open_child(); ask(NEW, 0, 0, 0, came ? SW_SHOW : SW_SHOWNA); ask(NEW, 1, 0, 0, SW_SHOWNA);
    if (came) { ask(FRONT, 0, 0, 0, 0); pump(200); }
    SetForegroundWindow(p); pump(300);
    for (int i = 1; i <= 60; i++) { ask(LIFT, i & 1, how, 0, 0); if (rank(s->w[i & 1]) < rank(p)) { over++; if (!first) first = i; } }
    printf("ORD/rise how %d came %d over %d first %d front %d\n", how, came, over, first, GetForegroundWindow() == p); fflush(stdout);
    /* 自己人里头一个的次序对不对：最后提的那扇在另一扇上面 */
    printf("ORD/rise how %d came %d last %s\n", how, came, place(s->w[0], s->w[1])); fflush(stdout);
    close_child(); DestroyWindow(p);
}
static void msg(int kind)
{
    HWND m = NULL, a = make(0, NULL, SW_SHOWNA), b = make(0, NULL, SW_SHOWNA); open_child();
    if (kind == 1) ask(NEW, 0, WS_EX_TOPMOST, (INT_PTR)HWND_MESSAGE, 0);
    if (kind == 2) ask(OTHER, 0, 0, 0, 0);
    if (kind == 3) m = make(WS_EX_TOPMOST, HWND_MESSAGE, 0);
    if (kind == 4) ask(NEW, 0, WS_EX_TOPMOST, 0, SW_SHOWNA);
    UINT f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    BOOL x = SetWindowPos(b, HWND_TOP, 0, 0, 0, 0, f), y = SetWindowPos(a, HWND_TOP, 0, 0, 0, 0, f);
    printf("ORD/msg %d top %d %d a %s b", kind, x, y, place(a, b));
    x = SetWindowPos(b, HWND_TOPMOST, 0, 0, 0, 0, f); y = SetWindowPos(b, HWND_NOTOPMOST, 0, 0, 0, 0, f);
    printf(", notopmost %d %d b %s a\n", x, y, place(b, a)); fflush(stdout);
    close_child(); DestroyWindow(a); DestroyWindow(b); if (m) DestroyWindow(m);
}
static void walk(const char *what, int n, HWND p)
{
    printf("ORD/crowd %d %s:", n, what);
    for (HWND w = GetTopWindow(NULL); w; w = GetWindow(w, GW_HWNDNEXT)) { if (w == p) printf(" theirs"); for (int i = 0; i < n + 2; i++) if (w == s->w[i]) printf(" %d", i); }
    printf("\n"); fflush(stdout);
}
static void crowd(int n)
{
    HWND p = make(0, NULL, SW_SHOW); UINT f = SWP_NOACTIVATE; memset(s->w, 0, sizeof(s->w)); open_child();
    /* 那扇先从上面送到最下面：别的都在它下面排 */
    HWND q = make(0, NULL, SW_SHOWNA); SetWindowPos(p, HWND_TOP, 0, 0, 0, 0, f | SWP_NOMOVE | SWP_NOSIZE); SetWindowPos(p, HWND_BOTTOM, 0, 0, 0, 0, f | SWP_NOMOVE | SWP_NOSIZE); DestroyWindow(q);
    for (int i = 0; i < n; i++) ask(NEW, i, 0, 0, SW_SHOWNA);
    /* 末一扇先到那扇下面，别的一扇跟一扇插在中间 */
    ask(POS, (INT_PTR)s->w[n - 1], (INT_PTR)p, f, 0); for (int i = 0; i < n - 1; i++) ask(POS, (INT_PTR)s->w[i], (INT_PTR)(i ? s->w[i - 1] : p), f, 0);
    walk("after", n, p);
    ask(NEW, n, 0, 0, SW_SHOWNA); ask(POS, (INT_PTR)s->w[n], (INT_PTR)HWND_BOTTOM, f, 0); walk("bottom", n, p);
    ask(NEW, n + 1, 0, 0, SW_SHOWNA); ask(POS, (INT_PTR)s->w[n + 1], (INT_PTR)s->w[n], f, 0); walk("under it", n, p);
    ask(POS, (INT_PTR)s->w[0], (INT_PTR)HWND_BOTTOM, f, 0); walk("first to bottom", n, p);
    close_child(); DestroyWindow(p);
}
static void show_after(const char *what, INT64 r, DWORD e, HWND moved, HWND under)
{
    RECT q = { 0 }; GetWindowRect(moved, &q);
    printf("ORD/after %s %d e=%lu at %ld,%ld %ldx%ld %s\n", what, (int)r, e, q.left, q.top, q.right - q.left, q.bottom - q.top, place(moved, under)); fflush(stdout);
}
static void after(void)
{
    HWND top = make(0, NULL, SW_SHOWNA), p = make(0, NULL, SW_SHOWNA); BOOL b; UINT f = SWP_NOACTIVATE;
    open_child(); ask(NEW, 0, 0, 0, SW_SHOWNA); HWND c = s->w[0];
    SetLastError(777); b = SetWindowPos(p, c, 33, 44, 155, 166, f); show_after("mine under theirs", b, GetLastError(), p, c);
    SetLastError(777); b = SetWindowPos(p, c, 35, 46, 157, 168, f | SWP_NOZORDER); show_after("mine nozorder", b, GetLastError(), p, c);
    SetLastError(777); b = SetWindowPos(c, top, 37, 48, 159, 170, f); show_after("theirs under mine", b, GetLastError(), c, top);
    SetLastError(777); b = SetWindowPos(c, p, 39, 50, 161, 172, f | SWP_NOZORDER); show_after("theirs nozorder", b, GetLastError(), c, top);
    INT64 r = ask(POS, (INT_PTR)c, (INT_PTR)p, f, 0); show_after("theirs by them", r, s->e, c, p);
    HWND gone = make(0, NULL, 0); DestroyWindow(gone);
    SetLastError(777); b = SetWindowPos(p, gone, 1, 2, 163, 174, f); show_after("under gone", b, GetLastError(), p, c);
    SetLastError(777); b = SetWindowPos(p, gone, 1, 2, 163, 174, f | SWP_NOZORDER); show_after("gone nozorder", b, GetLastError(), p, c);
    HDWP d = BeginDeferWindowPos(1); d = DeferWindowPos(d, p, c, 5, 6, 165, 176, f); SetLastError(777); b = EndDeferWindowPos(d); show_after("deferred", b, GetLastError(), p, c);
    close_child(); DestroyWindow(p); DestroyWindow(top);
}
static BOOL CALLBACK look(HWND h, LPARAM l) { if (h == *(HWND *)l) { *(HWND *)l = NULL; return FALSE; } return TRUE; }
static BOOL listed(HWND h) { EnumWindows(look, (LPARAM)&h); return !h; }
static void dead(void)
{
    int is = 0, list = 0, rect = 0, thread = 0, next = 0, front = 0; HWND p = make(0, NULL, SW_SHOW);
    for (int i = 0; i < 10; i++) {
        open_child(); ask(NEW, 0, 0, 0, SW_SHOW); HWND c = s->w[0]; RECT r; pump(i & 1 ? 50 : 0);
        int seen = IsWindow(c) && listed(c) && GetWindowRect(c, &r) && GetWindowThreadProcessId(c, NULL); GetForegroundWindow();
        TerminateProcess(process, 9); WaitForSingleObject(process, 5000);
        is += IsWindow(c); front += GetForegroundWindow() == c; list += listed(c); rect += GetWindowRect(c, &r); thread += GetWindowThreadProcessId(c, NULL) != 0; next += GetWindow(c, GW_HWNDFIRST) != NULL;
        if (!seen) printf("ORD/dead 开着的时候没看见\n");
        CloseHandle(process);
    }
    printf("ORD/dead is %d list %d rect %d thread %d next %d front %d\n", is, list, rect, thread, next, front); fflush(stdout);
    DestroyWindow(p);
}
static void busy(int op)
{
    int is = 0, rect = 0, list = 0, front = 0, set = 0; HWND p = make(0, NULL, SW_SHOW); s->stop = 0;
    open_child(); ask(NEW, 0, 0, 0, SW_SHOW); ask(FRONT, 0, 0, 0, 0); pump(300); HWND c = s->w[0]; RECT r; BOOL came = GetForegroundWindow() == c;
    ask(op, 0, 0, 0, 0);
    for (DWORD until = GetTickCount() + 700; GetTickCount() < until;) for (int i = 0; i < 2000; i++) {
        is += !IsWindow(c); rect += !GetWindowRect(c, &r); if (!(i & 63)) list += !listed(c);
        if (came) { front += GetForegroundWindow() != c; set += !SetForegroundWindow(c); }
    }
    s->stop = 1;
    printf("ORD/busy %d missed is %d rect %d list %d front %d set %d\n", op == NUDGE, is, rect, list, front, set); fflush(stdout);
    close_child(); DestroyWindow(p);
}
static void reuse(int times)
{
    open_child(); ask(CHURN, times, 0, 0, 0); HWND old = s->w[0]; close_child();
    int same = 0; open_child(); for (int i = 1; i < 8; i++) { ask(NEW, 0, 0, 0, 0); same += s->w[0] == old; }
    printf("ORD/reuse %d same %d alive %d\n", times, same, IsWindow(old)); fflush(stdout); close_child();
}

int main(int argc, char **argv)
{
    char base[40], name[3][80]; int isChild = argc > 2; inst = GetModuleHandleW(NULL);
    snprintf(base, sizeof(base), "%lu", isChild ? strtoul(argv[2], NULL, 10) : GetCurrentProcessId());
    snprintf(name[0], 80, "Local\\order-%s", base); snprintf(name[1], 80, "Local\\order-go-%s", base); snprintf(name[2], 80, "Local\\order-done-%s", base);
    HANDLE map = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, sizeof(SHARED), name[0]); s = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    go = CreateEventA(NULL, FALSE, FALSE, name[1]); done = CreateEventA(NULL, FALSE, FALSE, name[2]);
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.hInstance = inst; c.lpszClassName = L"OrderWindow"; RegisterClassW(&c);
    if (isChild) { SetEvent(done); return child(); }
    const char *w = argc > 1 ? argv[1] : "";
#define IS(n) (!*w || !strcmp(w, n))
    if (IS("rise")) for (int how = 0; how < 2; how++) for (int came = 1; came >= 0; came--) rise(how, came);
    if (IS("msg")) for (int k = 0; k < 5; k++) msg(k);
    if (IS("crowd")) { crowd(4); crowd(12); crowd(14); crowd(24); }
    if (IS("after")) after();
    if (IS("dead")) dead();
    if (IS("busy")) { busy(SPIN); busy(NUDGE); }
    if (IS("reuse")) { reuse(10); reuse(65); reuse(200); }
    return 0;
}
