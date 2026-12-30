// SPDX-License-Identifier: MIT
/* 主题按别的 DPI 打开时，字体多大：看主题的 DPI、看 DC，还是看进程。只问公开的 API。
   x86_64-w64-mingw32-gcc -O1 fontdpi.c -luxtheme -lgdi32 -luser32
   参数 aware：先说自己认得每块屏的 DPI。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <uxtheme.h>
#include <stdio.h>
#include <string.h>
int main(int n, char **v) {
    HTHEME (WINAPI *open_for)(HWND, LPCWSTR, UINT) = (void *)GetProcAddress(LoadLibraryA("uxtheme.dll"), "OpenThemeDataForDpi"); LOGFONTW f; SIZE z; RECT r;
    if (n > 1 && !strcmp(v[1], "aware")) SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    static const struct { const WCHAR *cls; int part; } q[] = { { L"TEXTSTYLE", 1 }, { L"TEXTSTYLE", 4 }, { L"BUTTON", 6 }, { L"TOOLTIP", 4 } };
    static const int dpi[] = { 0, 96, 120, 144, 192, 288 };
    HDC s = GetDC(0), m = CreateCompatibleDC(s); HBITMAP b = CreateCompatibleBitmap(s, 300, 100); SelectObject(m, b); printf("dc %d\n", GetDeviceCaps(s, LOGPIXELSY));
    for (int i = 0; i < 4; i++) for (int d = 0; d < 6; d++) {
        HTHEME t = dpi[d] ? open_for(0, q[i].cls, dpi[d]) : OpenThemeData(0, q[i].cls); if (!t) { printf("%ls %d no\n", q[i].cls, dpi[d]); continue; }
        printf("%ls %d at %d:", q[i].cls, q[i].part, dpi[d]);
        for (int k = 0; k < 3; k++) { memset(&f, 0, sizeof f); HRESULT h = GetThemeFont(t, k == 0 ? 0 : k == 1 ? s : m, q[i].part, 0, 210, &f); printf(" %lx/%ld/%ld", h, f.lfHeight, f.lfWeight); }
        TEXTMETRICW tm = { 0 }; GetThemeTextMetrics(t, m, q[i].part, 0, (void *)&tm); printf(" metrics %ld", tm.tmHeight - tm.tmInternalLeading);
        memset(&f, 0, sizeof f); HRESULT h = GetThemeSysFont(t, 805, &f); printf(" sysfont %lx/%ld", h, f.lfHeight);
        printf(" sys size %d %d %d %d", GetThemeSysSize(t, SM_CXVSCROLL), GetThemeSysSize(t, SM_CYSIZE), GetThemeSysSize(t, SM_CXSMSIZE), GetThemeSysSize(t, 92));
        SetRect(&r, 0, 0, 100, 50); h = GetThemePartSize(t, 0, q[i].part, 1, &r, 2, &z); printf(" size %lx", h); if (h >= 0) printf(" %ldx%ld", z.cx, z.cy); printf("\n"); CloseThemeData(t); }
    DeleteDC(m); DeleteObject(b); ReleaseDC(0, s); return 0;
}
