// SPDX-License-Identifier: MIT
/* 主题是不是开着；工具栏、分组框、标签、复选框自己的底谁来画（父窗口画红底，先在控件要出现的地方画一块蓝，再让控件出来，看空白处是什么颜色）。
   Windows 8 起主题关不掉，新程序（SWT、WinForms、Qt）都当它开着。
   x86_64-w64-mingw32-gcc -O1 theme.c -luxtheme -lcomctl32 -lgdi32 -luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <uxtheme.h>
#include <shlwapi.h>
#include <stdio.h>
#pragma comment(linker, "\"/manifestdependency:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='amd64' publicKeyToken='6595b64144ccf1df' language='*'\"")
static int er, pc, cd; static int zero;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l) {
    if (m == WM_ERASEBKGND) { if ((HDC)a) { er++; if (zero) return 1; RECT r; GetClientRect(w, &r); HBRUSH b = CreateSolidBrush(RGB(255, 0, 0)); FillRect((HDC)a, &r, b); DeleteObject(b); return 1; } }
    if (m == WM_PRINTCLIENT) { pc++; RECT r; GetClientRect(w, &r); HBRUSH b = CreateSolidBrush(RGB(0, 255, 0)); FillRect((HDC)a, &r, b); DeleteObject(b); return 0; }
    return DefWindowProcA(w, m, a, l);
}
static void pump(void) { MSG m; for (int i = 0; i < 20; i++) { while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m); Sleep(5); } }
static const char *col(COLORREF c) { static char b[32]; if (c == RGB(255, 0, 0)) return "parent WM_ERASEBKGND"; if (c == RGB(0, 255, 0)) return "parent WM_PRINTCLIENT"; if (c == RGB(0, 0, 255)) return "LEFT UNPAINTED"; if (c == GetSysColor(COLOR_BTNFACE)) return "button face"; if (c == GetSysColor(COLOR_WINDOW)) return "window"; sprintf(b, "%06lx", c); return b; }
int main(void) {
    /* 清单没嵌进来的编译器：自己开一个用第 6 版公共控件的上下文 */
    char p[MAX_PATH], f[MAX_PATH]; GetTempPathA(MAX_PATH, p); snprintf(f, MAX_PATH, "%stheme-test.manifest", p); FILE *o = fopen(f, "w"); fprintf(o, "<?xml version='1.0' encoding='UTF-8' standalone='yes'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly><assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>"); fclose(o);
    ACTCTXA ac = { sizeof ac }; ac.lpSource = f; HANDLE h = CreateActCtxA(&ac); ULONG_PTR ck; ActivateActCtx(h, &ck); HMODULE cc = LoadLibraryA("comctl32.dll"); DLLVERSIONINFO vi = { sizeof vi }; ((HRESULT (CALLBACK *)(void *))GetProcAddress(cc, "DllGetVersion"))(&vi); printf("comctl32 %lu\n", vi.dwMajorVersion);
    INITCOMMONCONTROLSEX ic = { sizeof ic, ICC_WIN95_CLASSES | ICC_COOL_CLASSES }; ((BOOL (WINAPI *)(void *))GetProcAddress(cc, "InitCommonControlsEx"))(&ic);
    WCHAR n[260] = L"", c[260] = L"", z[260] = L""; HRESULT hr = GetCurrentThemeName(n, 260, c, 260, z, 260); WCHAR *b = wcsrchr(n, '\\'); printf("IsThemeActive %d IsAppThemed %d GetThemeAppProperties %lx GetCurrentThemeName %08lx %ls %ls\n", IsThemeActive(), IsAppThemed(), GetThemeAppProperties(), hr, b ? b + 1 : n, c); BOOL dwm = 0; HMODULE d = LoadLibraryA("dwmapi.dll"); ((HRESULT (WINAPI *)(BOOL *))GetProcAddress(d, "DwmIsCompositionEnabled"))(&dwm); printf("DwmIsCompositionEnabled %d\n", dwm);
    const WCHAR *k[] = { L"BUTTON", L"TOOLBAR", L"TAB", L"EDIT", L"COMBOBOX", L"TREEVIEW", L"LISTVIEW", L"HEADER", L"SCROLLBAR", L"PROGRESS", L"TRACKBAR", L"MENU", L"WINDOW", L"REBAR", L"STATUS", L"TOOLTIP", L"SPIN", L"EXPLORER::TREEVIEW", L"TASKDIALOG", L"TEXTSTYLE" }; for (int i = 0; i < 20; i++) { HTHEME t = OpenThemeData(0, k[i]); printf("OpenThemeData %-20ls %s\n", k[i], t ? "yes" : "no"); if (t) CloseThemeData(t); }
    WNDCLASSA wc = { 0 }; wc.lpfnWndProc = proc; wc.lpszClassName = "tparent"; RegisterClassA(&wc);
    struct { const char *what, *cls; DWORD st; } t[] = { { "toolbar", TOOLBARCLASSNAMEA, CCS_NORESIZE | CCS_NOPARENTALIGN | CCS_NODIVIDER }, { "toolbar flat", TOOLBARCLASSNAMEA, CCS_NORESIZE | CCS_NOPARENTALIGN | CCS_NODIVIDER | TBSTYLE_FLAT }, { "toolbar transparent", TOOLBARCLASSNAMEA, CCS_NORESIZE | CCS_NOPARENTALIGN | CCS_NODIVIDER | TBSTYLE_TRANSPARENT }, { "toolbar flat transparent", TOOLBARCLASSNAMEA, CCS_NORESIZE | CCS_NOPARENTALIGN | CCS_NODIVIDER | TBSTYLE_FLAT | TBSTYLE_TRANSPARENT }, { "group box", "BUTTON", BS_GROUPBOX }, { "check box", "BUTTON", BS_CHECKBOX }, { "push button corner", "BUTTON", 0 }, { "static", "STATIC", 0 }, { "trackbar", TRACKBAR_CLASSA, 0 }, { "tab body", WC_TABCONTROLA, 0 }, { "progress", PROGRESS_CLASSA, 0 } };
    for (zero = 0; zero < 2; zero++) { printf("parent %s\n", zero ? "answers WM_ERASEBKGND without painting" : "paints in WM_ERASEBKGND");
    for (int i = 0; i < sizeof t / sizeof *t; i++) {
        HWND w = CreateWindowExA(WS_EX_TOPMOST, "tparent", "t", WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, 20, 20, 300, 200, 0, 0, 0, 0); pump(); HDC dc = GetDC(w); RECT r = { 0, 0, 300, 200 }; HBRUSH bl = CreateSolidBrush(RGB(0, 0, 255)); FillRect(dc, &r, bl); GdiFlush(); er = pc = 0;
        HWND q = CreateWindowExA(0, t[i].cls, "", WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | t[i].st, 20, 20, 200, 100, w, 0, 0, 0); pump(); int x = !strcmp(t[i].what, "push button corner") ? 20 : 20 + 150, y = !strcmp(t[i].what, "push button corner") ? 20 : 20 + 70; HDC qc = GetDC(q); COLORREF g = GetPixel(qc, x - 20, y - 20); ReleaseDC(q, qc); printf("  %-26s blank area: %-24s asked parent erase %s printclient %s\n", t[i].what, col(g), er ? "yes" : "no", pc ? "yes" : "no"); ReleaseDC(w, dc); DeleteObject(bl); DestroyWindow(w); pump(); } }
    DeleteFileA(f); return 0;
}
