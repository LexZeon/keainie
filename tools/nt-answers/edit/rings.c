// SPDX-License-Identifier: MIT
/* 子窗口的边框一圈一圈是什么颜色（系统颜色的号），从外往里：左边的、右边的
   库：-lgdi32 */
#include <windows.h>
#include <stdio.h>
static int which(COLORREF c) { static const int k[] = { 6, 11, 15, 16, 20, 21, 22, 5, 10 }; int i; for (i = 0; i < 9; i++) if (GetSysColor(k[i]) == c) return k[i]; return -1; }
int main(void)
{
    static const DWORD st[] = { WS_BORDER, WS_DLGFRAME, WS_THICKFRAME, WS_BORDER | WS_THICKFRAME, WS_DLGFRAME | WS_THICKFRAME, 0, WS_CAPTION, WS_CAPTION | WS_THICKFRAME };
    static const DWORD ex[] = { 0, WS_EX_STATICEDGE, WS_EX_DLGMODALFRAME, WS_EX_CLIENTEDGE, WS_EX_STATICEDGE | WS_EX_DLGMODALFRAME, WS_EX_STATICEDGE | WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME | WS_EX_CLIENTEDGE };
    WNDCLASSW c = { 0 }; HWND p, h; int s, x, i, f; HDC d; MSG m;
    for (i = 0; i < 25; i++) printf("%06lx ", GetSysColor(i)); printf("\n");
    c.lpfnWndProc = DefWindowProcW; c.lpszClassName = L"ring"; c.hbrBackground = CreateSolidBrush(RGB(1, 2, 3)); RegisterClassW(&c); p = CreateWindowW(L"ring", 0, WS_POPUP | WS_VISIBLE, 0, 0, 700, 600, 0, 0, 0, 0);
    for (s = 0; s < 8; s++) for (x = 0; x < 7; x++) {
        h = CreateWindowExW(ex[x], L"ring", L"", WS_CHILD | WS_VISIBLE | st[s], 10, 10, 300, 200, p, 0, 0, 0); UpdateWindow(h); while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        d = GetWindowDC(h); printf("s%08lx x%05lx L", st[s], ex[x]); for (i = 0; i < 12; i++) { COLORREF q = GetPixel(d, i, 100); if (q == RGB(1, 2, 3)) break; f = which(q); f >= 0 ? printf(" %d", f) : printf(" #%06lx", q); }
        printf(" R"); for (i = 0; i < 12; i++) { COLORREF q = GetPixel(d, 299 - i, 100); if (q == RGB(1, 2, 3)) break; f = which(q); f >= 0 ? printf(" %d", f) : printf(" #%06lx", q); }
        printf(" B"); for (i = 0; i < 12; i++) { COLORREF q = GetPixel(d, 150, 199 - i); if (q == RGB(1, 2, 3)) break; f = which(q); f >= 0 ? printf(" %d", f) : printf(" #%06lx", q); }
        printf("\n"); ReleaseDC(h, d); DestroyWindow(h); }
    return 0;
}
