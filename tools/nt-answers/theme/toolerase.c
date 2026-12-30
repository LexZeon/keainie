// SPDX-License-Identifier: MIT
/* 工具栏擦底的通知：带 TBSTYLE_CUSTOMERASE 的发 NM_CUSTOMDRAW，阶段 CDDS_PREERASE，程序照里头的矩形自己画底（Eclipse 的 SWT 就这样）。
   两版公共控件 × 扁平、透明、自己擦的八种组合 × 双缓冲开不开 × 程序画了说跳过、画了照常、不管，各看整块重画和只重画一角：
   通知的次序、矩形、DC 是不是工具栏自己的、裁到哪，父窗口还收到什么，最后几点是什么颜色。
   父窗口擦底涂红、WM_PRINTCLIENT 涂绿，通知里涂蓝；事先整块涂黄。 -lcomctl32 -lgdi32 -luser32，参数 v5 或 v6 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
static int recording, how; static char said[1200]; static HWND bar;
static void say(const char *s) { size_t n = strlen(said); if (recording && n + strlen(s) + 3 < sizeof said) { strcat(said, " | "); strcat(said, s); } }
static void fill(HDC d, const RECT *r, COLORREF c) { HBRUSH b = CreateSolidBrush(c); FillRect(d, r, b); DeleteObject(b); }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l) {
    RECT r; char b[160];
    if (m == WM_ERASEBKGND || m == WM_PRINTCLIENT) {
        GetClientRect(w, &r); fill((HDC)a, &r, m == WM_ERASEBKGND ? RGB(255, 0, 0) : RGB(0, 255, 0)); say(m == WM_ERASEBKGND ? "ERASE" : "PRINT"); return 1; }
    if (m == WM_NOTIFY && ((NMHDR *)l)->code == NM_CUSTOMDRAW) {
        NMTBCUSTOMDRAW *c = (NMTBCUSTOMDRAW *)l; RECT k; DWORD s = c->nmcd.dwDrawStage;
        if (s & CDDS_ITEM) return CDRF_DODEFAULT;
        GetClipBox(c->nmcd.hdc, &k); r = c->nmcd.rc;
        snprintf(b, sizeof b, "stage %lx rc %ld,%ld,%ld,%ld own %d clip %ld,%ld,%ld,%ld item %lx", s, r.left, r.top, r.right, r.bottom, WindowFromDC(c->nmcd.hdc) == bar, k.left, k.top, k.right, k.bottom, (DWORD)c->nmcd.dwItemSpec);
        say(b);
        if (s == CDDS_PREERASE && how) { GetClientRect(bar, &k); fill(c->nmcd.hdc, IsRectEmpty(&r) ? &k : &r, RGB(0, 0, 255)); if (how == 1) return CDRF_SKIPDEFAULT; }
        return CDRF_DODEFAULT; }
    return DefWindowProcA(w, m, a, l); }
static void pump(void) { MSG m; for (int i = 0; i < 6; i++) { while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m); Sleep(3); } }
static const char *col(COLORREF c) {
    return c == RGB(255, 0, 0) ? "red" : c == RGB(0, 255, 0) ? "green" : c == RGB(0, 0, 255) ? "blue" : c == RGB(255, 255, 0) ? "yellow" : c == 0 ? "black" : c == GetSysColor(COLOR_BTNFACE) ? "face" : c == CLR_INVALID ? "none" : "other"; }
static void see(const char *what) {
    HDC d = GetDC(bar); printf("    %-6s%s\n           far %s corner %s low %s\n", what, said, col(GetPixel(d, 150, 40)), col(GetPixel(d, 190, 50)), col(GetPixel(d, 60, 52))); ReleaseDC(bar, d); said[0] = 0; }
static void six(void) {
    char p[MAX_PATH], f[MAX_PATH]; ULONG_PTR ck; GetTempPathA(MAX_PATH - 20, p); snprintf(f, MAX_PATH, "%stoolerase.manifest", p); FILE *o = fopen(f, "w");
    fprintf(o, "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>");
    fclose(o); ACTCTXA c = { sizeof c }; c.lpSource = f; HANDLE h = CreateActCtxA(&c); if (h == INVALID_HANDLE_VALUE || !ActivateActCtx(h, &ck)) printf("no version 6 %lu\n", GetLastError()); DeleteFileA(f); }
int main(int n, char **v) {
    setvbuf(stdout, 0, _IONBF, 0); if (n > 1 && !strcmp(v[1], "v6")) six();
    HMODULE cc = LoadLibraryA("comctl32.dll"); INITCOMMONCONTROLSEX ic = { sizeof ic, ICC_BAR_CLASSES }; ((BOOL (WINAPI *)(void *))GetProcAddress(cc, "InitCommonControlsEx"))(&ic);
    WNDCLASSA k = { 0, proc, 0, 0, 0, 0, 0, 0, 0, "toolerase" }; RegisterClassA(&k);
    HWND w = CreateWindowExA(WS_EX_TOPMOST, "toolerase", "t", WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, 20, 20, 320, 200, 0, 0, 0, 0); pump();
    for (int st = 0; st < 8; st++) for (int twice = 0; twice < 2; twice++) for (how = 0; how < 3; how++) {
        if (how && !(st & 4)) continue;
        DWORD s = (st & 1 ? TBSTYLE_FLAT : 0) | (st & 2 ? TBSTYLE_TRANSPARENT : 0) | (st & 4 ? TBSTYLE_CUSTOMERASE : 0); RECT r = { 0, 0, 200, 60 }, part = { 140, 30, 170, 45 };
        bar = CreateWindowExA(0, TOOLBARCLASSNAMEA, "", WS_CHILD | WS_VISIBLE | CCS_NORESIZE | CCS_NOPARENTALIGN | CCS_NODIVIDER | s, 20, 20, 200, 60, w, (HMENU)5, 0, 0);
        SendMessageA(bar, TB_BUTTONSTRUCTSIZE, sizeof(TBBUTTON), 0); if (twice) SendMessageA(bar, TB_SETEXTENDEDSTYLE, 0, TBSTYLE_EX_DOUBLEBUFFER);
        TBBUTTON b[2] = { { I_IMAGENONE, 1, TBSTATE_ENABLED, BTNS_BUTTON, { 0 }, 0, (INT_PTR)"A" }, { I_IMAGENONE, 2, TBSTATE_ENABLED, BTNS_BUTTON, { 0 }, 0, (INT_PTR)"B" } }; SendMessageA(bar, TB_ADDBUTTONSA, 2, (LPARAM)b); pump();
        printf("%s%s%s%sprogram %s\n", st & 1 ? "flat " : "", st & 2 ? "transparent " : "", st & 4 ? "erases " : "", twice ? "buffered " : "", how == 0 ? "leaves it" : how == 1 ? "paints and skips" : "paints");
        HDC d = GetDC(bar); fill(d, &r, RGB(255, 255, 0)); recording = 1; RedrawWindow(bar, 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW); recording = 0; GdiFlush(); see("whole");
        fill(d, &r, RGB(255, 255, 0)); recording = 1; RedrawWindow(bar, &part, 0, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW); recording = 0; GdiFlush(); see("part");
        fill(d, &r, RGB(255, 255, 0)); recording = 1; RedrawWindow(bar, &part, 0, RDW_INVALIDATE | RDW_UPDATENOW); recording = 0; GdiFlush(); see("keep");
        fill(d, &r, RGB(255, 255, 0)); recording = 1; LRESULT e = SendMessageA(bar, WM_ERASEBKGND, (WPARAM)d, 0); recording = 0; GdiFlush(); printf("    erase answers %d\n", (int)e); see("erase");
        HDC md = CreateCompatibleDC(d); HBITMAP bm = CreateCompatibleBitmap(d, 200, 60); HGDIOBJ old = SelectObject(md, bm); fill(md, &r, RGB(255, 255, 0)); recording = 1; SendMessageA(bar, WM_PRINTCLIENT, (WPARAM)md, PRF_CLIENT | PRF_ERASEBKGND); recording = 0; GdiFlush();
        printf("    print %s\n           far %s low %s\n", said, col(GetPixel(md, 150, 40)), col(GetPixel(md, 60, 52))); said[0] = 0; SelectObject(md, old); DeleteObject(bm); DeleteDC(md);
        ReleaseDC(bar, d); DestroyWindow(bar); pump(); }
    puts("end"); return 0; }
