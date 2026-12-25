/* SPDX-License-Identifier: MIT
 * 窗口过程里又动了同一件事（文档「DestroyWindow」「SetFocus」没说）：销毁到一半再 DestroyWindow 自己，
 * 失去焦点的时候把焦点要回来、给别人。每行 Again/<题>\t<答案>；消息写成 窗口:消息，事件写成 e窗口:事件。库：-luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND top, a, b, c;
static char logs[6000];
static int used, asked, destroyed;
/* 在 a（when_top 时是 b 那个顶层窗口）收到哪条消息时做什么 */
static UINT at;
static int act, depth;
enum { NONE, DESTROY, BACK, THIRD, NOBODY, SAME, DESTROY_AFTER, NEW_GONE };

static const char *who(HWND w) { return !w ? "0" : w == top ? "t" : w == a ? "a" : w == b ? "b" : w == c ? "c" : "?"; }
#define LOG(...) (used < 5800 ? (void)(used += sprintf(logs + used, __VA_ARGS__)) : (void)0)

static void CALLBACK event(HWINEVENTHOOK h, DWORD e, HWND w, LONG obj, LONG child, DWORD tid, DWORD time)
{
    (void)h, (void)tid, (void)time;
    if (e == EVENT_OBJECT_FOCUS) LOG(" e%s:focus", who(w));
    if (e == EVENT_OBJECT_DESTROY && obj == OBJID_WINDOW && !child) { destroyed += w == a; LOG(" e%s:gone", who(w)); }
}
static LRESULT CALLBACK cbt(int code, WPARAM w, LPARAM l)
{
    if (code == HCBT_DESTROYWND) { asked += (HWND)w == a; LOG(" h%s:destroy", who((HWND)w)); }
    if (code == HCBT_SETFOCUS) LOG(" h%s:focus", who((HWND)w));
    return CallNextHookEx(NULL, code, w, l);
}
static void again(HWND w)
{
    int r;
    if (depth) return;
    depth = 1;
    if (act == DESTROY || act == DESTROY_AFTER) {
        LOG(" {");
        r = DestroyWindow(w);
        LOG(" }=%d,%d", r, IsWindow(w));
    }
    if (act == NEW_GONE) { LOG(" {"); r = DestroyWindow(b); LOG(" }=%d,%s", r, who(GetFocus())); b = NULL; }
    if (act == BACK) { LOG(" {"); r = SetFocus(w) != NULL; LOG(" }=%d,%s", r, who(GetFocus())); }
    if (act == THIRD) { LOG(" {"); r = SetFocus(c) != NULL; LOG(" }=%d,%s", r, who(GetFocus())); }
    if (act == NOBODY) { LOG(" {"); r = SetFocus(NULL) != NULL; LOG(" }=%d,%s", r, who(GetFocus())); }
    if (act == SAME) { LOG(" {"); r = SetFocus(b) != NULL; LOG(" }=%d,%s", r, who(GetFocus())); }
}
static int listed(UINT m)
{
    return m == WM_SETFOCUS || m == WM_KILLFOCUS || m == WM_SHOWWINDOW || m == WM_DESTROY || m == WM_NCDESTROY || m == WM_WINDOWPOSCHANGED || m == 0x90 || m == WM_IME_SETCONTEXT || m == WM_ACTIVATE;
}
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM x, LPARAM y)
{
    LRESULT r;
    if (listed(m)) { if (m == WM_IME_SETCONTEXT || m == WM_ACTIVATE) LOG(" %s:%04x(%d)", who(w), m, (int)LOWORD(x)); else LOG(" %s:%04x", who(w), m); }
    if (m == at && w == a && act && act != DESTROY_AFTER) again(w);
    r = DefWindowProcW(w, m, x, y);
    if (m == at && w == a && act == DESTROY_AFTER) again(w);
    return r;
}
static HWND make(HWND parent, DWORD style, int x, int y, int cx, int cy)
{
    return CreateWindowExW(0, L"KeainieAgain", L"f", style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
}
static void begin(const char *name)
{
    at = 0, act = NONE, depth = 0;
    b = make(top, WS_CHILD | WS_VISIBLE, 0, 50, 40, 40);
    c = make(top, WS_CHILD | WS_VISIBLE, 0, 100, 40, 40);
    printf("Again/%s\t", name);
}
static void go(UINT message, int what) { at = message, act = what, depth = asked = destroyed = used = 0, logs[0] = 0; }
static void end(void)
{
    printf("%s focus=%s active=%s\n", used ? logs + 1 : "-", who(GetFocus()), who(GetActiveWindow()));
    fflush(stdout);
    act = NONE;
    if (IsWindow(a)) DestroyWindow(a);
    if (b) DestroyWindow(b);
    if (c) DestroyWindow(c);
    a = b = c = NULL;
}

/* 输入框的老写法：父窗口在 EN_KILLFOCUS 里把输入框毁了 */
static WNDPROC edit_proc;
static int late;
static LRESULT CALLBACK sub(HWND w, UINT m, WPARAM x, LPARAM y)
{
    if (m == WM_NCDESTROY) LOG(" ncdestroy");
    if (m == WM_DESTROY) LOG(" destroy");
    if (!IsWindow(w)) late++;
    return CallWindowProcW(edit_proc, w, m, x, y);
}
static LRESULT CALLBACK holder(HWND w, UINT m, WPARAM x, LPARAM y)
{
    if (m == WM_COMMAND && HIWORD(x) == EN_KILLFOCUS && act) {
        int r;
        act = NONE;
        LOG(" {"), r = DestroyWindow((HWND)y), LOG(" }=%d,%d", r, IsWindow((HWND)y));
        used += sprintf(logs + used, " after:");
        return 0;
    }
    return DefWindowProcW(w, m, x, y);
}

int main(void)
{
    static const UINT when[] = {0x90, WM_SHOWWINDOW, WM_WINDOWPOSCHANGED, WM_KILLFOCUS, WM_DESTROY, WM_NCDESTROY};
    static const char *acts[] = {"", "destroy", "back", "third", "nobody", "same"};
    WNDCLASSW wc;
    HWINEVENTHOOK h;
    HHOOK hook;
    char name[60];
    int i, k, r;
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = proc, wc.hInstance = GetModuleHandleW(NULL), wc.lpszClassName = L"KeainieAgain";
    RegisterClassW(&wc);
    wc.lpfnWndProc = holder, wc.lpszClassName = L"KeainieAgainHolder";
    RegisterClassW(&wc);
    top = make(NULL, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 300, 250);
    SetForegroundWindow(top);
    h = SetWinEventHook(EVENT_MIN, EVENT_MAX, GetModuleHandleW(NULL), event, GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_INCONTEXT);
    hook = SetWindowsHookExW(WH_CBT, cbt, NULL, GetCurrentThreadId());
    /* 0：有焦点的子窗口，1：没焦点的子窗口，2：有窗口归它的顶层窗口，3：带着孩子的子窗口 */
    for (k = 0; k < 4; k++)
        for (i = 0; i < 6; i++) {
            sprintf(name, "destroy_%d_%04x", k, when[i]);
            begin(name);
            if (k == 2) a = make(NULL, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 150, 120, 90);
            else a = make(top, WS_CHILD | WS_VISIBLE, 0, 0, 40, 40);
            if (k == 0) SetFocus(a);
            if (k == 1) SetFocus(b);
            if (k == 2) { DestroyWindow(b), b = make(a, WS_POPUP | WS_VISIBLE, 210, 160, 20, 20); SetForegroundWindow(a); SetFocus(a); }
            if (k == 3) { DestroyWindow(b), b = make(a, WS_CHILD | WS_VISIBLE, 5, 5, 10, 10); SetFocus(b); }
            go(when[i], DESTROY);
            r = DestroyWindow(a);
            LOG(" =%d,%d asked=%d gone=%d", r, IsWindow(a), asked, destroyed);
            if (k >= 2 && !IsWindow(b)) b = NULL;
            end();
        }
    begin("destroy_after"), a = make(top, WS_CHILD | WS_VISIBLE, 0, 0, 40, 40), SetFocus(a), go(WM_DESTROY, DESTROY_AFTER), r = DestroyWindow(a), LOG(" =%d,%d", r, IsWindow(a)), end();
    for (k = BACK; k <= SAME; k++) {
        sprintf(name, "focus_%s", acts[k]);
        begin(name), a = make(top, WS_CHILD | WS_VISIBLE, 0, 0, 40, 40), SetFocus(a), go(WM_KILLFOCUS, k), r = SetFocus(b) != NULL, LOG(" =%d", r), end();
        sprintf(name, "focus_none_%s", acts[k]);
        begin(name), a = make(top, WS_CHILD | WS_VISIBLE, 0, 0, 40, 40), SetFocus(a), go(WM_KILLFOCUS, k), r = SetFocus(NULL) != NULL, LOG(" =%d", r), end();
        sprintf(name, "focus_hide_%s", acts[k]);
        begin(name), a = make(top, WS_CHILD | WS_VISIBLE, 0, 0, 40, 40), SetFocus(a), go(WM_KILLFOCUS, k), r = ShowWindow(a, SW_HIDE), LOG(" =%d", r), end();
        sprintf(name, "focus_ime_%s", acts[k]);
        begin(name), a = make(top, WS_CHILD | WS_VISIBLE, 0, 0, 40, 40), SetFocus(a), go(WM_IME_SETCONTEXT, k), r = SetFocus(b) != NULL, LOG(" =%d", r), end();
    }
    /* 新的那个收 WM_IME_SETCONTEXT(1)、WM_SETFOCUS 的时候又换 */
    for (k = BACK; k <= SAME; k++)
        for (i = 0; i < 2; i++) {
            if (k == BACK) continue;
            sprintf(name, "focus_new_%s_%s", i ? "set" : "ime", acts[k]);
            begin(name), a = make(top, WS_CHILD | WS_VISIBLE, 0, 0, 40, 40), SetFocus(b), go(i ? WM_SETFOCUS : WM_IME_SETCONTEXT, k), r = SetFocus(a) != NULL, LOG(" =%d", r), end();
        }
    /* 失去焦点的时候新的那个没了 */
    begin("focus_new_gone"), a = make(top, WS_CHILD | WS_VISIBLE, 0, 0, 40, 40), SetFocus(a), go(WM_KILLFOCUS, NEW_GONE), r = SetFocus(b) != NULL, LOG(" =%d", r), end();
    UnhookWindowsHookEx(hook), UnhookWinEvent(h);
    /* 两个输入框：插入符归谁 */
    for (k = 0; k < 2; k++) {
        GUITHREADINFO g;
        HWND p = CreateWindowExW(0, L"KeainieAgainHolder", L"p", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 300, 250, NULL, NULL, GetModuleHandleW(NULL), NULL);
        a = CreateWindowExW(0, L"Edit", L"one", WS_CHILD | WS_VISIBLE, 0, 0, 90, 20, p, NULL, NULL, NULL);
        b = CreateWindowExW(0, L"Edit", L"two", WS_CHILD | WS_VISIBLE, 0, 30, 90, 20, p, NULL, NULL, NULL);
        SetForegroundWindow(p), SetFocus(a);
        edit_proc = (WNDPROC)SetWindowLongPtrW(a, GWLP_WNDPROC, (LONG_PTR)sub);
        used = late = 0, logs[0] = 0, act = DESTROY;
        printf("Again/edit_%s\t", k ? "focus_moves" : "destroy");
        r = k ? SetFocus(b) != NULL : DestroyWindow(a);
        memset(&g, 0, sizeof g), g.cbSize = sizeof g, GetGUIThreadInfo(GetCurrentThreadId(), &g);
        printf("%s =%d there=%d late=%d focus=%s caret=%s\n", logs + 1, r, IsWindow(a), late, who(GetFocus()), who(g.hwndCaret));
        fflush(stdout);
        DestroyWindow(p);
    }
    printf("Again/END\tok\n");
    return 0;
}
