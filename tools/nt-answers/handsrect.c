// SPDX-License-Identifier: MIT
// 微软「WM_SIZING」「WM_MOVING」允许改 RECT。照 keydrag.c 给自己的窗口投方向键。
// 改回来的边是否沿用到下一拍、答 FALSE 和 Esc 时是否收下。链接 user32。
#include <windows.h>
#include <stdio.h>

static RECT before;
static int accepted, steps;
static void delta(const RECT *r)
{
    printf("%ld,%ld,%ld,%ld", r->left-before.left, r->top-before.top,
           r->right-before.right, r->bottom-before.bottom);
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_SIZING || m == WM_MOVING) {
        RECT *r = (RECT *)lp;
        printf(" %x.%u=", m, (unsigned)wp);
        delta(r);
        if (++steps == 1) {
            if (m == WM_SIZING) r->right += 17;
            else OffsetRect(r, 5, 7);
        }
        return accepted;
    }
    if (m == WM_TIMER) {
        PostMessageW(w, WM_KEYDOWN, VK_ESCAPE, 0);
        return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

int main(void)
{
    WNDCLASSW c = {0};
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"KeainieHandsRect";
    c.lpfnWndProc = proc;
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowW(c.lpszClassName, L"", WS_OVERLAPPEDWINDOW, 100,100,400,300,NULL,NULL,c.hInstance,NULL);
    if (!w) return 2;
    for (int i = 0; i < 8; ++i) {
        RECT after;
        steps = 0;
        accepted = i & 1;
        if (!SetWindowPos(w, NULL, 100,100,400,300, SWP_NOZORDER | SWP_NOACTIVATE) ||
            !GetWindowRect(w, &before) || !SetTimer(w, 1, 1000, NULL)) return 3;
        printf("HandsRect/%s_%d_%s\t", i & 2 ? "size" : "move", accepted, i & 4 ? "esc" : "enter");
        PostMessageW(w, WM_KEYDOWN, VK_RIGHT, 0);
        PostMessageW(w, WM_KEYDOWN, VK_RIGHT, 0);
        PostMessageW(w, WM_KEYDOWN, i & 4 ? VK_ESCAPE : VK_RETURN, 0);
        SendMessageW(w, WM_SYSCOMMAND, i & 2 ? SC_SIZE : SC_MOVE, 0);
        KillTimer(w, 1);
        if (!GetWindowRect(w, &after)) return 4;
        printf(" final=");
        delta(&after);
        puts("");
    }
    DestroyWindow(w);
    puts("END");
    return 0;
}
