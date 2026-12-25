/* SPDX-License-Identifier: MIT
 * SetScrollInfo 的页（文档「SCROLLINFO」：nPage 是 UINT，「must specify a value from 0 to nMax - nMin +1」）给得离谱时怎么夹、藏不藏，
 * 和不要重画（redraw 是 FALSE）时藏不藏、显不显示：很小的 richedit 算出来的页是负数，藏了它又显示就没完没了。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static char line[4000]; static int on, depth, deepest, loop; static HWND w;
static void add(const char *s) { if (strlen(line) + strlen(s) + 1 < sizeof line) strcat(line, s); }
static int set(UINT mask, int min, int max, UINT page, BOOL redraw) { SCROLLINFO i = {sizeof i, mask, min, max, page, 0, 0}; return SetScrollInfo(w, SB_VERT, &i, redraw); }
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM wp, LPARAM lp)
{
    if (on && (m == WM_WINDOWPOSCHANGING || m == WM_NCCALCSIZE || m == WM_WINDOWPOSCHANGED || m == WM_SIZE || m == WM_NCPAINT || m == WM_ERASEBKGND)) { char s[40]; snprintf(s, sizeof s, "%x ", m); add(s); }
    if (loop && m == WM_SIZE && depth < 12) {
        depth++; if (depth > deepest) deepest = depth;
        set(SIF_RANGE | SIF_PAGE, 0, 20 + depth, (UINT)(loop == 1 ? -2 : loop == 2 ? 5 : 100), FALSE);
        if (!(GetWindowLongW(h, GWL_STYLE) & WS_VSCROLL)) ShowScrollBar(h, SB_VERT, TRUE);
        depth--; return 0;
    }
    return DefWindowProcW(h, m, wp, lp);
}
static void say(const char *id, int k)
{
    SCROLLINFO i = {sizeof i, SIF_ALL, 0, 0, 0, 0, 0}; RECT r; MSG m; BOOL got; on = 0; got = GetScrollInfo(w, SB_VERT, &i); GetClientRect(w, &r);
    printf("ScrollPage/%s_%d\t%sgot=%d %d..%d page=%x pos=%d bar=%d width=%ld\n", id, k, line, got, i.nMin, i.nMax, i.nPage, i.nPos, (GetWindowLongW(w, GWL_STYLE) & WS_VSCROLL) != 0, r.right);
    while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); line[0] = 0;
}
int main(void)
{
    static const UINT pages[] = {(UINT)-1, (UINT)-2, 0x80000000u, 0x80000001u, 0x7fffffffu, 0xffffu, 0x10005u, 21, 20, 0, (UINT)-100};
    WNDCLASSW c; HWND top; int k, start; memset(&c, 0, sizeof c); c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"sp"; RegisterClassW(&c);
    top = CreateWindowExW(0, L"sp", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 10, 10, 400, 300, NULL, NULL, GetModuleHandleW(NULL), NULL);
    for (start = 0; start < 2; start++) for (k = 0; k < (int)(sizeof pages / sizeof *pages); k++) {
        w = CreateWindowExW(0, L"sp", L"", WS_CHILD | WS_VISIBLE | (start ? WS_VSCROLL : 0), 0, 0, 200, 100, top, NULL, GetModuleHandleW(NULL), NULL);
        line[0] = 0; on = 1; set(SIF_RANGE | SIF_PAGE, 0, 20, pages[k], TRUE); say(start ? "shown" : "hidden", k);
        on = 1; set(SIF_PAGE, 0, 0, pages[k], TRUE); say(start ? "shown_page" : "hidden_page", k);
        DestroyWindow(w);
    }
    for (k = 0; k < 8; k++) { /* 不重画：k&1 用得着，k&2 先有条，k&4 带 SIF_DISABLENOSCROLL */
        w = CreateWindowExW(0, L"sp", L"", WS_CHILD | WS_VISIBLE | (k & 2 ? WS_VSCROLL : 0), 0, 0, 200, 100, top, NULL, GetModuleHandleW(NULL), NULL);
        line[0] = 0; on = 1; set(SIF_RANGE | SIF_PAGE | (k & 4 ? SIF_DISABLENOSCROLL : 0), 0, 20, k & 1 ? 5 : 30, FALSE); say("noredraw", k); DestroyWindow(w);
    }
    for (k = 1; k < 4; k++) {
        w = CreateWindowExW(0, L"sp", L"", WS_CHILD | WS_VISIBLE | WS_VSCROLL, 0, 0, 200, 100, top, NULL, GetModuleHandleW(NULL), NULL);
        line[0] = 0; deepest = 0; loop = k; SetWindowPos(w, NULL, 0, 0, 150, 90, SWP_NOZORDER); loop = 0; printf("ScrollPage/loop_deep_%d\t%d\n", k, deepest); say("loop", k); DestroyWindow(w);
    }
    DestroyWindow(top); printf("ScrollPage/END\tok\n"); return 0;
}
