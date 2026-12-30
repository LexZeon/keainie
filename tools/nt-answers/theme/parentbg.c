// SPDX-License-Identifier: MIT
/* 请父窗口画底（DrawThemeParentBackground、Ex 的几个选项）：父窗口画了、没画、只画一角、画在外面，
   各发哪些消息、谁的刷子算数、答什么。画到内存 DC 里，事先涂成灰 9,9,9。
   x86_64-w64-mingw32-gcc -O1 parentbg.c -luxtheme -lgdi32 -luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <uxtheme.h>
#include <stdio.h>
#include <string.h>
static int kind, gives, saying; static char said[400]; static HBRUSH blue;
static const char *kinds[] = { "paints both", "only erases", "only erases, says no", "only prints", "leaves both", "leaves both, no class brush", "dialog", "prints outside", "prints a corner", "prints the same color", "prints text only", "erases a corner" };
static void say(const char *s) { if (saying) { strcat(said, " "); strcat(said, s); } }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l) {
    if (m == WM_CTLCOLORSTATIC || m == WM_CTLCOLORDLG || m == WM_CTLCOLORBTN) { say(m == WM_CTLCOLORSTATIC ? "STATIC" : m == WM_CTLCOLORBTN ? "BTN" : "DLG"); if (m == WM_CTLCOLORSTATIC && saying && gives) return gives == 1 ? (LRESULT)blue : gives == 2 ? (LRESULT)GetStockObject(NULL_BRUSH) : 0; }
    if (m == WM_ERASEBKGND || m == WM_PRINTCLIENT) { say(m == WM_ERASEBKGND ? "ERASE" : "PRINT"); if (saying) { RECT r; GetClientRect(w, &r); int paint = m == WM_ERASEBKGND ? kind <= 2 || kind == 11 : kind == 0 || kind == 3 || (kind > 6 && kind < 11); if (paint) { if (kind == 7) SetRect(&r, 0, 0, 10, 10); if (kind == 8 || kind == 11) SetRect(&r, 20, 20, 24, 24); if (kind == 10) { SetBkMode((HDC)a, TRANSPARENT); TextOutA((HDC)a, 60, 30, "x", 1); return 0; } HBRUSH h = CreateSolidBrush(m == WM_ERASEBKGND ? RGB(255, 0, 0) : kind == 9 ? RGB(9, 9, 9) : RGB(0, 255, 0)); FillRect((HDC)a, &r, h); DeleteObject(h); return m == WM_ERASEBKGND && kind != 2; } } }
    return kind == 6 ? DefDlgProcA(w, m, a, l) : DefWindowProcA(w, m, a, l); }
static const char *col(COLORREF c) { return c == RGB(255, 0, 0) ? "erase" : c == RGB(0, 255, 0) ? "print" : c == RGB(1, 2, 200) ? "blue" : c == RGB(9, 9, 9) ? "untouched" : c == RGB(7, 7, 7) ? "class" : c == GetSysColor(COLOR_BTNFACE) ? "face" : c == GetSysColor(COLOR_WINDOW) ? "window" : "other"; }
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); blue = CreateSolidBrush(RGB(1, 2, 200)); HDC s = GetDC(0), dc = CreateCompatibleDC(s); HBITMAP bm = CreateCompatibleBitmap(s, 100, 40); SelectObject(dc, bm); HRESULT (WINAPI *ex)(HWND, HDC, DWORD, const RECT *) = (void *)GetProcAddress(LoadLibraryA("uxtheme.dll"), "DrawThemeParentBackgroundEx");
    for (kind = 0; kind < 12; kind++) { WNDCLASSA wc = { 0 }; char name[30]; sprintf(name, "parentbg%d", kind); wc.lpfnWndProc = proc; wc.lpszClassName = name; if (kind == 4 || kind == 1) wc.hbrBackground = CreateSolidBrush(RGB(7, 7, 7)); if (kind == 6) wc.cbWndExtra = DLGWINDOWEXTRA; RegisterClassA(&wc); HWND w = CreateWindowA(name, "", WS_POPUP, 20, 20, 300, 200, 0, 0, 0, 0), c = CreateWindowA("STATIC", "", WS_CHILD, 20, 20, 100, 40, w, 0, 0, 0); printf("parent %s\n", kinds[kind]);
        for (int f = -1; f < 7; f++) for (gives = 0; gives < 4; gives++) { if (gives && f != -1 && f != 2 && f != 6) continue; RECT all = { 0, 0, 100, 40 }, part = { 30, 0, 100, 40 }; for (int cut = 0; cut < (gives ? 1 : 2); cut++) { HBRUSH g = CreateSolidBrush(RGB(9, 9, 9)); FillRect(dc, &all, g); DeleteObject(g); said[0] = 0; saying = 1; HRESULT h = f < 0 ? DrawThemeParentBackground(c, dc, cut ? &part : 0) : ex(c, dc, f, cut ? &part : 0); saying = 0; static const char *gave[] = { "", ", blue", ", hollow", ", none" }; printf("  %s%d%s%s: %lx%s; %s %s\n", f < 0 ? "plain " : "flags ", f < 0 ? 0 : f, cut ? " part" : "", gave[gives], h, said, col(GetPixel(dc, 2, 2)), col(GetPixel(dc, 90, 30))); } }
        DestroyWindow(w); }
    return 0; }
