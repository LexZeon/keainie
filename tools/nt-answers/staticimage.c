/* SPDX-License-Identifier: MIT
 * 系统自带的 Static 控件上的图标、位图、字体（文档「STM_SETICON」「STM_SETIMAGE」），出错框（MessageBox）上的图标：放进去的拿不拿得出来、画没画出来；
 * 在 Static 上另做一个类、多要 8 个字节的，自己放的字节和控件自己记的撞不撞。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
static int drawn(HWND s)
{
    RECT r; HDC dc = GetDC(s); int x, y, k = 0; GetClientRect(s, &r);
    for (y = 0; y < r.bottom; y++) for (x = 0; x < r.right; x++) if (GetPixel(dc, x, y) != GetSysColor(COLOR_BTNFACE)) k++;
    ReleaseDC(s, dc); return k > 100;
}
static void CALLBACK look(HWND h, UINT m, UINT_PTR id, DWORD t)
{
    HWND box = GetActiveWindow(), s = NULL; RECT r; (void)h; (void)m; (void)t; KillTimer(NULL, id);
    while ((s = FindWindowExW(box, s, L"Static", NULL)) && (GetWindowLongW(s, GWL_STYLE) & SS_TYPEMASK) != SS_ICON) {}
    if (!s) printf("没有图标\n"); else { GetClientRect(s, &r); printf("icon=%d size=%ldx%ld drawn=%d\n", SendMessageW(s, STM_GETICON, 0, 0) != 0, r.right, r.bottom, drawn(s)); }
    fflush(stdout); EndDialog(box, IDOK);
}
static const char *what(LRESULT r, HANDLE a, HANDLE b) { return !r ? "0" : (HANDLE)r == a ? "a" : (HANDLE)r == b ? "b" : "?"; }
int main(void)
{
    static const UINT kinds[] = {MB_ICONEXCLAMATION, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION}; unsigned i; MSG msg;
    WNDCLASSW c; HWND top, s; HICON a = LoadIconW(NULL, MAKEINTRESOURCEW(32515)), b = LoadIconW(NULL, MAKEINTRESOURCEW(32513)); HDC sc = GetDC(NULL);
    HBITMAP p = CreateCompatibleBitmap(sc, 40, 30), q = CreateCompatibleBitmap(sc, 20, 10); HFONT f = GetStockObject(DEFAULT_GUI_FONT); RECT r; ReleaseDC(NULL, sc);
    top = CreateWindowExW(0, L"#32770", L"", WS_POPUP | WS_VISIBLE, 10, 10, 300, 200, NULL, NULL, NULL, NULL);
    s = CreateWindowExW(0, L"Static", L"", WS_CHILD | WS_VISIBLE | SS_ICON, 0, 0, 10, 10, top, NULL, NULL, NULL);
    printf("StaticImage/icon\t%s", what(SendMessageW(s, STM_SETICON, (WPARAM)a, 0), a, b)); printf(" %s", what(SendMessageW(s, STM_GETICON, 0, 0), a, b));
    printf(" %s", what(SendMessageW(s, STM_SETIMAGE, IMAGE_ICON, (LPARAM)b), a, b)); printf(" %s", what(SendMessageW(s, STM_GETIMAGE, IMAGE_ICON, 0), a, b));
    printf(" %s", what(SendMessageW(s, STM_SETICON, 0, 0), a, b)); printf(" %s", what(SendMessageW(s, STM_GETICON, 0, 0), a, b)); SendMessageW(s, STM_SETICON, (WPARAM)a, 0);
    SendMessageW(s, WM_SETFONT, (WPARAM)f, 0); printf(" font=%d icon=%s", (HFONT)SendMessageW(s, WM_GETFONT, 0, 0) == f, what(SendMessageW(s, STM_GETICON, 0, 0), a, b));
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg); GetWindowRect(s, &r); printf(" %ldx%ld drawn=%d\n", r.right - r.left, r.bottom - r.top, drawn(s)); DestroyWindow(s);
    s = CreateWindowExW(0, L"Static", L"", WS_CHILD | WS_VISIBLE | SS_BITMAP, 0, 0, 10, 10, top, NULL, NULL, NULL);
    printf("StaticImage/bitmap\t%s", what(SendMessageW(s, STM_SETIMAGE, IMAGE_BITMAP, (LPARAM)p), p, q)); printf(" %s", what(SendMessageW(s, STM_GETIMAGE, IMAGE_BITMAP, 0), p, q)); printf(" %s", what(SendMessageW(s, STM_SETIMAGE, IMAGE_BITMAP, (LPARAM)q), p, q));
    GetWindowRect(s, &r); printf(" %ldx%ld\n", r.right - r.left, r.bottom - r.top); DestroyWindow(s);
    GetClassInfoW(NULL, L"Static", &c); i = c.cbWndExtra; c.cbWndExtra += 8; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"MyStatic"; RegisterClassW(&c);
    s = CreateWindowExW(0, L"MyStatic", L"", WS_CHILD | WS_VISIBLE | SS_ICON, 0, 0, 10, 10, top, NULL, c.hInstance, NULL);
    SetWindowLongW(s, i, 0x11223344); SetWindowLongW(s, i + 4, 0x55667788); SendMessageW(s, WM_SETFONT, (WPARAM)f, 0); SendMessageW(s, STM_SETICON, (WPARAM)a, 0);
    printf("StaticImage/superclass\textra=%u mine=%lx,%lx", i, GetWindowLongW(s, i), GetWindowLongW(s, i + 4)); SetWindowLongW(s, i, 1); SetWindowLongW(s, i + 4, 2);
    printf(" icon=%s font=%d\n", what(SendMessageW(s, STM_GETICON, 0, 0), a, b), (HFONT)SendMessageW(s, WM_GETFONT, 0, 0) == f); DestroyWindow(top);
    for (i = 0; i < 4; i++) { printf("StaticImage/box_%x\t", kinds[i]); SetTimer(NULL, 0, 400, look); MessageBoxW(NULL, L"Invalid host", L"Error", kinds[i]); }
    printf("StaticImage/END\tok\n"); return 0;
}
