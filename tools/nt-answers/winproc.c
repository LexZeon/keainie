/* SPDX-License-Identifier: MIT
 * 文档「CreateWindowExW」「DestroyWindow」「Window Procedures」「SetThreadDpiAwarenessContext」。
 * 隐藏的父窗口在 WM_CREATE 里建子窗口，再给子窗口发消息，子窗口又问回来。
 * 每次进出各记一行，核对嵌套回调的次序、参数、返回值、线程的 DPI 上下文。
 * 编译加 -luser32。不打地址、句柄和注册消息的动态编号。
 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static const WCHAR name[] = L"NestedWindow";
static HINSTANCE instance;
static HWND parent, child;
static int depth;
static const WCHAR title[] = L"test";

static int dpi(void)
{
    DPI_AWARENESS_CONTEXT now = GetThreadDpiAwarenessContext();
    if (AreDpiAwarenessContextsEqual(now, DPI_AWARENESS_CONTEXT_UNAWARE)) return 1;
    if (AreDpiAwarenessContextsEqual(now, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 2;
    return 0;
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m >= 0xc000) return DefWindowProcW(h, m, w, l);
    int d = ++depth;
    LRESULT result;
    if (m == WM_NCCREATE && !((CREATESTRUCTW *)l)->hwndParent) parent = h;
    const char *who = h == parent ? "parent" : "child";
    printf("WinProc/in\t%s %d %04x dpi=%d", who, d, m, dpi());
    if (m == WM_CREATE || m == WM_NCCREATE) {
        const CREATESTRUCTW *c = (const CREATESTRUCTW *)l;
        printf(" style=%08lx pos=%d,%d,%d,%d parent=%d title=%d param=%ld",
               (unsigned long)c->style, c->x, c->y, c->cx, c->cy, !!c->hwndParent,
               c->lpszName && !lstrcmpW(c->lpszName, title), (long)(INT_PTR)c->lpCreateParams);
    } else if (m == WM_NCCALCSIZE && !w) {
        const RECT *r = (const RECT *)l;
        printf(" rect=%ld,%ld,%ld,%ld", r->left, r->top, r->right, r->bottom);
    } else if (m == WM_MOVE || m == WM_SIZE || m == WM_APP || m == WM_APP + 1) {
        printf(" wp=%lx lp=%lx", (unsigned long)w, (unsigned long)l);
    }
    putchar('\n');
    if (m == WM_CREATE && !((CREATESTRUCTW *)l)->hwndParent) {
        child = CreateWindowW(name, title, WS_CHILD, 4, 5, 40, 20, h, (HMENU)7, instance, (void *)2);
        printf("WinProc/child\t%d\n", !!child);
    }
    if (m == WM_APP) {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
        result = SendMessageW(GetParent(h), WM_APP + 1, w + 1, l + 2) + 3;
    } else if (m == WM_APP + 1) result = (LRESULT)w + l;
    else result = DefWindowProcW(h, m, w, l);
    printf("WinProc/out\t%s %d %04x dpi=%d result=%ld\n", who, d, m, dpi(), (long)result);
    --depth;
    return result;
}

int main(void)
{
    WNDCLASSW wc = {0};
    instance = wc.hInstance = GetModuleHandleW(NULL);
    wc.lpfnWndProc = proc;
    wc.lpszClassName = name;
    if (!RegisterClassW(&wc)) return 1;
    DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    HWND top = CreateWindowW(name, title, WS_POPUP, 1, 2, 100, 80, NULL, NULL, instance, (void *)1);
    if (!top || !child) return 1;
    LRESULT result = SendMessageW(child, WM_APP, 11, 22);
    printf("WinProc/back\t%ld dpi=%d\n", (long)result, dpi());
    SetThreadDpiAwarenessContext(old);
    result = SendMessageW(child, WM_APP, 41, 52);
    printf("WinProc/restored\t%ld dpi=%d\n", (long)result, dpi());
    if (!DestroyWindow(top)) return 1;
    printf("WinProc/end\tchild=%d dpi=%d\n", IsWindow(child), dpi());
    return 0;
}
