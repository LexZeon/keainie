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
    printf("NestEnd/END\tok\n"); return 0;
}
