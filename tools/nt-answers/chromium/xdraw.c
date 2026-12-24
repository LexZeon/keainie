/* SPDX-License-Identifier: MIT
 * 往别的进程的窗口上画（文档「GetDC」「BitBlt」「ReleaseDC」）：DC 要不要得到、裁到哪、看得见窗口原来的画面吗、画了窗口的主人看得见吗。
 * 不带参数是主人：开窗口，起另一个自己去画，等的时候照样收消息；画的那个用 SendMessage 问主人看见了什么。
 * 每行一个答案：XG/<题>\t<答案>。
 * 库：-lgdi32 -luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define ASK_PIXEL (WM_APP + 1) /* lParam 是客户区坐标：答主人在自己的 DC 里看见的颜色 */
#define DO (WM_APP + 2)        /* wParam 是做什么 */
static HWND main_window, inside, hidden, clipping, clipped_child, moving;
static int painted;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    switch (m) {
    case ASK_PIXEL: { HDC dc = GetDC(h); COLORREF c = GetPixel(dc, (short)LOWORD(l), (short)HIWORD(l)); ReleaseDC(h, dc); return c; }
    case DO:
        if (w == 1) { DestroyWindow(moving); return 1; }
        if (w == 2) { SetWindowPos(moving, 0, 300, 300, 150, 90, SWP_NOZORDER | SWP_NOACTIVATE); UpdateWindow(moving); return 1; }
        if (w == 3) { HDC dc = GetDC(h); RECT r = {0, 0, 30, 30}; HBRUSH b = CreateSolidBrush(RGB(9, 8, 7)); FillRect(dc, &r, b); DeleteObject(b); ReleaseDC(h, dc); GdiFlush(); return 1; }
        if (w == 4) return painted;
        if (w == 5) { InvalidateRect(h, NULL, TRUE); return 1; }
        return 0;
    case WM_PAINT: { PAINTSTRUCT ps; BeginPaint(h, &ps); EndPaint(h, &ps); painted++; return 0; }
    }
    return DefWindowProcW(h, m, w, l);
}
static HWND make(HWND parent, DWORD style, int x, int y, int w, int h, HBRUSH brush, const WCHAR *name)
{
    WNDCLASSW c = {0};
    HWND out;
    c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = name; c.hbrBackground = brush;
    RegisterClassW(&c);
    out = CreateWindowExW(0, name, name, style, x, y, w, h, parent, 0, c.hInstance, 0);
    UpdateWindow(out);
    return out;
}
static const char *err(void) { static char b[4][20]; static int i; char *o = b[i = (i + 1) & 3]; sprintf(o, "e%lu", GetLastError()); SetLastError(0); return o; }
static COLORREF seen(HWND h, int x, int y) { GdiFlush(); return (COLORREF)SendMessageW(h, ASK_PIXEL, 0, MAKELPARAM(x, y)); }
static void facts(const char *name, HWND h, HDC dc)
{
    RECT clip = {-9, -9, -9, -9}; POINT o = {-9, -9}, at = {0, 0}; int kind;
    const char *e = err();
    kind = GetClipBox(dc, &clip);
    GetDCOrgEx(dc, &o);
    ClientToScreen(h, &at);
    printf("XG/%s\tdc=%d %s mine=%d box=%d %ld,%ld,%ld,%ld origin=%ld,%ld first=%06lx\n", name, dc != 0, e, WindowFromDC(dc) == h,
        kind, clip.left, clip.top, clip.right, clip.bottom, o.x - at.x, o.y - at.y, GetPixel(dc, 5, 5));
}
static void child(HWND *w)
{
    HWND top = w[0], in = w[1], hid = w[2], cl = w[3], cc = w[4], mv = w[5];
    HDC dc, mem; RECT r = {10, 10, 40, 30}; HBRUSH red = CreateSolidBrush(RGB(200, 10, 20)); BOOL ok; HBITMAP bm; DWORD *bits;
    BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), 20, -10, 1, 32, BI_RGB}};
    int i;
    SetLastError(0);
    dc = GetDC(top); facts("get", top, dc);
    ok = FillRect(dc, &r, red);
    printf("XG/fill\t%d %s mine=%06lx,%06lx his=%06lx,%06lx\n", ok, err(), GetPixel(dc, 11, 11), GetPixel(dc, 41, 11), seen(top, 11, 11), seen(top, 41, 11));
    /* 用到原来画面的光栅操作 */
    PatBlt(dc, 5, 5, 10, 10, DSTINVERT);
    printf("XG/invert\tmine=%06lx,%06lx his=%06lx,%06lx\n", GetPixel(dc, 6, 6), GetPixel(dc, 12, 12), seen(top, 6, 6), seen(top, 12, 12));
    mem = CreateCompatibleDC(dc);
    bm = CreateDIBSection(mem, &bi, 0, (void **)&bits, NULL, 0);
    SelectObject(mem, bm);
    for (i = 0; i < 200; i++) bits[i] = 0x00102030 + i;
    ok = BitBlt(dc, 50, 40, 20, 10, mem, 0, 0, SRCCOPY);
    printf("XG/blt\t%d %s his=%06lx,%06lx,%06lx\n", ok, err(), seen(top, 50, 40), seen(top, 69, 49), seen(top, 70, 49));
    /* 主人画过以后，这个 DC 看得见 */
    SendMessageW(top, DO, 3, 0);
    printf("XG/his_paint\tmine=%06lx,%06lx\n", GetPixel(dc, 2, 2), GetPixel(dc, 29, 29));
    memset(bits, 0, 800);
    ok = BitBlt(mem, 0, 0, 20, 10, dc, 20, 24, SRCCOPY); GdiFlush();
    printf("XG/read_back\t%d %s %06lx %06lx\n", ok, err(), bits[0] & 0xffffff, bits[199] & 0xffffff);
    printf("XG/release\t%d %s\n", ReleaseDC(top, dc), err());
    printf("XG/after_release\this=%06lx,%06lx\n", seen(top, 2, 2), seen(top, 35, 15));
    /* 整个窗口的 */
    dc = GetWindowDC(top); facts("window_dc", top, dc); ReleaseDC(top, dc);
    dc = GetDCEx(top, NULL, DCX_WINDOW | DCX_CACHE); facts("dcx_window", top, dc); ReleaseDC(top, dc);
    dc = GetDCEx(top, NULL, 0); facts("dcx_0", top, dc); ReleaseDC(top, dc);
    dc = GetDCEx(top, CreateRectRgn(0, 0, 7, 9), DCX_CACHE | DCX_INTERSECTRGN); facts("dcx_region", top, dc); ReleaseDC(top, dc);
    /* 子窗口 */
    dc = GetDC(in); facts("inside", in, dc);
    FillRect(dc, &r, red);
    printf("XG/inside_fill\this=%06lx,%06lx\n", seen(in, 11, 11), seen(in, 9, 11));
    ReleaseDC(in, dc);
    /* 会裁掉子窗口的 */
    dc = GetDC(cl); facts("clipping", cl, dc);
    r.right = 200; r.bottom = 200; FillRect(dc, &r, red);
    printf("XG/clipping_fill\this=%06lx child=%06lx\n", seen(cl, 15, 15), seen(cc, 5, 5));
    ReleaseDC(cl, dc);
    /* 藏着的 */
    dc = GetDC(hid); facts("hidden", hid, dc); ReleaseDC(hid, dc);
    /* BeginPaint 别人的 */
    { PAINTSTRUCT ps; memset(&ps, 0, sizeof ps); InvalidateRect(mv, NULL, TRUE); SetLastError(0); dc = BeginPaint(mv, &ps);
      printf("XG/begin_paint\t%d %s erase=%d rc=%ld,%ld,%ld,%ld\n", dc != 0, err(), ps.fErase, ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom);
      printf("XG/end_paint\t%d %s\n", EndPaint(mv, &ps), err()); }
    /* 拿着 DC 时主人挪了、改了大小 */
    dc = GetDC(mv); facts("before_move", mv, dc);
    SendMessageW(top, DO, 2, 0);
    facts("after_move", mv, dc);
    r.right = 140; r.bottom = 25; FillRect(dc, &r, red);
    printf("XG/moved_fill\this=%06lx,%06lx\n", seen(mv, 11, 11), seen(mv, 120, 11));
    /* 拿着 DC 时窗口没了 */
    SendMessageW(top, DO, 1, 0);
    facts("after_destroy", mv, dc);
    printf("XG/destroyed_fill\t%d %s\n", FillRect(dc, &r, red), err());
    printf("XG/destroyed_release\t%d %s\n", ReleaseDC(mv, dc), err());
    dc = GetDC(mv); printf("XG/get_destroyed\t%d %s\n", dc != 0, err());
    dc = GetWindowDC(mv); printf("XG/window_dc_destroyed\t%d %s\n", dc != 0, err());
    /* 同时拿好几个 */
    { HDC a = GetDC(top), b = GetDC(top); RECT q = {0, 50, 9, 59};
      FillRect(a, &q, red); printf("XG/two\tsame=%d b=%06lx\n", a == b, GetPixel(b, 1, 51));
      printf("XG/release_wrong\t%d %s\n", ReleaseDC(in, a), err()); ReleaseDC(top, a); ReleaseDC(top, b); }
}
int main(int argc, char **argv)
{
    HANDLE done;
    char line[700], self[MAX_PATH];
    STARTUPINFOA s = {sizeof s};
    PROCESS_INFORMATION p;
    MSG m;
    setvbuf(stdout, NULL, _IONBF, 0);
    SetProcessDPIAware();
    if (argc > 7) {
        HWND w[6];
        for (int i = 0; i < 6; i++) w[i] = (HWND)(ULONG_PTR)strtoul(argv[2 + i], NULL, 16);
        child(w);
        return 0;
    }
    main_window = make(0, WS_POPUP | WS_VISIBLE, 100, 100, 200, 120, CreateSolidBrush(RGB(1, 2, 3)), L"xg-top");
    inside = make(main_window, WS_CHILD | WS_VISIBLE, 120, 20, 60, 60, CreateSolidBrush(RGB(4, 5, 6)), L"xg-in");
    hidden = make(0, WS_POPUP, 100, 100, 200, 120, CreateSolidBrush(RGB(1, 2, 3)), L"xg-hidden");
    clipping = make(0, WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, 400, 100, 200, 120, CreateSolidBrush(RGB(1, 2, 3)), L"xg-clip");
    clipped_child = make(clipping, WS_CHILD | WS_VISIBLE, 50, 20, 60, 60, CreateSolidBrush(RGB(4, 5, 6)), L"xg-clipped");
    moving = make(0, WS_POPUP | WS_VISIBLE, 100, 300, 100, 60, CreateSolidBrush(RGB(1, 2, 3)), L"xg-moving");
    for (DWORD t = GetTickCount(); GetTickCount() - t < 500; Sleep(10)) while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    GetModuleFileNameA(NULL, self, MAX_PATH);
    sprintf(line, "\"%s\" draw %lx %lx %lx %lx %lx %lx x", self, (DWORD)(ULONG_PTR)main_window, (DWORD)(ULONG_PTR)inside, (DWORD)(ULONG_PTR)hidden,
        (DWORD)(ULONG_PTR)clipping, (DWORD)(ULONG_PTR)clipped_child, (DWORD)(ULONG_PTR)moving);
    s.dwFlags = STARTF_USESTDHANDLES; s.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE); s.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    SetHandleInformation(s.hStdOutput, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &s, &p)) { printf("XG/no_child\t%lu\n", GetLastError()); return 1; }
    done = p.hProcess;
    for (DWORD t = GetTickCount(); GetTickCount() - t < 20000;) {
        if (MsgWaitForMultipleObjects(1, &done, FALSE, 1000, QS_ALLINPUT) == WAIT_OBJECT_0) break;
        while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    }
    printf("XG/painted\tmore=%d\n", painted > 0);
    return 0;
}
