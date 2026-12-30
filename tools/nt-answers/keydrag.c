// SPDX-License-Identifier: MIT
// 文档「WM_SYSCOMMAND」「WM_MOVING」「WM_SIZING」，照 events.c 的 loop_move 给自己的窗口投按键。
// 第一拍选边还是就改大小、每拍几像素、回车和 Esc 的结果。
#include <windows.h>
#include <stdio.h>
static int moves, sizes, edge;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_MOVING) ++moves;
    if (m == WM_SIZING) { ++sizes; edge = (int)wp; }
    if (m == WM_TIMER) { PostMessageW(w, WM_KEYDOWN, VK_ESCAPE, 0); return 0; }
    return DefWindowProcW(w, m, wp, lp);
}
static void run(HWND w, int n, UINT cmd, UINT second, UINT end) {
    RECT a, b;
    SetWindowPos(w, NULL, 100,100,400,300, SWP_NOZORDER | SWP_NOACTIVATE);
    GetWindowRect(w, &a);
    moves = sizes = edge = 0;
    PostMessageW(w, WM_KEYDOWN, VK_RIGHT, 0);
    if (second) PostMessageW(w, WM_KEYDOWN, second, 0);
    PostMessageW(w, WM_KEYDOWN, end, 0);
    SetTimer(w, 1, 500, NULL);
    SendMessageW(w, WM_SYSCOMMAND, cmd, 0);
    KillTimer(w, 1);
    GetWindowRect(w, &b);
    printf("KeyDrag/%d\t%ld %ld %ld %ld %d %d %d\n", n, b.left-a.left, b.top-a.top,
           b.right-a.right, b.bottom-a.bottom, moves, sizes, edge);
}
int main(void) {
    WNDCLASSW c = {0};
    c.hInstance = GetModuleHandleW(NULL);
    c.lpfnWndProc = proc;
    c.lpszClassName = L"KeainieKeyDrag";
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowW(c.lpszClassName,L"",WS_OVERLAPPEDWINDOW,100,100,400,300,NULL,NULL,c.hInstance,NULL);
    if (!w) return 1;
    run(w, 0, SC_MOVE, 0, VK_RETURN);
    run(w, 1, SC_MOVE, VK_DOWN, VK_ESCAPE);
    run(w, 2, SC_SIZE, 0, VK_RETURN);
    run(w, 3, SC_SIZE, VK_RIGHT, VK_RETURN);
    run(w, 4, SC_SIZE, VK_DOWN, VK_RETURN);
    DestroyWindow(w);
    puts("END");
    return 0;
}
