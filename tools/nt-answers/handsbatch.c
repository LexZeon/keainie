// SPDX-License-Identifier: MIT
// 微软「DeferWindowPos」「EndDeferWindowPos」「WM_WINDOWPOSCHANGING」。
// 同一批重复摆一个子窗口、改它的提案、提前销毁另一个。每次回调里另外读两个窗口的位置。链接 user32。
#include <windows.h>
#include <stdio.h>

static HWND parent, a, b;
static int recording, change;
static void where(HWND w)
{
    RECT r;
    if (!GetWindowRect(w, &r)) { printf("-"); return; }
    MapWindowPoints(NULL, parent, (POINT *)&r, 2);
    printf("%ld,%ld,%ldx%ld", r.left, r.top, r.right-r.left, r.bottom-r.top);
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (recording && (w == a || w == b) && (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED)) {
        WINDOWPOS *p = (WINDOWPOS *)lp;
        printf(" %c:%x(%d,%d,%dx%d,%x)[", w == a ? 'a' : 'b', m, p->x, p->y, p->cx, p->cy, p->flags);
        where(a);
        printf("/");
        where(b);
        printf("]");
        if (change && w == a && m == WM_WINDOWPOSCHANGING) p->x += 7;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static HWND make(int x)
{
    return CreateWindowW(L"KeainieHandsBatch", L"", WS_CHILD | WS_VISIBLE, x, 5, 50, 40,
                         parent, NULL, GetModuleHandleW(NULL), NULL);
}

int main(void)
{
    WNDCLASSW c = {0};
    c.hInstance = GetModuleHandleW(NULL);
    c.lpfnWndProc = proc;
    c.lpszClassName = L"KeainieHandsBatch";
    if (!RegisterClassW(&c)) return 1;
    parent = CreateWindowW(c.lpszClassName, L"", WS_POPUP, 30,30,480,300,NULL,NULL,c.hInstance,NULL);
    if (!parent) return 2;
    for (int i = 0; i < 5; ++i) {
        UINT keep = SWP_NOZORDER | SWP_NOACTIVATE;
        a = make(10);
        b = make(110);
        if (!a || !b) return 3;
        change = i == 3;
        printf("HandsBatch/%d\t", i);
        recording = 1;
        HDWP d = BeginDeferWindowPos(1);
        if (d) d = DeferWindowPos(d, a, NULL, 20, 30, 60, 45, keep | (i == 2 ? SWP_NOSIZE : 0));
        if (d) d = DeferWindowPos(d, b, NULL, 130, 40, 70, 55, keep);
        if (d && (i == 1 || i == 2)) d = DeferWindowPos(d, a, NULL, 40, 50, 80, 65, keep | (i == 2 ? SWP_NOMOVE : 0));
        if (i == 4) DestroyWindow(b);
        printf(" end");
        SetLastError(0xdead);
        int ok = d ? EndDeferWindowPos(d) : -1;
        DWORD err = GetLastError();
        recording = 0;
        printf(" ok=%d,%lx final=", ok, err);
        where(a);
        printf("/");
        where(b);
        puts("");
        DestroyWindow(a);
        if (IsWindow(b)) DestroyWindow(b);
    }
    DestroyWindow(parent);
    puts("END");
    return 0;
}
