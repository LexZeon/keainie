/* SPDX-License-Identifier: MIT
 * 窗口改了样式、改了大小、换了次序以后画面对不对（文档「SetWindowLongPtrW」「SetWindowPos」「WM_NCCALCSIZE」「WM_PAINT」「Window Styles」的
 * WS_CLIPCHILDREN、WS_CLIPSIBLINGS）。每个窗口在 WM_PAINT 里照自己的客户区坐标上色，消息取完数错了几点。
 * Restyle：显示着的窗口去掉标题栏、粗边框再摆（无边框全屏）。Whole：带 WS_CLIPCHILDREN 的整个重画，欠的区域去不去掉子窗口。
 * Order：一次既换次序又挪。Edge：子窗口伸到父窗口的边框、滚动条底下。Mix：照种子随便摆几下。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define MOST 12
#define STILL (SWP_NOZORDER | SWP_NOACTIVATE)
static HWND all[MOST]; static int count, cells, late; static HWND mover; static RECT to; static DWORD *bits; static HDC memory; static HBITMAP map; static int wide = 1100, tall = 800;
static int number(HWND h) { int i; for (i = 0; i < count; i++) if (all[i] == h) return i; return -1; }
static COLORREF paint(int who, int x, int y) { return cells ? RGB(20 + who * 50, x / 10 * 37 & 255, y / 10 * 59 & 255) : RGB(20 + who * 20, 200 - who * 9, 60 + who * 13); }
static void block(HDC dc, RECT *r, COLORREF c) { SetBkColor(dc, c); ExtTextOutW(dc, 0, 0, ETO_OPAQUE, r, NULL, 0, NULL); }
static void color(HWND h, HDC dc)
{
    RECT c, r; int x, y, who = number(h); GetClientRect(h, &c); if (who < 0) return; if (!cells) { block(dc, &c, paint(who, 0, 0)); return; }
    for (y = 0; y < c.bottom; y += 10) for (x = 0; x < c.right; x += 10) { SetRect(&r, x, y, x + 10, y + 10); block(dc, &r, paint(who, x, y)); }
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    PAINTSTRUCT ps;
    if (m == WM_PAINT) { BeginPaint(h, &ps); color(h, ps.hdc); EndPaint(h, &ps); return 0; }
    if (m == WM_ERASEBKGND) return 1;
    if (m == WM_SIZE && mover && h == GetParent(mover)) MoveWindow(mover, to.left, to.top, to.right, to.bottom, FALSE);
    return DefWindowProcW(h, m, w, l);
}
static void pump(void) { MSG m; int i; for (i = 0; i < 2; i++) { while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(1); } }
static HWND make(const WCHAR *class, DWORD style, int x, int y, int w, int h, HWND parent)
{
    HWND it = CreateWindowExW(0, class, L"", style, x, y, w, h, parent, NULL, GetModuleHandleW(NULL), NULL); all[count++] = it; return it;
}
static void owed(HWND h)
{
    HRGN g = CreateRectRgn(0, 0, 0, 0); static char room[8000]; RGNDATA *d = (RGNDATA *)room; RECT *r = (RECT *)d->Buffer; DWORD i; GetUpdateRgn(h, g, FALSE); d->rdh.nCount = 0; GetRegionData(g, sizeof room, d);
    putchar(' '); if (!d->rdh.nCount) putchar('0'); for (i = 0; i < d->rdh.nCount; i++) printf("[%ld,%ld,%ld,%ld]", r[i].left, r[i].top, r[i].right, r[i].bottom); DeleteObject(g);
}
/* 整个客户区（或者整个窗口）拷出来看 */
static RECT grab(HWND h, int window) { RECT r; HDC dc = window ? GetWindowDC(h) : GetDC(h); if (window) { GetWindowRect(h, &r); OffsetRect(&r, -r.left, -r.top); } else GetClientRect(h, &r); BitBlt(memory, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY); GdiFlush(); ReleaseDC(h, dc); return r; }
static COLORREF seen(int x, int y) { DWORD p = bits[y * wide + x]; return RGB(p >> 16 & 255, p >> 8 & 255, p & 255); }
static int wrong(HWND h) { RECT r = grab(h, 0); int x, y, n = 0; for (y = 5; y < r.bottom; y += 10) for (x = 5; x < r.right; x += 10) n += seen(x, y) != paint(number(h), x, y); return n; }
/* 每一点该是哪个窗口的：从底下往上把看得见的子窗口一层层摆进来，边框上的不算（-1） */
static signed char owner[800][1100]; static POINT origin;
static void put(RECT r, int who) { int y; for (y = r.top; y < r.bottom; y++) if (r.right > r.left) memset(&owner[y][r.left], who, r.right - r.left); }
static void lay(HWND h, RECT clip)
{
    HWND k = GetWindow(h, GW_CHILD); RECT r; GetClientRect(h, &r); MapWindowPoints(h, NULL, (POINT *)&r, 2); OffsetRect(&r, -origin.x, -origin.y); if (!IntersectRect(&clip, &clip, &r)) return; put(clip, number(h));
    for (k = k ? GetWindow(k, GW_HWNDLAST) : NULL; k; k = GetWindow(k, GW_HWNDPREV)) if (IsWindowVisible(k)) { GetWindowRect(k, &r); OffsetRect(&r, -origin.x, -origin.y); if (IntersectRect(&r, &r, &clip)) { put(r, -1); lay(k, r); } }
}
static int bad(HWND h, int step)
{
    RECT r = grab(h, 0); int x, y, n = 0; origin.x = origin.y = 0; ClientToScreen(h, &origin); lay(h, r);
    for (y = 1; y < r.bottom; y += step) for (x = 1; x < r.right; x += step) if (owner[y][x] >= 0) n += seen(x, y) != paint(owner[y][x], 0, 0);
    return n;
}
static void done(void) { while (count) { HWND h = all[--count]; if (IsWindow(h)) DestroyWindow(h); } mover = NULL; pump(); }

static const DWORD FRAMED = WS_OVERLAPPEDWINDOW & ~WS_SYSMENU;
static void restyle(const char *name, int from, int offset, DWORD style, int act, const char *how)
{
    HWND h, k; HDC dc; RECT r; cells = 1; h = make(L"Plain", from, 100, 80, 420, 330, NULL); k = make(L"Plain", WS_CHILD | WS_VISIBLE, 30, 40, 120, 90, h); ShowWindow(h, SW_SHOWNA); UpdateWindow(h); UpdateWindow(k); pump();
    SetWindowLongW(h, offset, style); GetClientRect(h, &r); printf("Restyle/%s_%s\t%ldx%ld wrong %d %d ;", name, how, r.right, r.bottom, wrong(h), wrong(k));
    if (act == 4) { dc = GetDC(h); SetRect(&r, 200, 100, 210, 110); block(dc, &r, paint(0, 200, 100)); ReleaseDC(h, dc); act = 2; }
    if (act == 0) SetWindowPos(h, NULL, 0, 0, 1000, 700, STILL | SWP_FRAMECHANGED);
    if (act == 1) MoveWindow(h, 0, 0, 1000, 700, TRUE);
    if (act == 2) SetWindowPos(h, NULL, 0, 0, 0, 0, STILL | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED);
    if (act == 5) SetWindowPos(h, NULL, 0, 0, 0, 0, STILL | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED | SWP_NOCOPYBITS);
    if (act == 6) SetWindowPos(h, NULL, 160, 110, 0, 0, STILL | SWP_NOSIZE);
    pump(); GetClientRect(h, &r); printf(" %ldx%ld wrong %d %d", r.right, r.bottom, wrong(h), wrong(k)); InvalidateRect(h, NULL, FALSE); pump(); printf(" ; %d %d\n", wrong(h), wrong(k)); fflush(stdout); done(); cells = 0;
}
static void restyles(void)
{
    static const char *hows[] = {"full", "move", "frame", "pump", "draw", "nocopy", "shift"}; unsigned i;
    for (i = 0; i < 7; i++) {
        restyle("popup", FRAMED, GWL_STYLE, WS_POPUP | WS_VISIBLE, i, hows[i]); restyle("nocaption", FRAMED, GWL_STYLE, (FRAMED & ~WS_CAPTION) | WS_VISIBLE, i, hows[i]); restyle("nothick", FRAMED, GWL_STYLE, (FRAMED & ~WS_THICKFRAME) | WS_VISIBLE, i, hows[i]);
        restyle("framed", WS_POPUP, GWL_STYLE, FRAMED | WS_VISIBLE, i, hows[i]); restyle("tool", FRAMED, GWL_EXSTYLE, WS_EX_TOOLWINDOW, i, hows[i]); restyle("client_edge", FRAMED, GWL_EXSTYLE, WS_EX_CLIENTEDGE, i, hows[i]);
    }
}
/* 父窗口带 WS_CLIPCHILDREN；里头两个重着的、带 WS_CLIPSIBLINGS 的，一个孙子 */
static void whole(const char *name, const WCHAR *class, int kid, DWORD clip, int cx, int cy, UINT flags, int moves)
{
    HWND host = NULL, h, one, two, grand; if (kid) { host = make(L"Plain", WS_POPUP, 40, 40, 500, 400, NULL); ShowWindow(host, SW_SHOWNA); }
    h = make(class, (kid ? WS_CHILD : WS_POPUP) | clip, 60, 50, 200, 160, host); one = make(class, WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | clip, 140, 20, 70, 60, h); two = make(class, WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 110, 50, 60, 60, h); grand = make(class, WS_CHILD | WS_VISIBLE, 10, 10, 30, 20, one);
    ShowWindow(h, SW_SHOWNA); pump(); if (moves) { mover = one; SetRect(&to, 20, 90, 70, 60); }
    SetWindowPos(h, NULL, 0, 0, cx, cy, flags | STILL | SWP_NOMOVE); mover = NULL; printf("Whole/%s%s%s%s\t", name, kid ? "_kid" : "", clip ? "" : "_open", moves ? "_moves" : ""); owed(h); owed(one); owed(two); owed(grand); pump(); printf(" ; wrong %d\n", bad(kid ? host : h, 2)); fflush(stdout); done();
}
static void wholes(void)
{
    int k, m; for (m = 0; m < 2; m++) for (k = 0; k < 3; k++) {
        DWORD clip = k == 2 ? 0 : WS_CLIPCHILDREN;
        whole("redraw_grow", L"Redraw", k & 1, clip, 240, 180, 0, m); whole("redraw_shrink", L"Redraw", k & 1, clip, 180, 130, 0, m); whole("redraw_defer", L"Redraw", k & 1, clip, 240, 180, SWP_DEFERERASE, m); whole("nocopy_grow", L"Plain", k & 1, clip, 240, 180, SWP_NOCOPYBITS, m);
        whole("nocopy_frame", L"Plain", k & 1, clip, 0, 0, SWP_NOCOPYBITS | SWP_NOSIZE | SWP_FRAMECHANGED, m); whole("grow", L"Plain", k & 1, clip, 240, 180, 0, m); whole("grow_defer", L"Plain", k & 1, clip, 240, 180, SWP_DEFERERASE, m); whole("shrink", L"Plain", k & 1, clip, 180, 130, 0, m);
    }
}
/* 三个互相盖着的兄弟，0 在最上面。siblings 的第 i 位说第 i 个带不带 WS_CLIPSIBLINGS。 */
static void order(const char *name, DWORD clip, unsigned siblings, int which, int after, int x, int y, int cx, int cy, UINT flags)
{
    HWND host = make(L"Plain", WS_POPUP | clip, 40, 40, 400, 300, NULL), k[3]; int i; for (i = 0; i < 3; i++) k[i] = NULL;
    for (i = 0; i < 3; i++) {
        DWORD style = WS_CHILD | WS_VISIBLE | ((siblings & (1u << i)) ? WS_CLIPSIBLINGS : 0);
        k[i] = make(L"Plain", style, 40 + i * 40, 40 + i * 20, 120, 100, host);
    }
    ShowWindow(host, SW_SHOWNA); pump(); SetWindowPos(k[which], after == -1 ? HWND_TOP : after == -2 ? HWND_BOTTOM : k[after], x, y, cx, cy, flags | SWP_NOACTIVATE);
    printf("Order/%s%s%s\t", name, clip ? "_clip" : "", siblings ? "" : "_open"); owed(host); for (i = 0; i < 3; i++) owed(k[i]); pump(); printf(" ; wrong %d\n", bad(host, 2)); fflush(stdout); done();
}
static void orders(void)
{
    int i; for (i = 0; i < 3; i++) {
        DWORD c = i == 1 ? WS_CLIPCHILDREN : 0, s = i == 2 ? 0 : 7;
        order("bottom_move", c, s, 0, -2, 20, 130, 0, 0, SWP_NOSIZE); order("bottom_near", c, s, 0, -2, 50, 50, 0, 0, SWP_NOSIZE); order("bottom_size", c, s, 0, -2, 0, 0, 70, 90, SWP_NOMOVE); order("bottom_grow", c, s, 0, -2, 0, 0, 200, 150, SWP_NOMOVE);
        order("mid_bottom", c, s, 1, -2, 200, 150, 0, 0, SWP_NOSIZE); order("mid_top", c, s, 1, -1, 60, 90, 0, 0, SWP_NOSIZE); order("top_away", c, s, 2, -1, 250, 170, 0, 0, SWP_NOSIZE); order("top_near", c, s, 2, -1, 90, 60, 0, 0, SWP_NOSIZE);
        order("bottom_nocopy", c, s, 0, -2, 20, 130, 0, 0, SWP_NOSIZE | SWP_NOCOPYBITS); order("under_mid", c, s, 0, 1, 70, 70, 0, 0, SWP_NOSIZE); order("bottom_only", c, s, 0, -2, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); order("top_only", c, s, 2, -1, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        order("bottom_hide", c, s, 0, -2, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW); order("bottom_frame", c, s, 0, -2, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED); order("move_only", c, s, 0, 0, 70, 90, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
    }
}
/* 微软 Window Styles 没细说兄弟混用裁剪时谁要重画。0 和 7 对照原来的 Order/bottom_only、top_only 几行。 */
static void mixed_orders(void)
{
    unsigned mask, clip;
    char name[32];
    for (clip = 0; clip < 2; clip++) for (mask = 0; mask < 8; mask++) {
        DWORD parent = clip ? WS_CLIPCHILDREN : 0;
        sprintf(name, "mixed_%u_bottom", mask);
        order(name, parent, mask, 0, -2, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        sprintf(name, "mixed_%u_top", mask);
        order(name, parent, mask, 2, -1, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    }
}
/* 子窗口伸到边框、滚动条底下：那里没画上几点（露着底下窗口的颜色） */
static void edge(const char *name, DWORD style, int x, int y, int cx, int cy)
{
    HWND host = make(L"Plain", WS_POPUP, 40, 40, 400, 300, NULL), h; RECT r, c; POINT o = {0, 0}; int i, j, n = 0, of = 0; ShowWindow(host, SW_SHOWNA); pump(); h = make(L"Plain", WS_CHILD | style, 50, 40, 200, 160, host); make(L"Plain", WS_CHILD | WS_VISIBLE, x, y, cx, cy, h);
    ShowWindow(h, SW_SHOWNA); pump(); ClientToScreen(h, &o); GetClientRect(h, &c); OffsetRect(&c, o.x - 40, o.y - 40); GetWindowRect(h, &r); OffsetRect(&r, -40, -40); grab(host, 0);
    for (j = r.top; j < r.bottom; j++) for (i = r.left; i < r.right; i++) { POINT p; p.x = i; p.y = j; if (PtInRect(&c, p)) continue; of++; n += seen(i, j) == paint(0, 0, 0); }
    printf("Edge/%s\t%d of %d bare ; wrong %d\n", name, n, of, bad(host, 2)); fflush(stdout); done();
}
static void edges(void)
{
    int i; for (i = 0; i < 2; i++) {
        DWORD c = i ? 0 : WS_CLIPCHILDREN; char name[40];
#define E(n, s, ...) (sprintf(name, "%s%s", n, i ? "_open" : ""), edge(name, (s) | c, __VA_ARGS__))
        E("border", WS_BORDER, 150, 30, 90, 20); E("thick", WS_THICKFRAME, 150, 30, 90, 20); E("thick_bottom", WS_THICKFRAME, 30, 130, 20, 90); E("vertical", WS_VSCROLL, 150, 30, 90, 40); E("both", WS_VSCROLL | WS_HSCROLL | WS_BORDER, 150, 110, 90, 90); E("left", WS_BORDER, -20, 30, 60, 40); E("inside", WS_BORDER | WS_VSCROLL, 20, 20, 60, 40);
    }
}
/* 照种子随便来：一个窗口里五个子窗口、两个孙子，摆四下，再取消息。只数错点、不看过程 */
static unsigned seed; static int roll(int n) { seed = seed * 1103515245u + 12345u; return (int)(seed >> 16 & 0x7fff) % n; }
static void mix(int which)
{
    HWND host, k[7]; int i, step, n; UINT f; seed = which * 7919 + 17; host = make(roll(4) ? L"Plain" : L"Redraw", WS_POPUP | (roll(2) ? WS_CLIPCHILDREN : 0), 40, 40, 420, 320, NULL);
    for (i = 0; i < 7; i++) { DWORD s = WS_CHILD | (roll(8) ? WS_VISIBLE : 0) | (roll(4) ? WS_CLIPSIBLINGS : 0) | (roll(2) ? WS_CLIPCHILDREN : 0); int x = roll(300) - 20, y = roll(220) - 20, w = 30 + roll(160), h = 30 + roll(120); k[i] = make(roll(4) ? L"Plain" : L"Redraw", s, i < 5 ? x : x / 4, i < 5 ? y : y / 4, i < 5 ? w : w / 2, i < 5 ? h : h / 2, i < 5 ? host : k[i - 5]); }
    ShowWindow(host, SW_SHOWNA); pump();
    for (step = 0; step < 4; step++) {
        HWND h = k[roll(7)], after = roll(3) == 0 ? HWND_TOP : roll(2) ? HWND_BOTTOM : k[roll(5)]; f = SWP_NOACTIVATE; if (roll(3)) f |= SWP_NOZORDER; if (roll(4) == 0) f |= SWP_NOMOVE; if (roll(2)) f |= SWP_NOSIZE; if (roll(9) == 0) f |= SWP_NOCOPYBITS; if (roll(9) == 0) f |= SWP_FRAMECHANGED; if (roll(12) == 0) f |= SWP_HIDEWINDOW; else if (roll(8) == 0) f |= SWP_SHOWWINDOW;
        if (roll(12) == 0) { SetWindowPos(host, NULL, 0, 0, 380 + roll(80), 280 + roll(80), SWP_NOMOVE | STILL); continue; } n = roll(260) - 20; i = roll(200) - 20; if (after == h || GetParent(after) != GetParent(h)) f |= after == HWND_TOP || after == HWND_BOTTOM ? 0 : SWP_NOZORDER; SetWindowPos(h, after, n, i, 30 + roll(160), 30 + roll(120), f); if (roll(4) == 0) pump();
    }
    late = 0; for (i = 0; i < count; i++) { HRGN g = CreateRectRgn(0, 0, 0, 0); if (GetUpdateRgn(all[i], g, FALSE) > NULLREGION) late |= 1 << i; DeleteObject(g); } pump(); printf("Mix/%d\towe %02x wrong %d\n", which, late, bad(host, 2)); fflush(stdout); done();
}
int main(int argc, char **argv)
{
    WNDCLASSW c = {0}; BITMAPINFO info = {0}; int i, from = argc > 1 ? atoi(argv[1]) : 0, most = argc > 2 ? atoi(argv[2]) : 300; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"Plain"; RegisterClassW(&c); c.lpszClassName = L"Redraw"; c.style = CS_HREDRAW | CS_VREDRAW; RegisterClassW(&c);
    info.bmiHeader.biSize = sizeof info.bmiHeader; info.bmiHeader.biWidth = wide; info.bmiHeader.biHeight = -tall; info.bmiHeader.biPlanes = 1; info.bmiHeader.biBitCount = 32; memory = CreateCompatibleDC(NULL); map = CreateDIBSection(memory, &info, DIB_RGB_COLORS, (void **)&bits, NULL, 0); SelectObject(memory, map);
    if (argc == 2 && !strcmp(argv[1], "--mixed")) { mixed_orders(); return 0; }
    if (!from) { restyles(); wholes(); orders(); edges(); } for (i = from; i < from + most; i++) mix(i);
    printf("Repaint/END\tok\n"); return 0;
}
