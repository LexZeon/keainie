/* SPDX-License-Identifier: MIT
 * 玻璃窗口（文档「DwmExtendFrameIntoClientArea」「DwmEnableBlurBehindWindow」「DWM_BLURBEHIND」「MARGINS」）：平常的窗口（没有 WS_EX_LAYERED），
 * 往上画的像素带着透明度，合成时就照它混。火狐、Chromium 的菜单和提示，GLFW、SDL、Qt 的透明窗口都这么做。
 * 底下垫一扇纯色的置顶窗口，上面的也置顶，屏幕上读点。一行一题「Glass/<题>\t<答案>」，真 Windows 2025 的答案在 glass/windows-2025.tsv。
 * 编译：x86_64-w64-mingw32-gcc -O1 -static glass.c -ldwmapi -lgdi32 -luser32 */
#define WINVER 0x0A00
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <dwmapi.h>
#include <stdio.h>

static HWND under;
static COLORREF back = RGB(0x20, 0x40, 0x60);

static LRESULT CALLBACK plain(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_PAINT) { PAINTSTRUCT p; HDC d = BeginPaint(w, &p); if (w == under) { RECT r = {0, 0, 600, 600}; HBRUSH b = CreateSolidBrush(back); FillRect(d, &r, b); DeleteObject(b); } EndPaint(w, &p); return 0; }
    if (m == WM_ERASEBKGND && w != under) return 1;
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
    ShowWindow(w, SW_SHOWNOACTIVATE); pump(60); return w;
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

static LONG CALLBACK broke(EXCEPTION_POINTERS *e) { printf("broke %08lx\n", e->ExceptionRecord->ExceptionCode); ExitThread(0); }
static DWORD WINAPI null_margins(void *w) { printf("Glass/null_margins\t"); printf("%08lx\n", DwmExtendFrameIntoClientArea(w, NULL)); return 0; }
static DWORD WINAPI null_blur(void *w) { printf("Glass/null_blur\t"); printf("%08lx\n", DwmEnableBlurBehindWindow(w, NULL)); return 0; }

int main(int argc, char **argv)
{
    WNDCLASSW c = {0}; HWND w, child; HRESULT hr; BOOL on = 0; DWM_BLURBEHIND bb = {0}; HDC d; RECT r; HBRUSH b; int i; char name[40]; RECT f;
    (void)argc; (void)argv; setvbuf(stdout, NULL, _IONBF, 0);
    c.lpfnWndProc = plain; c.hInstance = GetModuleHandleW(NULL); c.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW); c.lpszClassName = L"KeainieGlass"; RegisterClassW(&c);
    under = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, L"KeainieGlass", L"u", WS_POPUP, 100, 100, 400, 400, NULL, NULL, c.hInstance, NULL); ShowWindow(under, SW_SHOWNOACTIVATE); pump(200);
    hr = DwmIsCompositionEnabled(&on); printf("Glass/composition\t%08lx %d\n", hr, on);

    w = make(0, WS_POPUP, 100, 80);
    put(w, 100, 80); row("popup_plain", w, 5);
    printf("Glass/popup_sheet_set\t%08lx\n", sheet(w, -1, -1, -1, -1)); pump(100); row("popup_sheet_before_paint", w, 5);
    put(w, 100, 80); row("popup_sheet", w, 5);
    set_back(RGB(255, 255, 255)); row("popup_sheet_on_white", w, 5); set_back(RGB(0, 0, 0)); row("popup_sheet_on_black", w, 5); set_back(RGB(0x20, 0x40, 0x60));
    d = GetDC(w); printf("Glass/popup_sheet_dc\t%06lX %06lX %06lX\n", GetPixel(d, 5, 5), GetPixel(d, 25, 5), GetPixel(d, 45, 5));
    /* GDI 自己画的没有透明度 */
    SetRect(&r, 0, 40, 100, 50); b = CreateSolidBrush(RGB(0, 0, 0)); FillRect(d, &r, b); DeleteObject(b);
    SetRect(&r, 0, 50, 100, 60); b = CreateSolidBrush(RGB(0x80, 0x10, 0x20)); FillRect(d, &r, b); DeleteObject(b);
    SetRect(&r, 0, 60, 100, 70); FillRect(d, &r, GetStockObject(WHITE_BRUSH)); PatBlt(d, 0, 70, 100, 10, BLACKNESS); GdiFlush(); ReleaseDC(w, d); pump(80);
    printf("Glass/popup_sheet_gdi\tblack=%06lX dark=%06lX white=%06lX blackness=%06lX\n", at(w, 5, 45), at(w, 5, 55), at(w, 5, 65), at(w, 5, 75));
    printf("Glass/popup_sheet_off\t%08lx\n", sheet(w, 0, 0, 0, 0)); pump(100); row("popup_off", w, 5);
    /* 只有边上是玻璃：左 20 右 10 上 10 下 30 */
    printf("Glass/popup_edges_set\t%08lx\n", sheet(w, 20, 10, 10, 30)); put(w, 100, 80); row("popup_edges_top", w, 5); row("popup_edges_middle", w, 25); row("popup_edges_bottom", w, 75);
    printf("Glass/popup_one_minus\t%08lx\n", sheet(w, -1, 0, 0, 0)); put(w, 100, 80); row("popup_one_minus_seen", w, 25);
    printf("Glass/popup_minus_two\t%08lx\n", sheet(w, 0, 0, -2, 0)); put(w, 100, 80); row("popup_minus_two_seen", w, 25);
    printf("Glass/popup_too_big\t%08lx\n", sheet(w, 500, 0, 0, 0)); put(w, 100, 80); row("popup_too_big_seen", w, 25);
    printf("Glass/popup_edges_meet\t%08lx\n", sheet(w, 60, 60, 0, 0)); put(w, 100, 80); row("popup_edges_meet_seen", w, 25);
    sheet(w, -1, -1, -1, -1); put(w, 100, 80); SetWindowPos(w, NULL, 0, 0, 100, 60, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); pump(100); row("popup_sheet_resized", w, 5);
    ShowWindow(w, SW_HIDE); pump(60); ShowWindow(w, SW_SHOWNOACTIVATE); pump(60); put(w, 100, 60); row("popup_sheet_shown_again", w, 5);
    /* 里头的子窗口也照像素的透明度 */
    child = CreateWindowExW(0, L"KeainieGlass", L"c", WS_CHILD | WS_VISIBLE, 0, 0, 100, 20, w, NULL, c.hInstance, NULL); pump(60); put(child, 100, 20); row("popup_sheet_child", child, 5);
    printf("Glass/child_set\t%08lx\n", sheet(child, -1, -1, -1, -1));
    DestroyWindow(w); pump(60);
    printf("Glass/gone\t%08lx\n", sheet(w, -1, -1, -1, -1)); printf("Glass/no_window\t%08lx\n", sheet(NULL, -1, -1, -1, -1)); printf("Glass/desktop\t%08lx\n", sheet(GetDesktopWindow(), -1, -1, -1, -1));

    /* 显示以前就说 */
    w = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, L"KeainieGlass", L"g", WS_POPUP, 120, 120, 100, 80, NULL, NULL, c.hInstance, NULL);
    printf("Glass/hidden_set\t%08lx\n", sheet(w, -1, -1, -1, -1));
    ShowWindow(w, SW_SHOWNOACTIVATE); pump(60); put(w, 100, 80); row("hidden_seen", w, 5); DestroyWindow(w); pump(60);

    /* 带边框的几样 */
    for (i = 0; i < 6; i++) {
        static const DWORD styles[6] = {WS_OVERLAPPEDWINDOW, WS_POPUP | WS_BORDER, WS_POPUP | WS_THICKFRAME, WS_POPUP | WS_DLGFRAME, WS_POPUP | WS_CAPTION, WS_POPUP | WS_CAPTION | WS_SYSMENU}; static const char *const names[6] = {"framed", "border", "thick", "dialog", "caption", "caption_menu"};
        w = make(0, styles[i], 260, 160); hr = sheet(w, -1, -1, -1, -1); put(w, 100, 80); snprintf(name, sizeof name, "%s_%08lx", names[i], (unsigned long)hr); row(name, w, 5);
        ZeroMemory(&f, sizeof f); hr = DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &f, sizeof f); GetWindowRect(w, &r); printf("Glass/%s_bounds\t%08lx %ld %ld %ld %ld\n", names[i], hr, f.left - r.left, f.top - r.top, r.right - f.right, r.bottom - f.bottom);
        DestroyWindow(w); pump(60);
    }
    /* 边框还在、只有顶上一条是玻璃（自己画标题栏的程序）；窗口在前台时 */
    w = make(0, WS_OVERLAPPEDWINDOW, 260, 160); sheet(w, 0, 0, 10, 0); put(w, 100, 80); row("framed_top", w, 5); row("framed_top_below", w, 25);
    sheet(w, -1, -1, -1, -1); SetForegroundWindow(w); pump(150); put(w, 100, 80); row(GetForegroundWindow() == w ? "framed_front" : "framed_not_front", w, 5);
    SetWindowLongW(w, GWL_STYLE, WS_POPUP | WS_VISIBLE); SetWindowPos(w, NULL, 120, 120, 100, 80, SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE); pump(100); put(w, 100, 80); row("framed_then_bare", w, 5); DestroyWindow(w); pump(60);

    /* 模糊背后 */
    w = make(0, WS_POPUP, 100, 80); bb.dwFlags = DWM_BB_ENABLE; bb.fEnable = TRUE;
    printf("Glass/blur_set\t%08lx\n", DwmEnableBlurBehindWindow(w, &bb)); put(w, 100, 80); row("blur_whole", w, 5);
    bb.dwFlags = DWM_BB_ENABLE | DWM_BB_BLURREGION; bb.hRgnBlur = CreateRectRgn(0, 0, -1, -1); printf("Glass/blur_region_set\t%08lx\n", DwmEnableBlurBehindWindow(w, &bb)); put(w, 100, 80); row("blur_region_glfw", w, 5);
    DeleteObject(bb.hRgnBlur); bb.hRgnBlur = CreateRectRgn(0, 0, 0, 0); printf("Glass/blur_empty_set\t%08lx\n", DwmEnableBlurBehindWindow(w, &bb)); put(w, 100, 80); row("blur_region_empty", w, 5);
    DeleteObject(bb.hRgnBlur); bb.hRgnBlur = CreateRectRgn(0, 0, 50, 40); printf("Glass/blur_part_set\t%08lx\n", DwmEnableBlurBehindWindow(w, &bb)); put(w, 100, 80); row("blur_region_part", w, 5); row("blur_region_below", w, 65);
    bb.dwFlags = DWM_BB_ENABLE; bb.fEnable = FALSE; printf("Glass/blur_off_set\t%08lx\n", DwmEnableBlurBehindWindow(w, &bb)); pump(100); put(w, 100, 80); row("blur_off", w, 5);
    bb.dwFlags = 0; bb.fEnable = TRUE; printf("Glass/blur_no_flags\t%08lx\n", DwmEnableBlurBehindWindow(w, &bb)); put(w, 100, 80); row("blur_no_flags_seen", w, 5);
    bb.dwFlags = 0x80; printf("Glass/blur_bad_flags\t%08lx\n", DwmEnableBlurBehindWindow(w, &bb)); printf("Glass/blur_no_window\t%08lx\n", DwmEnableBlurBehindWindow(NULL, &bb));
    DestroyWindow(w); pump(60);

    /* 和分层窗口一起 */
    w = make(WS_EX_LAYERED, WS_POPUP, 100, 80); SetLayeredWindowAttributes(w, 0, 128, LWA_ALPHA); hr = sheet(w, -1, -1, -1, -1); put(w, 100, 80); snprintf(name, sizeof name, "layered_%08lx", (unsigned long)hr); row(name, w, 5); DestroyWindow(w);
    /* WS_EX_TRANSPARENT 的 */
    w = make(WS_EX_TRANSPARENT, WS_POPUP, 100, 80); sheet(w, -1, -1, -1, -1); put(w, 100, 80); row("click_through", w, 5); DestroyWindow(w);
    /* 切过形状的 */
    w = make(0, WS_POPUP, 100, 80); SetWindowRgn(w, CreateRectRgn(0, 0, 50, 80), TRUE); sheet(w, -1, -1, -1, -1); put(w, 100, 80); row("cut", w, 5); DestroyWindow(w);
    /* 空指针：会让线程出错的话，那就是答案 */
    AddVectoredExceptionHandler(1, broke); w = make(0, WS_POPUP, 100, 80);
    WaitForSingleObject(CreateThread(NULL, 0, null_margins, w, 0, NULL), 5000); WaitForSingleObject(CreateThread(NULL, 0, null_blur, w, 0, NULL), 5000);
    printf("Glass/end\tok\n"); return 0;
}
