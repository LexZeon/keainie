// SPDX-License-Identifier: MIT
/* 建窗口的头几条消息里 CREATESTRUCT 说的样式和窗口上的
   库：-luser32 */
#include <windows.h>
#include <stdio.h>
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_NCCREATE || m == WM_CREATE) { CREATESTRUCTW *s = (void *)l; printf(" %x %08lx/%08lx now %08lx/%08lx", m, s->style, s->dwExStyle, GetWindowLongW(h, GWL_STYLE), GetWindowLongW(h, GWL_EXSTYLE)); }
    return DefWindowProcW(h, m, w, l);
}
int main(void)
{
    static const DWORD st[] = { 0, WS_BORDER, WS_DLGFRAME, WS_THICKFRAME, WS_CAPTION }, ex[] = { 0, WS_EX_STATICEDGE, WS_EX_DLGMODALFRAME, WS_EX_WINDOWEDGE, WS_EX_STATICEDGE | WS_EX_WINDOWEDGE, WS_EX_STATICEDGE | WS_EX_DLGMODALFRAME };
    static const DWORD kind[] = { WS_OVERLAPPED, WS_CHILD, WS_POPUP }; WNDCLASSW c = { 0 }; HWND p, h; int k, s, x;
    c.lpfnWndProc = proc; c.lpszClassName = L"wedgec"; RegisterClassW(&c); p = CreateWindowW(L"wedgec", 0, WS_OVERLAPPEDWINDOW, 0, 0, 800, 800, 0, 0, 0, 0); printf("\n");
    for (k = 0; k < 3; k++) for (s = 0; s < 5; s++) for (x = 0; x < 6; x++) { printf("k%d s%08lx x%05lx", k, st[s], ex[x]); h = CreateWindowExW(ex[x], L"wedgec", L"t", kind[k] | st[s], 10, 10, 300, 200, k == 1 ? p : 0, 0, 0, 0); printf("\n"); DestroyWindow(h); }
    return 0;
}
