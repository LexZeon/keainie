// SPDX-License-Identifier: MIT
/* 带主题的下拉列表自己画字时听谁的：父窗口在 WM_CTLCOLOREDIT 里给的字色、底色算不算，有焦点时要不要整条涂成选中色，
   自绘的那种先拿什么涂底；带编辑框的、列表框、微调、日期这些的边框几格粗，各处是不是系统色。
   x86_64-w64-mingw32-gcc -O1 combo.c -luxtheme -lcomctl32 -lgdi32 -luser32
   参数 v5 或 v6。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <uxtheme.h>
#include <stdio.h>
#include <string.h>
static HBRUSH blue; static int draws; static DWORD state; static int colored;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l) {
    if (colored && m >= WM_CTLCOLORMSGBOX && m <= WM_CTLCOLORSTATIC) { SetTextColor((HDC)a, RGB(200, 0, 0)); SetBkColor((HDC)a, RGB(1, 2, 200)); return (LRESULT)blue; }
    if (m == WM_DRAWITEM) { draws++; state = ((DRAWITEMSTRUCT *)l)->itemState; return 1; }
    if (m == WM_MEASUREITEM) { ((MEASUREITEMSTRUCT *)l)->itemHeight = 16; return 1; }
    return DefWindowProcA(w, m, a, l); }
static void pump(void) { MSG m; for (int i = 0; i < 10; i++) { while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m); Sleep(4); } }
static void act(void) { char p[MAX_PATH], f[MAX_PATH]; ULONG_PTR ck; GetTempPathA(MAX_PATH, p); snprintf(f, MAX_PATH, "%scombo.manifest", p); FILE *o = fopen(f, "w"); fprintf(o, "<?xml version='1.0' encoding='UTF-8' standalone='yes'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly><assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>"); fclose(o); ACTCTXA ac = { sizeof ac }; ac.lpSource = f; ActivateActCtx(CreateActCtxA(&ac), &ck); DeleteFileA(f); }
static HWND top;
static void look(const char *what, DWORD style, int focus, int off) {
    HWND c = CreateWindowA("COMBOBOX", "", WS_CHILD | WS_VISIBLE | CBS_HASSTRINGS | style, 20, 20, 120, 200, top, (HMENU)5, 0, 0); SendMessageA(c, CB_ADDSTRING, 0, (LPARAM)"HHHH"); SendMessageA(c, CB_SETCURSEL, 0, 0); EnableWindow(c, !off); SetFocus(focus ? c : top); pump(); draws = 0; RedrawWindow(c, 0, 0, RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN); GdiFlush();
    RECT r; GetClientRect(c, &r); HDC d = GetDC(c); int red = 0, bl = 0, high = 0, black = 0, white = 0; DWORD hc = GetSysColor(COLOR_HIGHLIGHT); for (int y = 0; y < r.bottom; y++) for (int x = 0; x < r.right; x++) { COLORREF p = GetPixel(d, x, y); int R = GetRValue(p), G = GetGValue(p), B = GetBValue(p); if (R > 150 && G < 60 && B < 60) red++; if (p == RGB(1, 2, 200)) bl++; if (p == hc) high++; if (R + G + B < 60) black++; if (p == RGB(255, 255, 255)) white++; }
    int all = r.right * r.bottom; printf("  %-28s text red %d dark %d; fill blue %d%% highlight %d%% white %d%%; drawitem %d state %lx\n", what, red > 5, black > 5, (bl * 100 / all + 5) / 10 * 10, (high * 100 / all + 5) / 10 * 10, (white * 100 / all + 5) / 10 * 10, draws != 0, state); ReleaseDC(c, d); DestroyWindow(c); state = 0; pump(); }
int main(int n, char **v) {
    setvbuf(stdout, 0, _IONBF, 0); if (n < 2 || strcmp(v[1], "v5")) act(); HMODULE cc = LoadLibraryA("comctl32.dll"); INITCOMMONCONTROLSEX ic = { sizeof ic, 0xffff }; ((BOOL (WINAPI *)(void *))GetProcAddress(cc, "InitCommonControlsEx"))(&ic); blue = CreateSolidBrush(RGB(1, 2, 200));
    WNDCLASSA wc = { 0 }; wc.lpfnWndProc = proc; wc.lpszClassName = "comboparent"; wc.hbrBackground = (HBRUSH)(COLOR_BTNFACE + 1); RegisterClassA(&wc); top = CreateWindowExA(WS_EX_TOPMOST, "comboparent", "t", WS_POPUP | WS_VISIBLE, 20, 20, 320, 260, 0, 0, 0, 0); SetForegroundWindow(top); SetActiveWindow(top); pump();
    for (colored = 0; colored < 2; colored++) { printf("parent %s\n", colored ? "gives colors" : "gives nothing"); look("list", CBS_DROPDOWNLIST, 0, 0); look("list with focus", CBS_DROPDOWNLIST, 1, 0); look("list off", CBS_DROPDOWNLIST, 0, 1); look("owner drawn list", CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED, 0, 0); look("owner drawn list with focus", CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED, 1, 0); look("edit", CBS_DROPDOWN, 0, 0); look("edit off", CBS_DROPDOWN, 0, 1); look("simple", CBS_SIMPLE, 0, 0); }
    return 0; }
