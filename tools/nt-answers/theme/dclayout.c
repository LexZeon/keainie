// SPDX-License-Identifier: MIT
/* 照着别的 DC 建的内存 DC 带不带它的布局（文档「CreateCompatibleDC」没说）：从右到左的窗口里先画进内存再贴上去，
   字是正的还是镜像，全看这个。各种来处、各种标志，映射模式、原点跟不跟，贴回去和直接画一不一样。
   x86_64-w64-mingw32-gcc -O1 dclayout.c -lgdi32 -luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#define W 100
#define H 30
static COLORREF one[W * H], two[W * H];
static void grab(HDC s, COLORREF *o)
{   /* 整块抓，一点一点问太慢 */
    DWORD *b; BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), W, -H, 1, 32 } }; HDC m = CreateCompatibleDC(0); HBITMAP h = CreateDIBSection(s, &bi, 0, (void **)&b, 0, 0);
    HGDIOBJ old = SelectObject(m, h); BitBlt(m, 0, 0, W, H, s, 20, 20, SRCCOPY); GdiFlush(); for (int i = 0; i < W * H; i++) o[i] = b[i] & 0xffffff; SelectObject(m, old); DeleteDC(m); DeleteObject(h);
}
static void tell(const char *n, HDC d)
{
    if (!d) { printf("%s: none\n", n); return; }
    POINT v, o; SIZE e, x; GetViewportOrgEx(d, &v); GetWindowOrgEx(d, &o); GetViewportExtEx(d, &e); GetWindowExtEx(d, &x); POINT p = { 0, 0 }; LPtoDP(d, &p, 1);
    printf("%s: layout %lx mode %d viewport %ld,%ld window %ld,%ld extents same %d zero at %ld,%ld\n", n, GetLayout(d), GetMapMode(d), v.x, v.y, o.x, o.y, e.cx == x.cx && e.cy == x.cy, p.x, p.y);
}
static void made(const char *n, HDC from)
{
    char s[80]; HDC m = CreateCompatibleDC(from); snprintf(s, 80, "from %s", n); tell(s, m); HBITMAP b = CreateBitmap(40, 10, 1, 32, 0); HGDIOBJ old = SelectObject(m, b); snprintf(s, 80, "from %s, 40 wide", n); tell(s, m); SelectObject(m, old); DeleteObject(b); DeleteDC(m);
}
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l) { if (m == WM_PAINT) { PAINTSTRUCT p; BeginPaint(w, &p); EndPaint(w, &p); return 0; } return DefWindowProcA(w, m, a, l); }
static void words(HDC d) { RECT r = { 0, 0, W, H }; FillRect(d, &r, GetStockObject(WHITE_BRUSH)); TextOutA(d, 5, 5, "LLLL iii", 8); }
int main(void)
{
    WNDCLASSA c = { 0 }; c.lpfnWndProc = proc; c.lpszClassName = "rtl"; RegisterClassA(&c); SetProcessDPIAware();
    HWND w = CreateWindowExA(WS_EX_TOPMOST | WS_EX_LAYOUTRTL, "rtl", "", WS_POPUP | WS_VISIBLE, 20, 20, W, H, 0, 0, 0, 0); MSG m; for (int i = 0; i < 5; i++) { while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m); Sleep(5); }
    HDC d = GetDC(w), s = GetDC(0), a, b; RECT r = { 0, 0, W, H };
    tell("mirrored window", d); made("nothing", 0); made("the screen", s); made("a mirrored window", d);
    a = GetWindowDC(w); made("its window dc", a); ReleaseDC(w, a);
    static const DWORD kinds[] = { LAYOUT_RTL, LAYOUT_BTT, LAYOUT_VBH, LAYOUT_BITMAPORIENTATIONPRESERVED, LAYOUT_RTL | LAYOUT_BITMAPORIENTATIONPRESERVED, 0x10 };
    for (int i = 0; i < 6; i++) { char n[40]; a = CreateCompatibleDC(0); SetLayout(a, kinds[i]); snprintf(n, 40, "a memory dc set to %lx", kinds[i]); made(n, a); b = CreateCompatibleDC(a); SetLayout(b, 0); snprintf(n, 40, "that put back %lx", kinds[i]); tell(n, b); DeleteDC(b); DeleteDC(a); }
    a = CreateCompatibleDC(0); SetMapMode(a, MM_LOMETRIC); SetViewportOrgEx(a, 7, 8, 0); made("a metric memory dc", a); SetLayout(a, LAYOUT_RTL); made("a mirrored metric one", a); DeleteDC(a);
    a = CreateCompatibleDC(d); SetViewportOrgEx(a, 7, 8, 0); made("a moved mirrored one", a); DeleteDC(a);
    a = CreateICA("DISPLAY", 0, 0, 0); SetLayout(a, LAYOUT_RTL); made("a mirrored information dc", a); DeleteDC(a);
    a = CreateEnhMetaFileA(d, 0, 0, 0); tell("a metafile dc for it", a); made("the metafile dc", a); DeleteEnhMetaFile(CloseEnhMetaFile(a));
    words(d); GdiFlush(); grab(s, one);
    for (int k = 0; k < 6; k++)
    {   /* 先画进内存再贴：左右两处、窄的，照着建的和再设一次的 */
        int left = k < 2 ? 0 : k < 4 ? 3 : 40, wide = k < 2 ? W : 60, off = 0; HDC mem = CreateCompatibleDC(d); HBITMAP t = CreateCompatibleBitmap(d, wide, H); HGDIOBJ old = SelectObject(mem, t); if (k & 1) SetLayout(mem, GetLayout(d));
        words(d); RECT z = { left, 0, left + wide, H }; FillRect(d, &z, GetStockObject(BLACK_BRUSH)); SelectObject(mem, GetCurrentObject(d, OBJ_FONT)); SetViewportOrgEx(mem, -left, 0, 0); words(mem); SetViewportOrgEx(mem, 0, 0, 0); BitBlt(d, left, 0, wide, H, mem, 0, 0, SRCCOPY); GdiFlush(); grab(s, two);
        for (int i = 0; i < W * H; i++) off += one[i] != two[i];
        printf("memory left %d wide %d %s: %s\n", left, wide, k & 1 ? "set" : "as made", off ? "different" : "the same as drawing in place"); SelectObject(mem, old); DeleteDC(mem); DeleteObject(t);
    }
    return 0;
}
