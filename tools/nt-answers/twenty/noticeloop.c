/* SPDX-License-Identifier: MIT */
/* 窗口过程收到“取完了告诉我一声”（0x60，user32 只有编号的 2582 号要来的）时又要一次：一回 PeekMessage 里送几条、
 * 和投递的消息、计时器、重画谁先谁后。没有公开文档，只问外面看得到的次序。 */
#include <windows.h>
#include <stdio.h>
static INT (WINAPI *schedule)(HWND); static int n, limit; static char seen[256];
static void note(char c) { int l = lstrlenA(seen); if (l < 200) { seen[l] = c; seen[l + 1] = 0; } }
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == 0x60) { note('n'); if (++n < limit) schedule(h); return 0; }
    if (m == WM_APP) { note('p'); return 0; } if (m == WM_TIMER) { note('t'); return 0; } if (m == WM_PAINT) { note('P'); ValidateRect(h, 0); return 0; } if (m == WM_USER) { note('s'); return 0; }
    return DefWindowProcW(h, m, w, l);
}
static void go(const char *what, HWND h, int most, UINT flags, int rounds)
{
    MSG m; int i; n = 0; limit = most; seen[0] = 0; schedule(h); printf("%s:", what);
    for (i = 0; i < rounds; i++) { BOOL b = PeekMessageW(&m, 0, 0, 0, flags); note('/'); if (b) DispatchMessageW(&m); note('|'); } printf(" %d notices, %s\n", n, seen); limit = 0; while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}
int main(void)
{
    WNDCLASSW c = {0}; HWND h; MSG m; int i; setvbuf(stdout, 0, _IONBF, 0); schedule = (void *)GetProcAddress(LoadLibraryW(L"user32.dll"), (char *)2582);
    c.lpfnWndProc = proc; c.lpszClassName = L"noticeloop"; RegisterClassW(&c); h = CreateWindowW(L"noticeloop", L"", WS_POPUP | WS_VISIBLE, 0, 0, 50, 50, 0, 0, 0, 0); for (i = 0; i < 20; i++) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(10); }
    go("asked once", h, 1, PM_REMOVE, 3); go("again each time", h, 12, PM_REMOVE, 6); go("again each time, only looking", h, 12, PM_NOREMOVE, 6);
    PostMessageW(h, WM_APP, 0, 0); PostMessageW(h, WM_APP, 0, 0); go("two posted first", h, 6, PM_REMOVE, 8); InvalidateRect(h, 0, 0); go("something to paint", h, 6, PM_REMOVE, 6); SetTimer(h, 1, 10, 0); Sleep(60); go("a timer due", h, 6, PM_REMOVE, 6); KillTimer(h, 1);
    n = 0; limit = 5; seen[0] = 0; schedule(h); SetTimer(h, 2, 50, 0); GetMessageW(&m, 0, 0, 0); printf("waiting: %d notices before %x, %s\n", n, m.message, seen); KillTimer(h, 2); return 0;
}
