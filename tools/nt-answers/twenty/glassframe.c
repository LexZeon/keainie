/* SPDX-License-Identifier: MIT
 * 带边框的窗口要「模糊背后」（文档「DwmEnableBlurBehindWindow」）时，画布上透明的地方看见什么：系统画的框，还是底下的窗口。
 * 区域给空的（0,0,-1,-1）就只有透明、没有模糊：GTK、GLFW、SDL、Qt 的透明窗口都这么开，边框留着或者自己接管。
 * 画法、读法同 glass.c。编译：x86_64-w64-mingw32-gcc -O1 -static glassframe.c -ldwmapi -lgdi32 -luser32 */
#define WINVER 0x0A00
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <dwmapi.h>
#include <stdio.h>

static HWND under;
static BOOL whole;
static COLORREF back = RGB(0x20, 0x40, 0x60);

static LRESULT CALLBACK plain(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_PAINT) { PAINTSTRUCT p; HDC d = BeginPaint(w, &p); if (w == under) { RECT r = {0, 0, 600, 600}; HBRUSH b = CreateSolidBrush(back); FillRect(d, &r, b); DeleteObject(b); } EndPaint(w, &p); return 0; }
    if (m == WM_ERASEBKGND && w != under) return 1;
    if (m == WM_NCCALCSIZE && whole && w != under) return 0;
    return DefWindowProcW(w, m, wp, lp);
}
static void pump(int ms) { DWORD end = GetTickCount() + ms; MSG m; do { while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(5); } while (GetTickCount() < end); }
static unsigned long pixel(int x, int y) { HDC d = GetDC(NULL); COLORREF c = GetPixel(d, x, y); ReleaseDC(NULL, d); return (unsigned long)c; }
static unsigned long at(HWND w, int x, int y)
{
    POINT p = {x, y}; unsigned long a, b = 0; int i;
    ClientToScreen(w, &p);
    for (i = 0; i < 20; i++) { a = pixel(p.x, p.y); pump(40); b = pixel(p.x, p.y); if (a == b && i > 1) break; }
    return b;
}
static const char *who(HWND w, int x, int y) { POINT p = {x, y}; HWND h; ClientToScreen(w, &p); h = WindowFromPoint(p); return h == w ? "me" : h == under ? "under" : h ? "other" : "none"; }
static HWND make(DWORD ex, DWORD style, int cx, int cy)
{
    HWND w = CreateWindowExW(ex | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, L"KeainieGlass", L"g", style, 120, 120, cx, cy, NULL, NULL, GetModuleHandleW(NULL), NULL);
    ShowWindow(w, SW_SHOWNOACTIVATE); pump(400); return w; /* 等打开的动画放完 */
}
/* 每 10 点一格：全透明，几乎透明的黑，半透明的红（预乘），不透明的绿，没预乘的（颜色比透明度大），0x01 的白，0x80 的黑，0xC0 的蓝，没有透明度的白，不透明的 */
static const DWORD STEPS[10] = {0x00000000, 0x01000000, 0x80800000, 0xFF00FF00, 0x40FFFFFF, 0x01010101, 0x80000000, 0xC00000C0, 0x00FFFFFF, 0xFF123456};
static void put(HWND w, int cx, int cy)
{
    BITMAPINFO bi; DWORD *bits; HDC d = CreateCompatibleDC(NULL), to = GetDC(w); HBITMAP b; HGDIOBJ old; int x, y;
    ZeroMemory(&bi, sizeof bi); bi.bmiHeader.biSize = sizeof(bi.bmiHeader); bi.bmiHeader.biWidth = cx; bi.bmiHeader.biHeight = -cy; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32;
    b = CreateDIBSection(d, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0); old = SelectObject(d, b);
    for (y = 0; y < cy; y++) for (x = 0; x < cx; x++) bits[y * cx + x] = STEPS[x / 10 % 10];
    BitBlt(to, 0, 0, cx, cy, d, 0, 0, SRCCOPY); GdiFlush(); SelectObject(d, old); DeleteObject(b); DeleteDC(d); ReleaseDC(w, to); pump(80);
}
/* 屏幕上一整行读下来，等到连着两遍一样 */
static void row(const char *name, HWND w, int y)
{
    unsigned long a[10], b[10]; int i, n; POINT p = {0, y};
    ClientToScreen(w, &p); memset(a, 1, sizeof a);
    for (n = 0; n < 12; n++) { for (i = 0; i < 10; i++) b[i] = pixel(p.x + i * 10 + 5, p.y); if (n > 1 && !memcmp(a, b, sizeof a)) break; memcpy(a, b, sizeof a); pump(30); }
    printf("Glass/%s\t", name);
    for (i = 0; i < 10; i++) printf("%s%06lX", i ? " " : "", b[i]);
    printf(" point=%s,%s\n", who(w, 5, y), who(w, 35, y)); fflush(stdout);
}
static HRESULT sheet(HWND w, int l, int r, int t, int b) { MARGINS m = {l, r, t, b}; return DwmExtendFrameIntoClientArea(w, &m); }
static void set_back(COLORREF c) { back = c; InvalidateRect(under, NULL, FALSE); UpdateWindow(under); pump(80); }


static HRESULT blur(HWND w, BOOL on)
{
    DWM_BLURBEHIND bb = {.dwFlags = DWM_BB_ENABLE | DWM_BB_BLURREGION, .fEnable = on, .hRgnBlur = CreateRectRgn(0, 0, -1, -1)};
    HRESULT hr = DwmEnableBlurBehindWindow(w, &bb);
    DeleteObject(bb.hRgnBlur);
    return hr;
}

int main(void)
{
    static const struct { const char *name; DWORD style; } styles[] = {
        {"overlapped", WS_OVERLAPPEDWINDOW}, {"thick", WS_POPUP | WS_THICKFRAME}, {"caption", WS_POPUP | WS_CAPTION}, {"border", WS_POPUP | WS_BORDER},
    };
    WNDCLASSW c = {.lpfnWndProc = plain, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"KeainieGlass"};
    char name[80];
    setvbuf(stdout, NULL, _IONBF, 0);
    c.hCursor = LoadCursorW(NULL, (WCHAR *)IDC_ARROW);
    RegisterClassW(&c);
    under = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, L"KeainieGlass", L"u", WS_POPUP, 80, 80, 500, 400, NULL, NULL, c.hInstance, NULL);
    ShowWindow(under, SW_SHOWNOACTIVATE);
    pump(200);
    for (int s = 0; s < 4; s++)
        for (whole = 0; whole < 2; whole++) {
            HWND w = make(0, styles[s].style, 260, 160);
#define ROW(what) do { put(w, 100, 80); snprintf(name, sizeof name, "%s_%s_%s", styles[s].name, whole ? "whole" : "kept", what); row(name, w, 5); } while (0)
            ROW("plain");
            blur(w, TRUE);
            ROW("blur");
            sheet(w, -1, -1, -1, -1);
            ROW("both");
            blur(w, FALSE);
            ROW("sheet");
            sheet(w, 0, 0, 0, 0);
            ROW("none");
            DestroyWindow(w);
            pump(60);
        }
    /* 先开玻璃再接管边框；换底下的颜色跟不跟着变 */
    whole = 0;
    HWND w = make(0, WS_OVERLAPPEDWINDOW, 260, 160);
    blur(w, TRUE);
    whole = 1;
    SetWindowPos(w, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    put(w, 100, 80);
    row("late_whole", w, 5);
    set_back(RGB(0xc0, 0x80, 0x10));
    row("late_back", w, 5);
    /* 开、关的几种写法：给不给区域、区域是不是空的 */
    whole = 0;
    set_back(RGB(0x20, 0x40, 0x60));
    for (int before = 0; before < 2; before++)
        for (int how = 0; how < 8; how++) {
            static const struct { DWORD flags; BOOL on, region; const char *name; } ways[] = {
                {DWM_BB_ENABLE, FALSE, FALSE, "off"}, {DWM_BB_ENABLE | DWM_BB_BLURREGION, FALSE, FALSE, "off_null"},
                {DWM_BB_ENABLE | DWM_BB_BLURREGION, FALSE, TRUE, "off_region"}, {DWM_BB_BLURREGION, FALSE, TRUE, "region"},
                {DWM_BB_BLURREGION, FALSE, FALSE, "null"}, {DWM_BB_BLURREGION, TRUE, TRUE, "region_true"},
                {DWM_BB_TRANSITIONONMAXIMIZED, FALSE, FALSE, "transition"}, {DWM_BB_ENABLE | DWM_BB_BLURREGION, TRUE, TRUE, "on_region"},
            };
            DWM_BLURBEHIND bb = {.dwFlags = ways[how].flags, .fEnable = ways[how].on, .hRgnBlur = ways[how].region ? CreateRectRgn(0, 0, -1, -1) : NULL};
            HRESULT hr;
            w = make(0, how & 1 ? WS_POPUP : WS_OVERLAPPEDWINDOW, 260, 160);
            if (before) blur(w, TRUE);
            put(w, 100, 80);
            hr = DwmEnableBlurBehindWindow(w, &bb);
            put(w, 100, 80);
            snprintf(name, sizeof name, "%s_%s_%08lx", before ? "blurred" : "fresh", ways[how].name, (unsigned long)hr);
            row(name, w, 5);
            DestroyWindow(w);
            pump(40);
        }
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
