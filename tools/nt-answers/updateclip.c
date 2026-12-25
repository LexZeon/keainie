/* SPDX-License-Identifier: MIT
 * 子窗口伸在父窗口外面的那截、被兄弟盖着的那块还没画时，GetUpdateRect、GetUpdateRgn 答哪里（文档「GetUpdateRect」「GetUpdateRgn」）；挪进来以后呢。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_PAINT) { PAINTSTRUCT ps; BeginPaint(h, &ps); EndPaint(h, &ps); return 0; } return DefWindowProcW(h, m, w, l); }
static void show(const char *n, HWND h) { RECT r = {9, 9, 9, 9}; HRGN g = CreateRectRgn(0, 0, 0, 0); int k; BOOL b = GetUpdateRect(h, &r, FALSE); k = GetUpdateRgn(h, g, FALSE); printf("%s\trect=%d %ld,%ld,%ld,%ld", n, b, r.left, r.top, r.right, r.bottom); printf(" null=%d", GetUpdateRect(h, NULL, FALSE)); GetRgnBox(g, &r); printf(" rgn=%d %ld,%ld,%ld,%ld\n", k, r.left, r.top, r.right, r.bottom); }
int main(void)
{
    WNDCLASSW c = {0}; HWND t, a, b, d, e, f; MSG m; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"U"; RegisterClassW(&c);
    t = CreateWindowExW(0, L"U", L"", WS_POPUP, 10, 10, 200, 150, NULL, NULL, c.hInstance, NULL);
    a = CreateWindowExW(0, L"U", L"", WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 150, 100, 100, 100, t, NULL, c.hInstance, NULL); b = CreateWindowExW(0, L"U", L"", WS_CHILD | WS_VISIBLE | WS_BORDER, 300, 10, 50, 50, t, NULL, c.hInstance, NULL);
    d = CreateWindowExW(0, L"U", L"", WS_CHILD | WS_VISIBLE, 20, 20, 60, 60, a, NULL, c.hInstance, NULL); e = CreateWindowExW(0, L"U", L"", WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 10, 10, 60, 60, t, NULL, c.hInstance, NULL); f = CreateWindowExW(0, L"U", L"", WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 40, 40, 60, 60, t, NULL, c.hInstance, NULL);
    ShowWindow(t, SW_SHOWNA);
    show("UpdateClip/top", t); show("UpdateClip/cut", a); show("UpdateClip/out", b); show("UpdateClip/deep", d);
    show("UpdateClip/upper", e); show("UpdateClip/lower", f);
    while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
    show("UpdateClip/cut_painted", a);
    InvalidateRect(a, NULL, FALSE); show("UpdateClip/cut_again", a); SetWindowPos(a, 0, 50, 50, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOREDRAW); show("UpdateClip/cut_moved_in", a);
    { RECT r = {60, 60, 90, 90}; ValidateRect(a, NULL); SetWindowPos(a, 0, 150, 100, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOREDRAW); InvalidateRect(a, &r, FALSE); show("UpdateClip/part_outside", a); SetWindowPos(a, 0, 50, 50, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOREDRAW); show("UpdateClip/part_moved_in", a); }
    printf("UpdateClip/END\tok\n"); return 0;
}
