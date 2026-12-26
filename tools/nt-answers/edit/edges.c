// SPDX-License-Identifier: MIT
/* 建窗口时、SetWindowLong 换样式时 WS_EX_WINDOWEDGE 怎么定，客户区多大
   库：-luser32 */
#include <windows.h>
#include <stdio.h>
int main(void)
{
    static const DWORD st[] = { 0, WS_BORDER, WS_DLGFRAME, WS_THICKFRAME, WS_CAPTION, WS_BORDER | WS_THICKFRAME, WS_DLGFRAME | WS_THICKFRAME, WS_CAPTION | WS_THICKFRAME };
    static const DWORD ex[] = { 0, WS_EX_STATICEDGE, WS_EX_DLGMODALFRAME, WS_EX_CLIENTEDGE, WS_EX_WINDOWEDGE, WS_EX_STATICEDGE | WS_EX_DLGMODALFRAME, WS_EX_STATICEDGE | WS_EX_CLIENTEDGE, WS_EX_STATICEDGE | WS_EX_WINDOWEDGE, WS_EX_TOOLWINDOW, WS_EX_TOOLWINDOW | WS_EX_STATICEDGE, WS_EX_STATICEDGE | WS_EX_DLGMODALFRAME | WS_EX_CLIENTEDGE };
    static const DWORD kind[] = { WS_OVERLAPPED, WS_CHILD, WS_POPUP }; WNDCLASSW c = { 0 }; HWND p, h; int k, s, x, t; RECT r, w;
    c.lpfnWndProc = DefWindowProcW; c.lpszClassName = L"wedge"; RegisterClassW(&c); p = CreateWindowW(L"wedge", 0, WS_OVERLAPPEDWINDOW, 0, 0, 800, 800, 0, 0, 0, 0);
    for (k = 0; k < 3; k++) for (s = 0; s < 8; s++) for (x = 0; x < 11; x++) {
        h = CreateWindowExW(ex[x], L"wedge", L"t", kind[k] | st[s], 10, 10, 300, 200, k == 1 ? p : 0, 0, 0, 0); GetClientRect(h, &r); GetWindowRect(h, &w);
        printf("make k%d s%08lx x%05lx: %08lx %08lx %ldx%ld", k, st[s], ex[x], GetWindowLongW(h, GWL_STYLE), GetWindowLongW(h, GWL_EXSTYLE), r.right, r.bottom); 
        SetRect(&r, 0, 0, 100, 100); AdjustWindowRectEx(&r, kind[k] | st[s], 0, ex[x]); printf(" adj %ld,%ld,%ld,%ld\n", r.left, r.top, r.right, r.bottom); DestroyWindow(h); }
    for (k = 0; k < 3; k++) for (s = 0; s < 8; s++) for (x = 0; x < 11; x++) for (t = 0; t < 3; t++) {
        h = CreateWindowExW(t == 1 ? WS_EX_STATICEDGE : 0, L"wedge", L"t", kind[k] | (t == 2 ? WS_CAPTION : 0), 10, 10, 300, 200, k == 1 ? p : 0, 0, 0, 0);
        SetWindowLongW(h, GWL_EXSTYLE, ex[x]); printf("set k%d t%d x%05lx: %08lx", k, t, ex[x], GetWindowLongW(h, GWL_EXSTYLE)); SetWindowLongW(h, GWL_STYLE, kind[k] | st[s]); printf(" s%08lx: %08lx %08lx", st[s], GetWindowLongW(h, GWL_STYLE), GetWindowLongW(h, GWL_EXSTYLE));
        SetWindowLongW(h, GWL_EXSTYLE, ex[x]); SetWindowPos(h, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED); GetClientRect(h, &r); printf(" again %08lx %ldx%ld\n", GetWindowLongW(h, GWL_EXSTYLE), r.right, r.bottom); DestroyWindow(h); }
    return 0;
}
