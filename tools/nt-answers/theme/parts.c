// SPDX-License-Identifier: MIT
/* 主题里每一类、每个部件的数：多大、边距多少、字是什么颜色、哪些状态不一样。只经公开的 GetTheme* 问数字，不碰图片。
   x86_64-w64-mingw32-gcc -O1 parts.c -luxtheme -lgdi32 -luser32
   一行一样，后面列着和 0 号状态不同的状态。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <uxtheme.h>
#include <stdio.h>
#include <string.h>
static HTHEME (WINAPI *open_for)(HWND, LPCWSTR, UINT);
static const WCHAR *names[] = { L"BUTTON", L"COMBOBOX", L"EDIT", L"HEADER", L"LISTBOX", L"LISTVIEW", L"MENU", L"PROGRESS", L"REBAR", L"SCROLLBAR", L"SPIN", L"STATUS", L"TAB", L"TOOLBAR", L"TOOLTIP", L"TRACKBAR", L"TREEVIEW", L"WINDOW", L"DATEPICKER", L"MONTHCAL", L"LINK", L"NAVIGATION", L"TASKDIALOG", L"TEXTSTYLE", L"FLYOUT", L"CONTROLPANEL", L"EXPLORERBAR", L"AEROWIZARD", L"DRAGDROP", L"EMPTYMARKUP", L"PAGE", L"STATIC", L"DIALOG", L"GLOBALS", L"CARET", L"SEARCHBOX", L"TASKBAR", L"TASKBAND", L"TRAYNOTIFY", L"CLOCK", L"STARTPANEL", L"DWMWINDOW", L"COMPOSITEDWINDOW::WINDOW", L"ITEMSVIEW", L"EXPLORER::LISTVIEW", L"EXPLORER::TREEVIEW", L"EXPLORER::BUTTON", L"DARKMODE_EXPLORER::BUTTON", L"DARKMODE_EXPLORER::SCROLLBAR", L"DARKMODE_EXPLORER::TREEVIEW", L"DARKMODE_CFD::COMBOBOX", L"DARKMODE_ITEMSVIEW::HEADER", L"NOSUCH", L"NOSUCH::BUTTON", L"BUTTON;EDIT", L"NOSUCH;EDIT" };
enum { STATES = 21 };
/* 一样东西在各个状态下的说法，只写和 0 号不同的 */
static void line(const char *head, char v[STATES][120]) {
    int any = 0; for (int s = 0; s < STATES; s++) any |= v[s][0]; if (!any) return;
    printf("%s 0:%s", head, v[0][0] ? v[0] : "-"); for (int s = 1; s < STATES; s++) if (strcmp(v[s], v[0])) printf(" %d:%s", s, v[s][0] ? v[s] : "-"); printf("\n");
}
#define EACH(name, body) do { memset(v, 0, sizeof v); for (int s = 0; s < STATES; s++) { char *o = v[s]; (void)o; body; } snprintf(h, sizeof h, "%ls %d %s", cls, p, name); line(h, v); } while (0)
static void ask(const WCHAR *cls, int numbers) {
    HTHEME t = open_for(0, cls, 96); printf("open %ls %d\n", cls, t != 0); if (!t) return;
    static char v[STATES][120]; char h[200], n[40]; HTHEME at[3] = { open_for(0, cls, 120), open_for(0, cls, 144), open_for(0, cls, 192) }; static const int dpi[] = { 120, 144, 192 };
    printf("parts %ls", cls); for (int p = 0; p < 60; p++) { if (IsThemePartDefined(t, p, 0)) printf(" %d", p); int st = 0; for (int s = 1; s < 60; s++) st += IsThemePartDefined(t, p, s) != 0; if (st) printf("(%d states)", st); } printf("\n");
    for (int p = 0; p < 60 && numbers; p++) {
        if (p && !IsThemePartDefined(t, p, 0)) continue;
        SIZE z; MARGINS m; COLORREF c; int i; BOOL b; POINT pt; LOGFONTW lf; RECT r, in = { 0, 0, 100, 50 };
        static const char *how[] = { "min", "true", "draw" };
        for (int k = 0; k < 3; k++) { snprintf(n, 40, "size %s", how[k]); EACH(n, { if (!GetThemePartSize(t, 0, p, s, 0, k, &z)) sprintf(o, "%ldx%ld", z.cx, z.cy); }); }
        for (int d = 0; d < 3; d++) if (at[d]) { snprintf(n, 40, "size draw at %d", dpi[d]); EACH(n, { if (!GetThemePartSize(at[d], 0, p, s, 0, 2, &z)) sprintf(o, "%ldx%ld", z.cx, z.cy); }); }
        EACH("size draw in 100x50", { RECT q = in; if (!GetThemePartSize(t, 0, p, s, &q, 2, &z)) sprintf(o, "%ldx%ld", z.cx, z.cy); });
        EACH("content of 100x50", { if (!GetThemeBackgroundContentRect(t, 0, p, s, &in, &r)) sprintf(o, "%ld,%ld,%ld,%ld", r.left, r.top, r.right, r.bottom); });
        EACH("extent of 100x50", { if (!GetThemeBackgroundExtent(t, 0, p, s, &in, &r)) sprintf(o, "%ld,%ld,%ld,%ld", r.left, r.top, r.right, r.bottom); });
        EACH("see-through", { sprintf(o, "%d", IsThemeBackgroundPartiallyTransparent(t, p, s) != 0); });
        for (int q = 3601; q <= 3603; q++) { snprintf(n, 40, "margins %d", q); EACH(n, { if (!GetThemeMargins(t, 0, p, s, q, 0, &m)) sprintf(o, "%d,%d,%d,%d", m.cxLeftWidth, m.cxRightWidth, m.cyTopHeight, m.cyBottomHeight); }); if (at[2]) { snprintf(n, 40, "margins %d at 192", q); EACH(n, { if (!GetThemeMargins(at[2], 0, p, s, q, 0, &m)) sprintf(o, "%d,%d,%d,%d", m.cxLeftWidth, m.cxRightWidth, m.cyTopHeight, m.cyBottomHeight); }); } }
        for (int q = 3801; q <= 3830; q++) { snprintf(n, 40, "color %d", q); EACH(n, { if (!GetThemeColor(t, p, s, q, &c)) sprintf(o, "%02x%02x%02x", GetRValue(c), GetGValue(c), GetBValue(c)); }); }
        for (int q = 2401; q <= 2440; q++) { snprintf(n, 40, "int %d", q); EACH(n, { if (!GetThemeInt(t, p, s, q, &i)) sprintf(o, "%d", i); }); }
        for (int q = 4001; q <= 4020; q++) { snprintf(n, 40, "enum %d", q); EACH(n, { if (!GetThemeEnumValue(t, p, s, q, &i)) sprintf(o, "%d", i); }); }
        for (int q = 2201; q <= 2220; q++) { snprintf(n, 40, "bool %d", q); EACH(n, { if (!GetThemeBool(t, p, s, q, &b)) sprintf(o, "%d", b); }); }
        for (int q = 3401; q <= 3416; q++) { snprintf(n, 40, "position %d", q); EACH(n, { if (!GetThemePosition(t, p, s, q, &pt)) sprintf(o, "%ld,%ld", pt.x, pt.y); }); }
        static const int fonts[] = { 210, 801, 802, 803, 804, 805, 806, 807, 808, 809 };
        for (int q = 0; q < 10; q++) { snprintf(n, 40, "font %d", fonts[q]); EACH(n, { if (!GetThemeFont(t, 0, p, s, fonts[q], &lf)) sprintf(o, "%ls/%ld/%ld", lf.lfFaceName, lf.lfHeight, lf.lfWeight); }); }
        EACH("change to 1,2,3", { DWORD x[3] = { 0 }; int got = 0; for (int e = 1; e < 4; e++) got |= !GetThemeTransitionDuration(t, p, s, e, 6000, &x[e - 1]); if (got) sprintf(o, "%lu,%lu,%lu", x[0], x[1], x[2]); });
    }
    for (int d = 0; d < 3; d++) if (at[d]) CloseThemeData(at[d]); CloseThemeData(t);
}
int main(int n, char **v) {
    open_for = (void *)GetProcAddress(LoadLibraryA("uxtheme.dll"), "OpenThemeDataForDpi"); if (!open_for) { printf("no OpenThemeDataForDpi\n"); return 1; }
    int from = n > 1 ? atoi(v[1]) : 0, to = n > 2 ? atoi(v[2]) : (int)(sizeof names / sizeof *names);
    for (int i = from; i < to && i < (int)(sizeof names / sizeof *names); i++) ask(names[i], 1); return 0;
}
