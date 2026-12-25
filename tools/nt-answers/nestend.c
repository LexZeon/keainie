/* SPDX-License-Identifier: MIT
 * 窗口过程收到「正在销毁」「焦点走了」这些时不加判断地再做一次（nesting.c 没问的几种）：最多套几层、答什么、窗口最后还在不在。
 * 依据文档「DestroyWindow」「WM_DESTROY」「WM_NCDESTROY」「SetFocus」「SendMessageTimeout」。库：-luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
enum { DESTROY, NCDESTROY, DESTROY_CHILD, KILLFOCUS, KILLFOCUS_BOTH, TIMEOUT, CLOSE, KINDS };
static const char *names[] = {"destroy", "ncdestroy", "destroy_child", "killfocus", "killfocus_both", "timeout", "close"};
enum { MOST = 60 };
static int kind = -1, depth, deepest, destroys, ncdestroys; static HWND w, other;
static UINT waits(void)
{
    static const UINT all[] = {WM_DESTROY, WM_NCDESTROY, WM_DESTROY, WM_KILLFOCUS, WM_KILLFOCUS, WM_USER, WM_CLOSE};
    return kind < 0 ? 0 : all[kind];
}
static long act(HWND h)
{
    DWORD_PTR got = 0;
    switch (kind) {
    case DESTROY: case NCDESTROY: case DESTROY_CHILD: return DestroyWindow(h);
    case KILLFOCUS: case KILLFOCUS_BOTH: return SetFocus(h) != NULL;
    case TIMEOUT: return SendMessageTimeoutW(h, WM_USER, 0, 0, SMTO_NORMAL, 5000, &got) != 0;
    case CLOSE: return (long)SendMessageW(h, WM_CLOSE, 0, 0);
    }
    return 0;
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM wp, LPARAM lp)
{
    if (kind >= 0 && h == w) { destroys += m == WM_DESTROY; ncdestroys += m == WM_NCDESTROY; }
    if (m && m == waits() && (h == w || (kind == KILLFOCUS_BOTH && h == other)) && depth < MOST) {
        depth++; if (depth > deepest) deepest = depth;
        act(h);
        depth--;
        return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}
/* 一扇毁下一扇、一扇在 WM_CREATE 里建下一扇、带时限地发给下一扇：层数是按线程算还是按窗口算，到顶的那一次答什么 */
enum { MANY = 45 };
enum { CHAIN_DESTROY, CHAIN_CREATE, CHAIN_TIMEOUT, CHAINS };
static const char *chains[] = {"chain_destroy", "chain_create", "chain_timeout"};
static HWND row[MANY + 1]; static int chain, at, got_message; static long last_ret; static DWORD last_err; static DWORD_PTR last_got;
static void next(void)
{
    int me = ++at; DWORD_PTR got = 77; long ret = 0;
    if (me >= MANY) return;
    SetLastError(0xdead);
    if (chain == CHAIN_DESTROY) ret = DestroyWindow(row[me]);
    if (chain == CHAIN_CREATE) ret = (row[me] = CreateWindowExW(0, L"chain", L"", WS_POPUP, 0, 0, 10, 10, NULL, NULL, GetModuleHandleW(NULL), NULL)) != NULL;
    if (chain == CHAIN_TIMEOUT) ret = SendMessageTimeoutW(row[me], WM_USER, 0, 0, SMTO_NORMAL, 5000, &got) != 0;
    if (at == me) { at = MANY; last_ret = ret; last_err = GetLastError(); last_got = got; } /* 没人收到：到顶了 */
}
static LRESULT CALLBACK chained(HWND h, UINT m, WPARAM wp, LPARAM lp)
{
    static const UINT all[] = {WM_DESTROY, WM_CREATE, WM_USER};
    if (chain >= 0 && m == all[chain]) { got_message++; next(); return chain == CHAIN_TIMEOUT ? 5 : 0; }
    return DefWindowProcW(h, m, wp, lp);
}
static void one_after_another(void)
{
    WNDCLASSW c; int i, left;
    memset(&c, 0, sizeof c); c.lpfnWndProc = chained; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"chain"; RegisterClassW(&c);
    for (int k = 0; k < CHAINS; k++) {
        chain = -1; memset(row, 0, sizeof row);
        for (i = 0; i < MANY && k != CHAIN_CREATE; i++) row[i] = CreateWindowExW(0, L"chain", L"", WS_POPUP, 0, 0, 10, 10, NULL, NULL, c.hInstance, NULL);
        got_message = 0; last_ret = -1; last_err = 0; last_got = 0; at = -1; chain = k;
        next();
        for (chain = -1, i = left = 0; i < MANY; i++) left += IsWindow(row[i]);
        printf("NestEnd/%s\tmessages=%d windows_left=%d top_ret=%ld top_err=%lx top_result=%ld\n", chains[k], got_message, left, last_ret, last_err, (long)last_got); fflush(stdout);
        for (i = 0; i < MANY; i++) if (row[i]) DestroyWindow(row[i]);
    }
}
int main(void)
{
    WNDCLASSW c; int k; MSG m; long ret;
    memset(&c, 0, sizeof c); c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"nestend"; RegisterClassW(&c);
    for (k = 0; k < KINDS; k++) {
        HWND top = CreateWindowExW(0, L"nestend", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 10, 10, 400, 300, NULL, NULL, c.hInstance, NULL);
        w = k == DESTROY || k == NCDESTROY ? top : CreateWindowExW(0, L"nestend", L"", WS_CHILD | WS_VISIBLE, 0, 0, 200, 100, top, NULL, c.hInstance, NULL);
        other = k == KILLFOCUS || k == KILLFOCUS_BOTH ? CreateWindowExW(0, L"nestend", L"", WS_CHILD | WS_VISIBLE, 0, 0, 200, 100, top, NULL, c.hInstance, NULL) : NULL;
        SetFocus(w); while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        depth = deepest = destroys = ncdestroys = 0; kind = k;
        ret = k == KILLFOCUS || k == KILLFOCUS_BOTH ? SetFocus(other) != NULL : act(w); kind = -1;
        printf("NestEnd/%s\tret=%ld deepest=%d destroys=%d ncdestroys=%d is_window=%d focus=%d\n", names[k], ret, deepest, destroys, ncdestroys, IsWindow(w), k == KILLFOCUS ? GetFocus() == w : -1); fflush(stdout);
        DestroyWindow(top); while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    }
    one_after_another();
    printf("NestEnd/END\tok\n"); return 0;
}
