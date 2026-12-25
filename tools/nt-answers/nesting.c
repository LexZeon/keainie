/* SPDX-License-Identifier: MIT
 * 窗口过程一层套一层（文档没写的上限）：每一种在消息里再做一次会引来同一条消息的事，直到收不到为止。每一行：最多套几层、
 * 那时栈上一共有几个窗口过程、到顶那次调用还收到了哪几条、答什么、错误码、事情本身做没做成。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
enum { K_SIZE, K_ENABLE, K_STYLE, K_MIXED, K_CHANGED, K_CHANGING, K_SCROLL, K_SENT, K_HOOKED, K_POSTED, K_CREATED, K_FOCUS, K_SHOWN, K_TEXT, K_IN_HOOK, K_BOTH, K_MOVED, K_MONITOR, K_MONITOR_IN, ENDED_KINDS };
static const char *names[] = {"size", "enable", "style", "mixed", "changed", "changing", "scroll", "sent", "hooked", "posted", "created", "focus", "shown", "text", "in_hook", "both", "moved", "monitor", "monitor_in"};
enum { MOST = 120 };
static int kind = -1, depth, deepest, frames, frames_most, topped, noting; static long top_ret; static DWORD top_err; static char seen[600], state[80]; static HWND w, other, top; static HWND made[MOST + 4];
static void note(UINT m) { char s[16]; if (noting && strlen(seen) < 500) { snprintf(s, sizeof s, "%x ", m); strcat(seen, s); } }
static UINT waits(void)
{
    switch (kind) { case K_SIZE: case K_SCROLL: return WM_SIZE; case K_ENABLE: return WM_ENABLE; case K_MIXED: return WM_ENABLE; case K_STYLE: return WM_STYLECHANGED; case K_CHANGED: return WM_WINDOWPOSCHANGED;
    case K_CHANGING: return WM_WINDOWPOSCHANGING; case K_SENT: case K_HOOKED: case K_POSTED: return WM_USER; case K_CREATED: return WM_CREATE; case K_FOCUS: return WM_SETFOCUS; case K_MOVED: return WM_MOVE; case K_BOTH: case K_MONITOR_IN: return WM_ENABLE; case K_SHOWN: return WM_SHOWWINDOW; case K_TEXT: return WM_SETTEXT; }
    return 0;
}
static BOOL CALLBACK monitor(HMONITOR m, HDC dc, LPRECT rect, LPARAM lp);
static long act(HWND h)
{
    MSG m;
    switch (kind) {
    case K_SIZE: case K_CHANGED: case K_CHANGING: return SetWindowPos(h, NULL, 0, 0, 100 + depth, 50, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    case K_ENABLE: return EnableWindow(h, depth & 1);
    case K_MIXED: return (long)SendMessageW(h, WM_USER + 1, 0, 0);
    case K_STYLE: return SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) ^ 1) != 0;
    case K_SCROLL: return ShowScrollBar(h, SB_VERT, !(GetWindowLongW(h, GWL_STYLE) & WS_VSCROLL));
    case K_SENT: case K_HOOKED: return (long)SendMessageW(h, WM_USER, 0, 0);
    case K_POSTED: PostMessageW(h, WM_USER, 0, 0); if (PeekMessageW(&m, h, WM_USER, WM_USER, PM_REMOVE)) DispatchMessageW(&m); return 7;
    case K_CREATED: made[depth] = CreateWindowExW(0, L"nesting", L"", WS_CHILD, 0, 0, 10, 10, w, NULL, GetModuleHandleW(NULL), NULL); return made[depth] != NULL;
    case K_FOCUS: return SetFocus(GetFocus() == w ? other : w) != NULL;
    case K_IN_HOOK: case K_BOTH: return EnableWindow(w, depth & 1);
    case K_MONITOR: return EnumDisplayMonitors(NULL, NULL, monitor, 0);
    case K_MONITOR_IN: return depth & 1 ? EnumDisplayMonitors(NULL, NULL, monitor, 0) : EnableWindow(w, depth & 2);
    case K_MOVED: return MoveWindow(h, depth + 1, 0, 50, 50, FALSE);
    case K_SHOWN: return ShowWindow(h, IsWindowVisible(h) ? SW_HIDE : SW_SHOWNA) != 0;
    case K_TEXT: return SetWindowTextW(h, depth & 1 ? L"x" : L"yy");
    }
    return 0;
}
static void tell(HWND h)
{
    RECT r; GetWindowRect(h, &r);
    snprintf(state, sizeof state, "width=%ld enabled=%d style1=%ld visible=%d text=%d focus=%d", r.right - r.left, IsWindowEnabled(h), GetWindowLongW(h, GWL_STYLE) & 1, IsWindowVisible(h), GetWindowTextLengthW(h), GetFocus() == h); noting = 0;
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM wp, LPARAM lp)
{
    LRESULT r = 0; int was; long got;
    if (kind < 0) return DefWindowProcW(h, m, wp, lp);
    if (topped) return DefWindowProcW(h, m, wp, lp);
    note(m); frames++; if (frames > frames_most) frames_most = frames;
    if (kind == K_MIXED && m == WM_USER + 1) r = EnableWindow(h, depth & 1);
    else if (m == waits() && depth < MOST && !topped) {
        if (kind == K_CHANGING) DefWindowProcW(h, m, wp, lp);
        depth++; deepest = depth; was = depth; SetLastError(0xdead); seen[0] = 0; noting = 1; got = act(h);
        if (deepest == was && !topped) { topped = 1; top_err = GetLastError(); top_ret = got; tell(h); }
        depth--;
    } else r = DefWindowProcW(h, m, wp, lp);
    frames--; return r;
}
/* 钩子、枚举显示器的回调里再来一次：和窗口过程记在同一本账上 */
static void again(HWND h)
{
    int was; long got;
    depth++; deepest = depth; was = depth; frames++; if (frames > frames_most) frames_most = frames;
    SetLastError(0xdead); got = act(h); if (deepest == was && !topped) { topped = 1; top_err = GetLastError(); top_ret = got; tell(w); }
    depth--; frames--;
}
static LRESULT CALLBACK hook(int c, WPARAM a, LPARAM b)
{
    if (c >= 0 && (kind == K_IN_HOOK || (kind == K_BOTH && !(depth & 1))) && ((CWPSTRUCT *)b)->message == WM_ENABLE && depth < MOST && !topped) again(w);
    return CallNextHookEx(NULL, c, a, b);
}
static BOOL CALLBACK monitor(HMONITOR m, HDC dc, LPRECT rect, LPARAM lp)
{
    (void)m; (void)dc; (void)rect; (void)lp; if (depth < MOST && !topped) again(w); return TRUE;
}
int main(void)
{
    WNDCLASSW c; int k; HHOOK hk; MSG m; memset(&c, 0, sizeof c); c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"nesting"; RegisterClassW(&c);
    for (k = 0; k < ENDED_KINDS; k++) {
        top = CreateWindowExW(0, L"nesting", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 10, 10, 400, 300, NULL, NULL, GetModuleHandleW(NULL), NULL);
        w = CreateWindowExW(0, L"nesting", L"", WS_CHILD | WS_VISIBLE, 0, 0, 200, 100, top, NULL, GetModuleHandleW(NULL), NULL);
        other = CreateWindowExW(0, L"nesting", L"", WS_CHILD | WS_VISIBLE, 0, 0, 200, 100, top, NULL, GetModuleHandleW(NULL), NULL);
        SetFocus(other); while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        depth = deepest = frames = frames_most = topped = noting = 0; seen[0] = state[0] = 0; top_ret = -1; top_err = 0; hk = k == K_HOOKED || k == K_IN_HOOK || k == K_BOTH ? SetWindowsHookExW(WH_CALLWNDPROC, hook, NULL, GetCurrentThreadId()) : NULL;
        kind = k; act(w); kind = -1; if (hk) UnhookWindowsHookEx(hk);
        printf("Nesting/%s\tdeepest=%d frames=%d seen=[%s] ret=%ld err=%lx %s\n", names[k], deepest, frames_most, seen, top_ret, top_err, state); fflush(stdout); DestroyWindow(top);
    }
    printf("Nesting/END\tok\n"); return 0;
}
