/* SPDX-License-Identifier: MIT
 * 显示着的窗口（顶层的 MovePaint、父窗口里的 MoveKid）挪了、改了大小、换了边框（文档「SetWindowPos」「MoveWindow」「WM_NCCALCSIZE」「Window Class Styles」）：当场发哪些
 * WM_NCPAINT、WM_ERASEBKGND，它自己和两个子窗口欠哪些要画的，原来画着的还在不在。
 * 每行：状态_类的样式_动作，当场的消息；欠的（GetUpdateRgn 的矩形）top、a、b；几点的颜色（M 原来画着的，E 擦过的，- 没有）；取消息时的。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#define MARK RGB(200, 30, 40)
#define BACK RGB(20, 130, 90)
static char text[4000]; static int on, len, calc; static HWND top, a, b, host;
static void put(const char *f, ...) { va_list v; if (!on) return; va_start(v, f); len += vsnprintf(text + len, sizeof text - len, f, v); va_end(v); }
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    const char *who = h == top ? "" : h == a ? "a." : h == b ? "b." : "host."; RECT r; PAINTSTRUCT ps;
    if (m == WM_NCPAINT) { if (w == 1) put(" %snc", who); else { RECT o; GetWindowRect(h, &o); GetRgnBox((HRGN)w, &r); OffsetRect(&r, -o.left, -o.top); put(" %snc[%ld,%ld,%ld,%ld]", who, r.left, r.top, r.right, r.bottom); } }
    if (m == WM_ERASEBKGND) { GetClipBox((HDC)w, &r); put(" %serase[%ld,%ld,%ld,%ld]", who, r.left, r.top, r.right, r.bottom); }
    if (m == WM_PAINT) { put(" %spaint", who); BeginPaint(h, &ps); put("[%ld,%ld,%ld,%ld]", ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom); EndPaint(h, &ps); return 0; }
    if (m == WM_NCCALCSIZE && w && calc && h == top) { DefWindowProcW(h, m, w, l); return calc; }
    return DefWindowProcW(h, m, w, l);
}
static void pump(void) { MSG m; int i; for (i = 0; i < 2; i++) { while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(2); } }
static void owed(HWND h)
{
    HRGN g = CreateRectRgn(0, 0, 0, 0); static char room[4000]; RGNDATA *d = (RGNDATA *)room; RECT *r = (RECT *)d->Buffer; DWORD i; GetUpdateRgn(h, g, FALSE); GetRegionData(g, sizeof room, d);
    if (!d->rdh.nCount) put(" 0"); else { put(" "); for (i = 0; i < d->rdh.nCount; i++) put("[%ld,%ld,%ld,%ld]", r[i].left, r[i].top, r[i].right, r[i].bottom); } DeleteObject(g);
}
static void dot(HWND h, int x, int y) { HDC dc = GetDC(h); COLORREF c = GetPixel(dc, x, y); ReleaseDC(h, dc); put("%c", c == MARK ? 'M' : c == BACK ? 'E' : c == CLR_INVALID ? '-' : '?'); }
static void fill(HWND h) { HDC dc = GetDC(h); HBRUSH k = CreateSolidBrush(MARK); RECT r; GetClientRect(h, &r); FillRect(dc, &r, k); ReleaseDC(h, dc); DeleteObject(k); }
#define N (SWP_NOZORDER | SWP_NOACTIVATE)
static const struct { const char *name; int x, y, w, h; UINT flags; } acts[] = {
    {"near", 230, 170, 0, 0, N | SWP_NOSIZE}, {"far", 500, 400, 0, 0, N | SWP_NOSIZE}, {"move_nocopy", 230, 170, 0, 0, N | SWP_NOSIZE | SWP_NOCOPYBITS}, {"move_noredraw", 230, 170, 0, 0, N | SWP_NOSIZE | SWP_NOREDRAW},
    {"move_defer", 230, 170, 0, 0, N | SWP_NOSIZE | SWP_DEFERERASE}, {"move_frame", 230, 170, 0, 0, N | SWP_NOSIZE | SWP_FRAMECHANGED}, {"frame", 0, 0, 0, 0, N | SWP_NOSIZE | SWP_NOMOVE | SWP_FRAMECHANGED},
    {"none", 0, 0, 0, 0, N | SWP_NOSIZE | SWP_NOMOVE}, {"grow", 200, 150, 240, 190, N}, {"wider", 200, 150, 240, 160, N}, {"taller", 200, 150, 200, 190, N}, {"shrink", 200, 150, 160, 130, N}, {"grow_move", 230, 170, 240, 190, N}, {"shrink_move", 230, 170, 160, 130, N},
    {"wider_shorter", 200, 150, 240, 130, N}, {"grow_nocopy", 200, 150, 240, 190, N | SWP_NOCOPYBITS}, {"grow_noredraw", 200, 150, 240, 190, N | SWP_NOREDRAW}, {"grow_defer", 200, 150, 240, 190, N | SWP_DEFERERASE}, {"grow_frame", 200, 150, 240, 190, N | SWP_FRAMECHANGED},
    {"left", 180, 150, 220, 160, N}, {"up", 200, 130, 200, 180, N}, {"partly_off", -60, 150, 0, 0, N | SWP_NOSIZE}, {"off", -900, 150, 0, 0, N | SWP_NOSIZE}, {"partly_off_back", -60, 150, 0, 0, N | SWP_NOSIZE}, {"off_back", -900, 150, 0, 0, N | SWP_NOSIZE}};
static DWORD kid;
static void line(const char *state, const char *style, UINT cs, DWORD ws, int how, int i)
{
    WCHAR name[40]; WNDCLASSW c = {0}; RECT part = {20, 20, 60, 50}; int back = i >= 23; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.style = cs; c.hbrBackground = CreateSolidBrush(BACK); wsprintfW(name, L"M%u", cs); c.lpszClassName = name; RegisterClassW(&c);
    if (kid) { host = CreateWindowExW(0, name, L"", WS_POPUP | kid, 0, 0, 640, 480, NULL, NULL, c.hInstance, NULL); ShowWindow(host, SW_SHOWNA); }
    top = CreateWindowExW(0, name, L"", (kid ? WS_CHILD : WS_POPUP) | WS_DLGFRAME | ws, 200, 150, 200, 160, kid ? host : NULL, NULL, c.hInstance, NULL);
    a = CreateWindowExW(0, name, L"", WS_CHILD | WS_VISIBLE | WS_BORDER, 10, 10, 60, 40, top, NULL, c.hInstance, NULL); b = CreateWindowExW(0, name, L"", WS_CHILD | WS_VISIBLE, 130, 100, 100, 80, top, NULL, c.hInstance, NULL);
    ShowWindow(top, SW_SHOWNA); if (how != 4) { pump(); if (kid) fill(host); fill(top); fill(a); fill(b); }
    if (how == 1) InvalidateRect(top, &part, TRUE); if (how == 2) InvalidateRect(top, &part, FALSE); if (how == 3) InvalidateRect(a, NULL, TRUE); if (how == 5) RedrawWindow(top, NULL, NULL, RDW_INTERNALPAINT); if (how == 6) RedrawWindow(top, &part, NULL, RDW_INVALIDATE | RDW_FRAME);
    len = 0; text[0] = 0; on = 1; SetWindowPos(top, NULL, acts[i].x, acts[i].y, acts[i].w, acts[i].h, acts[i].flags); if (back) { put(" back"); SetWindowPos(top, NULL, 200, 150, 0, 0, N | SWP_NOSIZE); }
    put(" ; top"); owed(top); put(" a"); owed(a); put(" b"); owed(b); if (kid) { put(" host"); owed(host); } put(" ; "); dot(top, 1, 1); dot(top, 90, 60); dot(top, 100, 115); dot(top, 200, 5); dot(a, 3, 3); dot(b, 3, 3); dot(b, 62, 3); if (kid) { dot(host, 201, 151); dot(host, 399, 309); } put(" ;"); pump(); on = 0;
    printf("%s/%s_%s_%s\t%s\n", kid ? kid & WS_CLIPCHILDREN ? "MoveKidClip" : "MoveKid" : "MovePaint", state, style, acts[i].name, text + 1); fflush(stdout); DestroyWindow(kid ? host : top); host = NULL; pump(); UnregisterClassW(name, c.hInstance); DeleteObject(c.hbrBackground);
}
/* 一开始就伸在父窗口外面一截的、被兄弟盖着一块的子窗口挪走：看得见的那块照不照搬。over 是兄弟在上面还是下面，clips 是两个都带 WS_CLIPSIBLINGS */
static void cut(const char *name, int x, int y, int x2, int y2, int cx, int cy, int over, DWORD clips)
{
    WNDCLASSW c = {0}; HWND other = NULL; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.hbrBackground = CreateSolidBrush(BACK); c.lpszClassName = L"Cut"; RegisterClassW(&c);
    host = CreateWindowExW(0, L"Cut", L"", WS_POPUP, 0, 0, 640, 480, NULL, NULL, c.hInstance, NULL); ShowWindow(host, SW_SHOWNA);
    if (over == 1) other = CreateWindowExW(0, L"Cut", L"", WS_CHILD | WS_VISIBLE | clips, 280, 200, 60, 60, host, NULL, c.hInstance, NULL);
    top = CreateWindowExW(0, L"Cut", L"", WS_CHILD | WS_VISIBLE | WS_DLGFRAME | clips, x, y, 200, 160, host, NULL, c.hInstance, NULL);
    if (over == 2) other = CreateWindowExW(0, L"Cut", L"", WS_CHILD | WS_VISIBLE | clips, 280, 200, 60, 60, host, NULL, c.hInstance, NULL);
    a = CreateWindowExW(0, L"Cut", L"", WS_CHILD | WS_VISIBLE | WS_BORDER, 10, 10, 60, 40, top, NULL, c.hInstance, NULL); b = CreateWindowExW(0, L"Cut", L"", WS_CHILD | WS_VISIBLE, 130, 100, 100, 80, top, NULL, c.hInstance, NULL);
    pump(); fill(host); if (over == 1) { fill(other); fill(top); } else { fill(top); if (other) fill(other); } fill(a); fill(b); pump();
    len = 0; text[0] = 0; on = 1; SetWindowPos(top, NULL, x2, y2, cx, cy, N | (cx ? 0 : SWP_NOSIZE)); put(" ; top"); owed(top); put(" a"); owed(a); put(" b"); owed(b); put(" host"); owed(host); if (other) { put(" other"); owed(other); }
    put(" ; "); dot(top, 1, 1); dot(top, 90, 60); dot(top, 100, 115); dot(top, 185, 5); dot(top, 5, 145); dot(a, 3, 3); dot(b, 3, 3); on = 0;
    printf("MoveCut/%s\t%s\n", name, text + 1); fflush(stdout); DestroyWindow(host); host = NULL; pump(); UnregisterClassW(L"Cut", c.hInstance); DeleteObject(c.hbrBackground);
}
int main(void)
{
    static const char *states[] = {"clean", "part", "part_noerase", "kid", "fresh", "internal", "part_frame"}; static const int calcs[] = {0x100, 0x200, 0x300}; unsigned i, s, k; char name[20];
    for (s = 0; s < 7; s++) for (i = 0; i < sizeof acts / sizeof *acts; i++) line(states[s], "plain", 0, 0, s, i);
    for (i = 0; i < sizeof acts / sizeof *acts; i++) line("clean", "redraw", CS_HREDRAW | CS_VREDRAW, 0, 0, i);
    for (i = 8; i < 15; i++) line("clean", "hredraw", CS_HREDRAW, 0, 0, i);
    for (i = 0; i < sizeof acts / sizeof *acts; i++) line("clean", "clip", 0, WS_CLIPCHILDREN, 0, i);
    for (i = 0; i < sizeof acts / sizeof *acts; i++) line("fresh", "clip", 0, WS_CLIPCHILDREN, 4, i);
    for (k = 0; k < 3; k++) for (i = 0; i < 15; i += i == 0 ? 8 : 1) { calc = calcs[k]; sprintf(name, "calc%x", calc); line("clean", name, 0, 0, 0, i); calc = 0; }
    for (k = 0; k < 2; k++) {
        kid = k ? WS_CLIPCHILDREN | WS_BORDER : WS_BORDER;
        for (s = 0; s < 5; s++) if (s != 2) for (i = 0; i < sizeof acts / sizeof *acts; i++) line(states[s], "plain", 0, 0, s, i);
        for (i = 0; i < 15; i++) line("clean", "redraw", CS_HREDRAW | CS_VREDRAW, 0, 0, i);
        for (i = 0; i < sizeof acts / sizeof *acts; i++) line("clean", "clip", 0, WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, i);
    }
    cut("bottom_up", 200, 400, 200, 150, 0, 0, 0, 0); cut("bottom_a_bit", 200, 400, 200, 390, 0, 0, 0, 0); cut("bottom_down", 200, 400, 200, 410, 0, 0, 0, 0); cut("right_left", 500, 150, 200, 150, 0, 0, 0, 0); cut("left_a_bit", -60, 150, -20, 150, 0, 0, 0, 0); cut("top_down", 200, -50, 200, 20, 0, 0, 0, 0);
    cut("bottom_grow", 200, 400, 200, 400, 240, 190, 0, 0); cut("bottom_wider_up", 200, 400, 200, 300, 240, 160, 0, 0); cut("into_bottom", 200, 150, 200, 400, 0, 0, 0, 0); cut("clips_bottom_up", 200, 400, 200, 150, 0, 0, 0, WS_CLIPSIBLINGS); cut("clips_left_a_bit", -60, 150, -20, 150, 0, 0, 0, WS_CLIPSIBLINGS);
    cut("over_clips", 200, 150, 400, 150, 0, 0, 1, WS_CLIPSIBLINGS); cut("over_clips_bit", 200, 150, 210, 150, 0, 0, 1, WS_CLIPSIBLINGS); cut("over_plain", 200, 150, 400, 150, 0, 0, 1, 0); cut("under_clips", 200, 150, 400, 150, 0, 0, 2, WS_CLIPSIBLINGS); cut("under_plain", 200, 150, 400, 150, 0, 0, 2, 0); cut("onto_clips", 10, 150, 200, 150, 0, 0, 1, WS_CLIPSIBLINGS); cut("onto_plain", 10, 150, 200, 150, 0, 0, 1, 0);
    printf("MovePaint/END\tok\n"); return 0;
}
