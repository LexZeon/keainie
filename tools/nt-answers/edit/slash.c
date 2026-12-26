// SPDX-License-Identifier: MIT
/* 对话框的字体里路径怎么量、怎么画：串里每个字量到哪、在编辑框的第几个点上；单个字多宽、画出来从第几列到第几列有墨
   库：-lgdi32 */
#include <windows.h>
#include <stdio.h>
static const WCHAR *text[] = { L"C:\\Program Files\\7-Zip\\", L"C:\\m11\\", L"a/b|c(d)_e", L"\\\\\\\\\\\\", L"PATH.\\file.txt" };
int main(void)
{
    static const WCHAR *faces[] = { L"MS Shell Dlg", L"MS Shell Dlg 2", L"Arial", L"Verdana", L"Times New Roman" }; static const int sizes[] = { -11, -13, -16 };
    HWND p = CreateWindowW(L"#32770", L"s", WS_POPUP | WS_VISIBLE, 0, 0, 400, 300, 0, 0, 0, 0); int f, h, t, i, x, y;
    for (f = 0; f < 5; f++) for (h = 0; h < 3; h++) {
        HFONT font = CreateFontW(sizes[h], 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, faces[f]); WCHAR c;
        HDC screen = GetDC(p), dc = CreateCompatibleDC(screen); HBITMAP bits = CreateCompatibleBitmap(screen, 60, 40); RECT all = { 0, 0, 60, 40 };
        SelectObject(dc, bits); SelectObject(dc, font);
        for (t = 0; t < 5; t++) {
            int n = lstrlenW(text[t]), dx[40], fit; SIZE z; HWND e = CreateWindowW(L"EDIT", text[t], WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL, 0, 0, 300, 20, p, 0, 0, 0);
            GetTextExtentExPointW(dc, text[t], n, 9999, &fit, dx, &z); printf("%ls %d text%d extent", faces[f], sizes[h], t); for (i = 0; i < n; i++) printf(" %d", dx[i]);
            SendMessageW(e, WM_SETFONT, (WPARAM)font, 0); printf(" edit"); for (i = 0; i < n; i++) printf(" %d", (short)LOWORD(SendMessageW(e, EM_POSFROMCHAR, i, 0))); printf("\n"); DestroyWindow(e);
        }
        for (c = 33; c < 127; c++) {
            int left = -1, right = -1, wide; GetCharWidth32W(dc, c, c, &wide); FillRect(dc, &all, GetStockObject(WHITE_BRUSH)); TextOutW(dc, 20, 5, &c, 1);
            for (x = 0; x < 60; x++) for (y = 0; y < 40; y++) if (!GetPixel(dc, x, y)) { if (left < 0) left = x; right = x; }
            printf("%ls %d '%c' wide %d ink %d to %d\n", faces[f], sizes[h], c, wide, left - 20, right - 20);
        }
        DeleteDC(dc); DeleteObject(bits); DeleteObject(font); ReleaseDC(p, screen); fflush(stdout);
    }
    return 0;
}
