/* SPDX-License-Identifier: MIT
 * 形状、字号、平铺给到 32 位的边上时答什么：椭圆和圆角矩形区域、边框、很大的窗口画得到哪、一扇能挪的都没有的平铺和层叠、很大的字。
 * 据微软 CreateEllipticRgn、CreateRoundRectRgn、FrameRgn、TileWindows、CascadeWindows、CreateFont 的说明，没写的问真机。
 * 链接 -lgdi32 -luser32。 */
#include <windows.h>
#include <limits.h>
#include <stdio.h>

static HWND make(DWORD style, int x, int y, int cx, int cy, HWND parent)
{
    return CreateWindowExW(0, L"FarShape", L"", style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
}

static void region(const char *name, int i, HRGN h)
{
    RECT r = {9, 9, 9, 9};
    int kind = h ? GetRgnBox(h, &r) : -1;
    DWORD size = h ? GetRegionData(h, 0, NULL) : 0;
    printf("%s_%d\t%d %ld,%ld,%ld,%ld size=%lu\n", name, i, kind, r.left, r.top, r.right, r.bottom, size);
    if (h) DeleteObject(h);
}

static void shapes(void)
{
    static const RECT r[] = {
        {0, 0, 70000, 40}, {0, 0, 40, 70000}, {-300000, -300000, 300000, 300000}, {0, 0, 0x7ffffff, 20}, {0, 0, 0x8000000, 20},
        {-0x8000000, 0, 0x7ffffff, 20}, {INT_MIN, 0, INT_MAX, 20}, {INT_MIN, 0, 5, 20}, {5, 0, INT_MAX, 20}, {INT_MAX - 30, 0, INT_MAX, 20},
        {0, INT_MAX - 20, 30, INT_MAX}, {0, INT_MIN, 30, INT_MIN + 20}, {0, 0, 20, 0x7ffffff}, {0, 0, 20, 0x8000000},
        {0, INT_MIN, 20, INT_MAX}, {INT_MIN, INT_MIN, INT_MAX, INT_MAX}, {0, 0, INT_MAX, INT_MAX}, {0x7fffff0, 0, 0x8000010, 20},
    };
    for (int i = 0; i < (int)ARRAYSIZE(r); ++i) {
        region("ellipse", i, CreateEllipticRgn(r[i].left, r[i].top, r[i].right, r[i].bottom));
        region("round", i, CreateRoundRectRgn(r[i].left, r[i].top, r[i].right, r[i].bottom, 12, 8));
    }
    // 高到多少不肯：窄的、方的
    for (int k = 20; k < 27; ++k) {
        region("tall", k, CreateEllipticRgn(0, 0, 20, 1 << k));
        region("tall_round", k, CreateRoundRectRgn(0, 0, 20, 1 << k, 12, 8));
        region("wide", k, CreateEllipticRgn(0, 0, 1 << k, 20));
        if (k < 25) region("disc", k, CreateEllipticRgn(-(1 << k), -(1 << k), 1 << k, 1 << k));
    }
    region("tall_round", 100, CreateRoundRectRgn(0, 0, 20, INT_MAX / 20, 12, 8));
    region("tall_round", 101, CreateRoundRectRgn(0, 0, 20, INT_MAX / 20 + 1, 12, 8));
    region("tall_round", 102, CreateRoundRectRgn(0, 0, 20, INT_MAX / 20 + 3, 12, 8));
    static const int corner[] = {INT_MIN, -5, 0, 1, 70000, 0x8000000, INT_MAX};
    for (int i = 0; i < (int)ARRAYSIZE(corner); ++i) {
        region("corner_w", i, CreateRoundRectRgn(0, 0, 60, 40, corner[i], 8));
        region("corner_h", i, CreateRoundRectRgn(0, 0, 60, 40, 8, corner[i]));
        region("corner_both", i, CreateRoundRectRgn(0, 0, 60, 40, corner[i], corner[i]));
    }
}

static unsigned painted(HDC dc)
{
    unsigned n = 0;
    for (int y = 0; y < 30; ++y) for (int x = 0; x < 40; ++x) n += GetPixel(dc, x, y) != 0;
    return n;
}

static void drawings(void)
{
    static const int far_[] = {INT_MIN, -70000, -5, 0, 70000, 0x8000000, INT_MAX};
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP bits = CreateBitmap(40, 30, 1, 32, NULL);
    HRGN all = CreateRectRgn(2, 2, 38, 28), big = CreateRectRgn(-0x7ffffff, -0x7ffffff, 0x7ffffff, 0x7ffffff);
    SelectObject(dc, bits);
    SelectObject(dc, GetStockObject(WHITE_BRUSH));
    SelectObject(dc, GetStockObject(NULL_PEN));
    for (int i = 0; i < (int)ARRAYSIZE(far_); ++i) {
        int v = far_[i], ok;
        PatBlt(dc, 0, 0, 40, 30, BLACKNESS);
        ok = FrameRgn(dc, all, GetStockObject(WHITE_BRUSH), v, 1);
        printf("frame_w_%d\t%d %u\n", i, ok, painted(dc));
        PatBlt(dc, 0, 0, 40, 30, BLACKNESS);
        ok = FrameRgn(dc, big, GetStockObject(WHITE_BRUSH), 3, v);
        printf("frame_h_%d\t%d %u\n", i, ok, painted(dc));
        PatBlt(dc, 0, 0, 40, 30, BLACKNESS);
        ok = Ellipse(dc, v, 3, 20, 20);
        printf("ellipse_x_%d\t%d %u\n", i, ok, painted(dc));
        PatBlt(dc, 0, 0, 40, 30, BLACKNESS);
        ok = Rectangle(dc, 5, v, 20, 20);
        printf("rectangle_y_%d\t%d %u\n", i, ok, painted(dc));
        PatBlt(dc, 0, 0, 40, 30, BLACKNESS);
        ok = PatBlt(dc, 5, 5, v, 6, PATCOPY);
        printf("patblt_w_%d\t%d %u\n", i, ok, painted(dc));
        PatBlt(dc, 0, 0, 40, 30, BLACKNESS);
        ok = PatBlt(dc, v, 5, INT_MAX, 6, PATCOPY);
        printf("patblt_x_%d\t%d %u\n", i, ok, painted(dc));
        LOGFONTW f = {.lfHeight = v, .lfFaceName = L"Arial"};
        HFONT font = CreateFontIndirectW(&f);
        HGDIOBJ was = SelectObject(dc, font);
        TEXTMETRICW t = {0};
        SIZE s = {-1, -1};
        ok = GetTextMetricsW(dc, &t);
        int also = GetTextExtentPoint32W(dc, L"far", 3, &s);
        printf("font_%d\t%d %d h=%ld a=%ld d=%ld ave=%ld size=%ld,%ld\n", i, font != NULL, ok, t.tmHeight, t.tmAscent, t.tmDescent,
               t.tmAveCharWidth, also ? s.cx : -9, also ? s.cy : -9);
        SelectObject(dc, was);
        DeleteObject(font);
    }
    DeleteObject(all);
    DeleteObject(big);
    DeleteDC(dc);
    DeleteObject(bits);
}

static void arrange(void)
{
    HWND top = make(WS_POPUP, 0, 0, 600, 500, NULL);
    HWND bare[2] = {make(WS_CHILD | WS_VISIBLE, 1, 2, 30, 40, top), make(WS_CHILD, 1, 2, 30, 40, top)};
    HWND two[2] = {make(WS_CHILD | WS_VISIBLE | WS_CAPTION | WS_THICKFRAME, 1, 2, 90, 80, top),
                   make(WS_CHILD | WS_VISIBLE | WS_CAPTION, 3, 4, 90, 80, top)};
    for (int how = 0; how < 2; ++how) {
        UINT flags = how ? MDITILE_HORIZONTAL : MDITILE_VERTICAL;
        SetLastError(0);
        int a = TileWindows(top, flags, NULL, 2, bare), e = (int)GetLastError();
        SetLastError(0);
        int b = TileWindows(top, flags, NULL, 0, two), g = (int)GetLastError();
        printf("tile_none_%d\t%d %d %d %d %d\n", how, a, e, b, g, TileWindows(bare[0], flags, NULL, 0, NULL));
    }
    printf("cascade_none\t%d %d\n", CascadeWindows(top, 0, NULL, 2, bare), CascadeWindows(bare[0], 0, NULL, 0, NULL));
    DestroyWindow(top);
}

static void large(void)
{
    static const SIZE size[] = {{20000, 20000}, {65535, 65535}, {65535, 40}, {40, 65535}};
    for (int i = 0; i < (int)ARRAYSIZE(size); ++i) {
        HWND w = make(WS_POPUP, 0, 0, 40, 40, NULL);
        ShowWindow(w, SW_SHOWNOACTIVATE);
        SetWindowPos(w, NULL, 0, 0, size[i].cx, size[i].cy, SWP_NOZORDER | SWP_NOACTIVATE);
        HDC dc = GetDC(w);
        RECT c, b = {0};
        GetClientRect(w, &c);
        GetClipBox(dc, &b);
        int ok = PatBlt(dc, 0, 0, size[i].cx, size[i].cy, WHITENESS);
        SetPixel(dc, 5, 6, 0x123456);
        /* 画得到的不过屏幕那么大；65535 见方的真机上什么也画不上，那一行不印颜色 */
        printf("large_%d\tc=%ld,%ld ok=%d seen=%d", i, c.right, c.bottom, ok,
               b.right <= GetSystemMetrics(SM_CXSCREEN) && b.bottom <= GetSystemMetrics(SM_CYSCREEN));
        if (i == 1) printf("\n"); else printf(" near=%lx\n", GetPixel(dc, 5, 6));
        ReleaseDC(w, dc);
        DestroyWindow(w);
    }
}

int main(void)
{
    WNDCLASSW wc = {.lpfnWndProc = DefWindowProcW, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"FarShape"};
    setvbuf(stdout, NULL, _IONBF, 0);
    RegisterClassW(&wc);
    arrange();
    large();
    shapes();
    drawings();
    return 0;
}
