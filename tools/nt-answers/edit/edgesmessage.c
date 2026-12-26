// SPDX-License-Identifier: MIT
/* SetWindowLong 换样式时两条消息里说的扩展样式带不带 WS_EX_WINDOWEDGE
   库：-luser32 */
#include <windows.h>
#include <stdio.h>
static int on;
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (on && (m == WM_STYLECHANGING || m == WM_STYLECHANGED)) { STYLESTRUCT *s = (void *)l; printf(" %s%s %08lx>%08lx now %08lx/%08lx", m == WM_STYLECHANGING ? "ing" : "ed", (int)w == GWL_EXSTYLE ? "x" : "s", s->styleOld, s->styleNew, GetWindowLongW(h, GWL_STYLE), GetWindowLongW(h, GWL_EXSTYLE)); }
    return DefWindowProcW(h, m, w, l);
}
int main(void)
{
    static const DWORD st[] = { 0, WS_BORDER, WS_DLGFRAME, WS_THICKFRAME, WS_CAPTION }, ex[] = { 0, WS_EX_STATICEDGE, WS_EX_DLGMODALFRAME, WS_EX_WINDOWEDGE, WS_EX_STATICEDGE | WS_EX_WINDOWEDGE };
    static const DWORD kind[] = { WS_OVERLAPPED, WS_CHILD, WS_POPUP }; WNDCLASSW c = { 0 }; HWND p, h; int k, s, x, t;
    c.lpfnWndProc = proc; c.lpszClassName = L"wedgem"; RegisterClassW(&c); p = CreateWindowW(L"wedgem", 0, WS_OVERLAPPEDWINDOW, 0, 0, 800, 800, 0, 0, 0, 0);
    for (k = 0; k < 3; k++) for (s = 0; s < 5; s++) for (x = 0; x < 5; x++) for (t = 0; t < 2; t++) {
        h = CreateWindowExW(0, L"wedgem", L"t", kind[k] | (t ? WS_CAPTION : 0), 10, 10, 300, 200, k == 1 ? p : 0, 0, 0, 0); on = 1;
        printf("k%d t%d x%05lx", k, t, ex[x]); printf(" = %08lx", SetWindowLongW(h, GWL_EXSTYLE, ex[x])); printf(" | s%08lx", st[s]); printf(" = %08lx |", SetWindowLongW(h, GWL_STYLE, kind[k] | st[s])); printf(" = %08lx\n", SetWindowLongW(h, GWL_EXSTYLE, ex[x])); on = 0; DestroyWindow(h); }
    return 0;
}
