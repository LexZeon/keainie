// SPDX-License-Identifier: MIT
/* 带主题的控件问父窗口要底色刷子（WM_CTLCOLOR*），父窗口给哪种刷子时用、哪种时不用：系统的、自己建的、空心的、不给的。
   父窗口擦底时涂红、WM_PRINTCLIENT 时涂绿，看控件空白处最后是谁的颜色。父窗口自己画底的、只管擦底的、
   都交给 DefWindowProc 的、连窗口类也没有底色的、对话框、WM_PRINTCLIENT 时只在控件外面画的、只画控件左上角的，各问一遍。
   x86_64-w64-mingw32-gcc -O1 brush.c -luxtheme -lcomctl32 -lgdi32 -luser32
   参数 v5 或 v6；后面再跟一个 0 到 6 就只问那一种父窗口（在真 Windows 上一次跑全会超时）。每行开头是哪一种。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <uxtheme.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static int mode, asked, kind; static HBRUSH own_face, own_blue, own_window, pattern;
static const char *names[] = { "DefWindowProc", "system face", "own face", "own blue", "system window", "own window", "stock white", "hollow", "none", "pattern", "transparent text" };
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l) {
    if (m >= WM_CTLCOLORMSGBOX && m <= WM_CTLCOLORSTATIC) { asked++; switch (mode) { case 1: return (LRESULT)GetSysColorBrush(COLOR_BTNFACE); case 2: return (LRESULT)own_face; case 3: return (LRESULT)own_blue; case 4: return (LRESULT)GetSysColorBrush(COLOR_WINDOW); case 5: return (LRESULT)own_window; case 6: return (LRESULT)GetStockObject(WHITE_BRUSH); case 7: SetBkMode((HDC)a, TRANSPARENT); return (LRESULT)GetStockObject(NULL_BRUSH); case 8: return 0; case 9: return (LRESULT)pattern; case 10: { LRESULT r = DefWindowProcA(w, m, a, l); SetBkMode((HDC)a, TRANSPARENT); return r; } } }
    if ((m == WM_ERASEBKGND && kind < 2) || (m == WM_PRINTCLIENT && (!kind || kind > 4))) { RECT r; GetClientRect(w, &r); if (kind == 5) SetRect(&r, 0, 0, 10, 10); if (kind == 6) SetRect(&r, 20, 20, 24, 24); HBRUSH h = CreateSolidBrush(m == WM_ERASEBKGND ? RGB(255, 0, 0) : RGB(0, 255, 0)); FillRect((HDC)a, &r, h); DeleteObject(h); return m == WM_ERASEBKGND; }
    return kind == 4 ? DefDlgProcA(w, m, a, l) : DefWindowProcA(w, m, a, l); }
static void pump(void) { MSG m; for (int i = 0; i < 4; i++) { while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m); Sleep(2); } }
static const char *col(COLORREF c) { return c == RGB(255, 0, 0) ? "erase" : c == RGB(0, 255, 0) ? "print" : c == RGB(1, 2, 200) ? "blue" : c == RGB(9, 9, 9) ? "pattern" : c == RGB(7, 7, 7) ? "class" : c == GetSysColor(COLOR_BTNFACE) ? "face" : c == GetSysColor(COLOR_WINDOW) ? "window" : "own"; }
static void act(void) { char p[MAX_PATH], f[MAX_PATH]; ULONG_PTR ck; GetTempPathA(MAX_PATH, p); snprintf(f, MAX_PATH, "%sbrush.manifest", p); FILE *o = fopen(f, "w"); fprintf(o, "<?xml version='1.0' encoding='UTF-8' standalone='yes'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly><assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>"); fclose(o); ACTCTXA ac = { sizeof ac }; ac.lpSource = f; ActivateActCtx(CreateActCtxA(&ac), &ck); DeleteFileA(f); }
/* 看哪一点：空白处；组框看字的底 */
static const struct { const char *n, *cls, *text; DWORD st, ex; int off, x, y; } t[] = { { "push corner", "BUTTON", "", 0, 0, 0, 0, 0 }, { "check", "BUTTON", "", BS_AUTOCHECKBOX, 0, 0, 90, 4 }, { "radio", "BUTTON", "", BS_AUTORADIOBUTTON, 0, 0, 90, 4 }, { "check off", "BUTTON", "", BS_AUTOCHECKBOX, 0, 1, 90, 4 }, { "group text", "BUTTON", "          ", BS_GROUPBOX, 0, 0, 14, 8 }, { "group inside", "BUTTON", "x", BS_GROUPBOX, 0, 0, 60, 24 }, { "split corner", "BUTTON", "", 12, 0, 0, 0, 0 }, { "command link", "BUTTON", "", 14, 0, 0, 60, 24 }, { "static", "STATIC", "", 0, 0, 0, 60, 10 }, { "read only", "EDIT", "", ES_READONLY, 0, 0, 60, 10 }, { "edit off", "EDIT", "", 0, 0, 1, 60, 10 }, { "track", TRACKBAR_CLASSA, "", 0, 0, 0, 2, 38 }, { "link", "SysLink", "", 0, 0, 0, 60, 10 }, { "tab beside", WC_TABCONTROLA, "", 0, 0, 0, 90, 2 }, { "combo list off", "COMBOBOX", "", CBS_DROPDOWNLIST, 0, 1, 0, 0 } };
int main(int n, char **v) {
    setvbuf(stdout, 0, _IONBF, 0); if (n < 2 || strcmp(v[1], "v5")) act(); HMODULE cc = LoadLibraryA("comctl32.dll"); INITCOMMONCONTROLSEX ic = { sizeof ic, 0xffff }; ((BOOL (WINAPI *)(void *))GetProcAddress(cc, "InitCommonControlsEx"))(&ic);
    own_face = CreateSolidBrush(GetSysColor(COLOR_BTNFACE)); own_blue = CreateSolidBrush(RGB(1, 2, 200)); own_window = CreateSolidBrush(GetSysColor(COLOR_WINDOW)); { HDC s = GetDC(0), d = CreateCompatibleDC(s); HBITMAP b = CreateCompatibleBitmap(s, 8, 8); SelectObject(d, b); RECT r = { 0, 0, 8, 8 }; HBRUSH h = CreateSolidBrush(RGB(9, 9, 9)); FillRect(d, &r, h); DeleteDC(d); ReleaseDC(0, s); pattern = CreatePatternBrush(b); }
    static const char *kinds[] = { "paints both", "only erases", "leaves both to DefWindowProc", "has no class brush", "dialog", "prints beside the control", "prints a corner of the control" }; for (kind = 0; kind < 7; kind++) { if (n > 2 ? kind != atoi(v[2]) : !strcmp(n > 1 ? v[1] : "", "v5") && kind != 0 && kind != 2) continue;
        WNDCLASSA wc = { 0 }; char name[20]; sprintf(name, "brushparent%d", kind); wc.lpfnWndProc = proc; wc.lpszClassName = name; if (kind == 2) wc.hbrBackground = CreateSolidBrush(RGB(7, 7, 7)); if (kind == 4) wc.cbWndExtra = DLGWINDOWEXTRA; RegisterClassA(&wc); HWND w = CreateWindowExA(WS_EX_TOPMOST, name, "t", WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, 20, 20, 320, 220, 0, 0, 0, 0); pump(); printf("parent %d %s\n", kind, kinds[kind]);
        for (int i = 0; i < sizeof t / sizeof *t; i++) { printf("%d %s:", kind, t[i].n); for (mode = 0; mode < 11; mode++) { if (kind && mode != 0 && mode != 1 && mode != 3 && mode != 7 && mode != 8) continue; HDC d = GetDC(w); RECT all = { 0, 0, 320, 220 }; HBRUSH before = CreateSolidBrush(RGB(5, 5, 5)); FillRect(d, &all, before); DeleteObject(before); ReleaseDC(w, d); HWND q = CreateWindowExA(t[i].ex, t[i].cls, t[i].text, WS_CHILD | WS_VISIBLE | t[i].st, 20, 20, 100, 40, w, (HMENU)5, 0, 0); if (t[i].off) EnableWindow(q, 0); pump(); asked = 0; RedrawWindow(q, 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW); GdiFlush(); d = GetWindowDC(q); COLORREF c = GetPixel(d, t[i].x, t[i].y); printf(" %s=%s", names[mode], c == RGB(5, 5, 5) ? "untouched" : col(c)); if (!asked) printf("(not asked)"); ReleaseDC(q, d); DestroyWindow(q); pump(); } printf("\n"); }
        DestroyWindow(w); pump(); }
    return 0; }
