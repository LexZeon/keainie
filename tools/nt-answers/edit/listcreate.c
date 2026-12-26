// SPDX-License-Identifier: MIT
/* 顶层窗口带滚动条的列表框：建的时候收到哪些消息，滚动条、大小怎么变
   库：-lgdi32 */
#include <windows.h>
#include <stdio.h>
static WNDPROC old; static int on;
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { LRESULT r; if (on && m != WM_GETICON) printf(" %x", m); r = CallWindowProcW(old, h, m, w, l); return r; }
static void say(HWND h) { RECT r; GetWindowRect(h, &r); printf(" {%08lx %ld}", GetWindowLongW(h, GWL_STYLE), r.bottom - r.top); }
int main(void)
{
    static const DWORD st[] = { WS_VSCROLL, WS_VSCROLL | WS_HSCROLL, WS_HSCROLL, WS_VSCROLL | LBS_DISABLENOSCROLL, WS_VSCROLL | LBS_MULTICOLUMN, WS_HSCROLL | LBS_MULTICOLUMN, 0 }, kind[] = { WS_OVERLAPPED, WS_POPUP, WS_CHILD }; int s, k; WNDCLASSW c; HWND p, h; HWND q;
    p = CreateWindowW(L"#32770", L"r", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0);
    GetClassInfoW(0, L"LISTBOX", &c); old = c.lpfnWndProc; c.lpfnWndProc = proc; c.lpszClassName = L"mylist"; c.hInstance = GetModuleHandleW(0); RegisterClassW(&c);
    for (s = 0; s < 7; s++) for (k = 0; k < 3; k++) { int i; printf("s%08lx k%d:", st[s], k); on = 1; h = CreateWindowW(L"mylist", L"", kind[k] | st[s], 10, 10, 300, 200, kind[k] == WS_CHILD ? p : 0, 0, 0, 0); on = 0; say(h);
        SendMessageW(h, LB_ADDSTRING, 0, (LPARAM)L"a"); say(h); for (i = 0; i < 40; i++) SendMessageW(h, LB_ADDSTRING, 0, (LPARAM)L"b"); say(h); SetWindowPos(h, 0, 0, 0, 300, 190, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); say(h); SendMessageW(h, LB_RESETCONTENT, 0, 0); say(h); ShowWindow(h, SW_SHOWNA); say(h); printf("\n"); DestroyWindow(h); }
    return 0;
}
