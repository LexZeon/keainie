/* SPDX-License-Identifier: MIT
 * 带滚动条的窗口，大的小的都有：客户区让没让出滚动条的地方、点在哪答什么（WM_NCHITTEST，从左上往右下走的三行三列）、
 * GetScrollBarInfo 的状态和矩形（离窗口左上角多远）、边框和滚动条有没有互相压着（右边、下边最外面两点的颜色，窗口在自己的父窗口里）。
 * 文档「WM_NCHITTEST」「GetScrollBarInfo」「SCROLLBARINFO」没写放不下的时候怎样。滚动条在左边的（WS_EX_LEFTSCROLLBAR）没放进来。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#ifndef OBJID_VSCROLL
#define OBJID_VSCROLL ((LONG)0xFFFFFFFB)
#define OBJID_HSCROLL ((LONG)0xFFFFFFFA)
#endif
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }
static void pump(void) { MSG m; while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); }
static void walk(HWND h, RECT *r, int down, int at)
{
    int i, n = down ? r->bottom - r->top : r->right - r->left, last = 0, run = 0; printf(" %c%d:", down ? '|' : '-', at);
    for (i = 0; i < n; i++) { int hit = (int)SendMessageW(h, WM_NCHITTEST, 0, down ? MAKELPARAM(r->left + at, r->top + i) : MAKELPARAM(r->left + i, r->top + at)); if (run && hit != last) { printf("%dx%d,", last, run); run = 0; } last = hit; run++; }
    printf("%dx%d", last, run);
}
int main(void)
{
    static const struct { const char *name; DWORD style, ex; } kinds[] = {
        {"v", WS_CHILD | WS_VSCROLL, 0}, {"h", WS_CHILD | WS_HSCROLL, 0}, {"vh", WS_CHILD | WS_VSCROLL | WS_HSCROLL, 0}, {"thick_v", WS_CHILD | WS_THICKFRAME | WS_VSCROLL, 0}, {"thick_h", WS_CHILD | WS_THICKFRAME | WS_HSCROLL, 0}, {"thick_vh", WS_CHILD | WS_THICKFRAME | WS_VSCROLL | WS_HSCROLL, 0},
        {"border_v", WS_CHILD | WS_BORDER | WS_VSCROLL, 0}, {"border_h", WS_CHILD | WS_BORDER | WS_HSCROLL, 0}, {"border_vh", WS_CHILD | WS_BORDER | WS_VSCROLL | WS_HSCROLL, 0}, {"edge_v", WS_CHILD | WS_VSCROLL, WS_EX_CLIENTEDGE}, {"edge_vh", WS_CHILD | WS_VSCROLL | WS_HSCROLL, WS_EX_CLIENTEDGE}, {"caption_vh", WS_CHILD | WS_CAPTION | WS_VSCROLL | WS_HSCROLL, 0},
        {"dlg_v", WS_CHILD | WS_DLGFRAME | WS_VSCROLL, 0},
        {"popup_vh", WS_POPUP | WS_THICKFRAME | WS_VSCROLL | WS_HSCROLL, 0}, {"none", WS_CHILD | WS_BORDER, 0}};
    static const int sizes[][2] = {{100, 80}, {60, 30}, {30, 60}, {60, 16}, {60, 17}, {60, 18}, {60, 19}, {60, 20}, {17, 60}, {18, 60}, {19, 60}, {16, 60}, {20, 60}, {31, 60}, {60, 31}, {60, 32}, {14, 14}, {5, 60}, {60, 5}, {20, 20}, {36, 36}, {40, 24}};
    WNDCLASSW c = {0}; HWND top; unsigned k, i; int at, bar; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"ss"; c.hbrBackground = GetStockObject(WHITE_BRUSH); RegisterClassW(&c);
    top = CreateWindowExW(0, L"ss", L"", WS_POPUP | WS_VISIBLE, 10, 10, 300, 200, NULL, NULL, c.hInstance, NULL); pump();
    for (k = 0; k < sizeof kinds / sizeof *kinds; k++) for (i = 0; i < sizeof sizes / sizeof *sizes; i++) {
        HWND w = CreateWindowExW(kinds[k].ex, L"ss", L"", kinds[k].style | WS_VISIBLE, 50, 40, sizes[i][0], sizes[i][1], kinds[k].style & WS_CHILD ? top : NULL, NULL, c.hInstance, NULL); RECT r; POINT o = {0, 0}; HDC dc; int wide, high;
        pump(); GetWindowRect(w, &r); wide = r.right - r.left; high = r.bottom - r.top; ClientToScreen(w, &o);
        printf("ScrollSmall/%s_%dx%d\t%dx%d at %ld,%ld", kinds[k].name, sizes[i][0], sizes[i][1], wide, high, o.x - r.left, o.y - r.top); GetClientRect(w, &r); printf(" %ldx%ld ;", r.right, r.bottom); GetWindowRect(w, &r);
        for (at = 0; at < 3; at++) walk(w, &r, 0, high * (at * 4 + 1) / 10); for (at = 0; at < 3; at++) walk(w, &r, 1, wide * (at * 4 + 1) / 10); walk(w, &r, 0, high - 1); walk(w, &r, 1, wide - 1);
        for (bar = 0; bar < 2; bar++) { SCROLLBARINFO s = {0}; s.cbSize = sizeof s; GetScrollBarInfo(w, bar ? OBJID_HSCROLL : OBJID_VSCROLL, &s); if (s.rcScrollBar.right || s.rcScrollBar.bottom) OffsetRect(&s.rcScrollBar, -r.left, -r.top); printf(" ; %c %lx [%ld,%ld,%ld,%ld]", bar ? 'h' : 'v', s.rgstate[0], s.rcScrollBar.left, s.rcScrollBar.top, s.rcScrollBar.right, s.rcScrollBar.bottom); }
        if (kinds[k].style & WS_CHILD) { dc = GetWindowDC(w); printf(" ;"); for (at = 2; at; at--) printf(" %lx", GetPixel(dc, wide - at, high / 2)); printf(" /"); for (at = 2; at; at--) printf(" %lx", GetPixel(dc, wide / 2, high - at)); ReleaseDC(w, dc); }
        printf("\n"); fflush(stdout); DestroyWindow(w); pump();
    }
    printf("ScrollSmall/END\tok\n"); return 0;
}
