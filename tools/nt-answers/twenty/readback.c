/* 从窗口的画布往位图里读：源画布自己的裁剪、更新区、子窗口、没显示的时候读得到什么（文档「BitBlt」） */
#include <windows.h>
#include <stdio.h>
static DWORD *bits; static HDC mem;
static const char *one(DWORD p) { static char b[8][16]; static int k; p &= 0xffffff; k = (k + 1) & 7; if (p == 0xff) return "blue"; if (p == 0xff0000) return "red"; if (p == 0xff00) return "green"; if (p == 0xffffff) return "white"; if (!p) return "black"; sprintf(b[k], "%06lx", p); return b[k]; }
static void rd(const char *who, HDC from, int x, int y)
{
    BOOL r; DWORD e; for (int i = 0; i < 400; i++) bits[i] = 0xff; 
    SetLastError(0); r = BitBlt(mem, 0, 0, 20, 20, from, x, y, SRCCOPY); e = GetLastError(); GdiFlush();
    printf("%s %d/%lu %s %s %s\n", who, r, r ? 0 : e, one(bits[0]), one(bits[10 * 20 + 10]), one(bits[399]));
}
static void fill(HDC dc, int l, int t, int r, int b, COLORREF c) { RECT q = { l, t, r, b }; HBRUSH h = CreateSolidBrush(c); FillRect(dc, &q, h); DeleteObject(h); }
static int painting;
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_ERASEBKGND) return 1;
    if (m == WM_PAINT && painting) {
        PAINTSTRUCT p; HDC dc = BeginPaint(h, &p); painting = 0;
        printf("update %ld %ld %ld %ld\n", p.rcPaint.left, p.rcPaint.top, p.rcPaint.right, p.rcPaint.bottom);
        rd("paint inside", dc, 10, 10); rd("paint outside", dc, 100, 50); rd("paint across", dc, 20, 20);
        { HDC own = GetDC(h); rd("paint other dc", own, 100, 50); ReleaseDC(h, own); }
        EndPaint(h, &p); return 0;
    }
    return DefWindowProcA(h, m, w, l);
}
static void pump(void) { MSG m; for (int i = 0; i < 20; i++) { while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(10); } }
int main(void)
{
    WNDCLASSA c = { 0 }; HWND h, k; HDC dc; HRGN r; BITMAPINFO i = { { sizeof(BITMAPINFOHEADER), 20, -20, 1, 32 } };
    c.lpfnWndProc = proc; c.lpszClassName = "readback"; RegisterClassA(&c); c.lpszClassName = "readbackdc"; c.style = CS_OWNDC; RegisterClassA(&c);
    mem = CreateCompatibleDC(0); SelectObject(mem, CreateDIBSection(mem, &i, 0, (void **)&bits, 0, 0));
    for (int own = 0; own < 2; own++) {
        printf("class %d\n", own);
        h = CreateWindowExA(WS_EX_TOPMOST, own ? "readbackdc" : "readback", "r", WS_POPUP, 40, 40, 200, 100, 0, 0, 0, 0); ShowWindow(h, SW_SHOWNA); pump(); ValidateRect(h, 0);
        dc = GetDC(h); fill(dc, 0, 0, 200, 100, RGB(255, 0, 0)); GdiFlush(); pump();
        rd("plain", dc, 50, 50); rd("edge", dc, 190, 90);
        r = CreateRectRgn(0, 0, 10, 10); SelectClipRgn(dc, r); rd("clip elsewhere", dc, 50, 50); rd("clip part", dc, 0, 0); DeleteObject(r);
        r = CreateRectRgn(0, 0, 0, 0); SelectClipRgn(dc, r); rd("clip empty", dc, 50, 50); DeleteObject(r);
        r = CreateRectRgn(0, 0, 30, 30); SelectClipRgn(dc, r); DeleteObject(r); fill(dc, 0, 0, 200, 100, RGB(0, 255, 0)); rd("clip drawn in", dc, 5, 5); rd("clip drawn out", dc, 60, 60);
        SelectClipRgn(dc, 0); rd("clip gone", dc, 60, 60);
        r = CreateRectRgn(0, 0, 5, 5); SelectClipRgn(mem, r); rd("target clip", dc, 60, 60); SelectClipRgn(mem, 0); DeleteObject(r);
        { RECT q = { 0, 0, 30, 30 }; InvalidateRect(h, &q, FALSE); rd("invalid", dc, 5, 5); painting = 1; UpdateWindow(h); }
        k = CreateWindowExA(0, "static", "", WS_CHILD | WS_VISIBLE, 100, 0, 50, 50, h, 0, 0, 0); pump(); { HDC kd = GetDC(k); fill(kd, 0, 0, 50, 50, RGB(255, 255, 255)); ReleaseDC(k, kd); } GdiFlush();
        rd("under child", dc, 110, 10);
        { HDC x = GetDCEx(h, 0, DCX_CACHE | DCX_CLIPCHILDREN); rd("clipchildren", x, 110, 10); rd("clipchildren beside", x, 90, 10); ReleaseDC(h, x); }
        { HDC x = GetWindowDC(h); rd("window dc", x, 50, 60); ReleaseDC(h, x); }
        ReleaseDC(h, dc); DestroyWindow(h); pump();
    }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
