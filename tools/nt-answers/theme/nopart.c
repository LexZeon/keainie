// SPDX-License-Identifier: MIT
/* 样式里没定义的部件和状态，画的时候成不成、画没画：每一类从 0 数到 140，连着一样的并成一段。
   . 定义过的；a 没定义，照整个类把矩形画满；e 没定义，失败、什么也不画；其余照实写。
   x86_64-w64-mingw32-gcc -O1 nopart.c -luxtheme -lgdi32 -luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <uxtheme.h>
#include <vssym32.h>
#include <stdio.h>
static const WCHAR *names[] = { L"Button", L"ComboBox", L"Edit", L"Header", L"ListBox", L"ListView", L"Menu", L"Progress", L"Rebar", L"ScrollBar", L"Spin", L"Status", L"Tab", L"ToolBar", L"ToolTip", L"TrackBar", L"TreeView", L"Window", L"DatePicker", L"MonthCal", L"Link", L"TaskDialog", L"TextStyle", L"Navigation", L"Flyout", L"ControlPanel", L"ExplorerBar", L"AeroWizard", L"DragDrop", L"Explorer::ListView", L"Explorer::TreeView" };
static DWORD *bits; static HDC d;
static int look(HTHEME t, int p, int s)
{
    RECT r = { 10, 10, 50, 30 }; for (int q = 0; q < 2400; q++) bits[q] = 0x123456; HRESULT hr = DrawThemeBackground(t, d, p, s, &r, 0); GdiFlush(); int n = 0; for (int q = 0; q < 2400; q++) n += (bits[q] & 0xffffff) != 0x123456;
    return hr ? hr == E_FAIL && !n ? 'e' : '!' : n == 800 ? 'a' : n ? 's' : 'n';
}
static void run(const char *head, char *c, int n) { printf("%s:", head); for (int i = 0, k; i < n; i += k) { for (k = 1; i + k < n && c[i + k] == c[i]; k++) ; if (k > 1) printf(" %d-%d%c", i, i + k - 1, c[i]); else printf(" %d%c", i, c[i]); } printf("\n"); }
int main(void)
{
    setvbuf(stdout, 0, _IONBF, 0); SetProcessDPIAware(); static const BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), 60, -40, 1, 32 } }; d = CreateCompatibleDC(0); HBITMAP h = CreateDIBSection(0, &bi, 0, (void **)&bits, 0, 0); SelectObject(d, h);
    for (int i = 0; i < ARRAYSIZE(names); i++)
    {
        HTHEME t = OpenThemeData(0, names[i]); char c[141], head[60]; if (!t) { printf("no %ls\n", names[i]); continue; }
        for (int p = 0; p < 141; p++) c[p] = p && IsThemePartDefined(t, p, 0) ? '.' : look(t, p, 0); snprintf(head, 60, "%ls parts", names[i]); run(head, c, 141);
        static const char *what[] = { "true size", "drawn size", "content", "extent", "region", "text", "see-through" }; for (int w = 0; w < 7; w++)
        {   /* 没定义的部件别的函数答不答：o 成、e 失败、i 参数不对，see-through 答 0 或 1 */
            RECT r = { 10, 10, 50, 30 }, q; SIZE z; HRGN g = 0; for (int p = 0; p < 141; p++) { if (p && IsThemePartDefined(t, p, 0)) { c[p] = '.'; continue; } HRESULT hr = w < 2 ? GetThemePartSize(t, d, p, 0, 0, w ? TS_DRAW : TS_TRUE, &z) : w == 2 ? GetThemeBackgroundContentRect(t, d, p, 0, &r, &q) : w == 3 ? GetThemeBackgroundExtent(t, d, p, 0, &r, &q) : w == 4 ? GetThemeBackgroundRegion(t, d, p, 0, &r, &g) : w == 5 ? DrawThemeText(t, d, p, 0, L"x", 1, 0, 0, &r) : 0; if (g) DeleteObject(g); g = 0; c[p] = w == 6 ? '0' + (IsThemeBackgroundPartiallyTransparent(t, p, 0) != 0) : !hr ? 'o' : hr == E_FAIL ? 'e' : hr == E_INVALIDARG ? 'i' : '!'; }
            snprintf(head, 60, "%ls %s", names[i], what[w]); if (i < 4 || !wcscmp(names[i], L"Rebar") || !wcscmp(names[i], L"Window") || !wcscmp(names[i], L"Menu")) run(head, c, 141);
        }
        int first = 0; for (int p = 1; p < 60 && first < 3; p++) if (IsThemePartDefined(t, p, 0)) { first++; for (int s = 0; s < 141; s++) { int k = look(t, p, s); c[s] = IsThemePartDefined(t, p, s) ? '.' : k == 'e' ? 'e' : k == '!' ? '!' : 'd'; } snprintf(head, 60, "%ls %d states", names[i], p); run(head, c, 141); }
        for (int w = 0; w < 2 && !i; w++) { RECT r = { 10, 10, 50, 30 }, q; for (int s = 0; s < 141; s++) { HRESULT hr = w ? DrawThemeText(t, d, 1, s, L"x", 1, 0, 0, &r) : GetThemeBackgroundContentRect(t, d, 1, s, &r, &q); c[s] = !hr ? 'o' : hr == E_FAIL ? 'e' : '!'; } run(w ? "text by state" : "content by state", c, 141); }
        CloseThemeData(t);
    }
    return 0;
}
