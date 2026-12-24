/* SPDX-License-Identifier: MIT
 * 画在带颜色表的 DIB section（1、4、8 位）上（文档「CreateDIBSection」「SetROP2」「CreatePen」「TextOutW」「DrawFocusRect」）：线、虚线、
 * 粗线、形状、字落到哪一号，二元光栅操作算的是号码还是颜色，字抗不抗锯齿；DIB_PAL_COLORS 的图案画刷像素从哪儿起
 * （「CreateDIBPatternBrushPt」）；1 位 DIB section 当掩码（「MaskBlt」「PlgBlt」）；GetBitmapBits、SetBitmapBits 碰上 DIB section；
 * 顶点在画面外很远的三角渐变（「GradientFill」）；两条线程同时写同一行；先选一个圆的裁剪再画形状、铺图案。
 * window.c 在 probe_under() 以后调 probe_dibdraw()。 */

typedef struct { BITMAPINFOHEADER h; DWORD c[256]; } DIBDRAW_INFO;

static DWORD dibdraw_seed;
static DWORD dibdraw_random(void)
{
    dibdraw_seed ^= dibdraw_seed << 13; dibdraw_seed ^= dibdraw_seed >> 17; dibdraw_seed ^= dibdraw_seed << 5;
    return dibdraw_seed;
}

/* 高是负的从上往下；masks 给了的是 BI_BITFIELDS */
static HBITMAP dibdraw_make(int w, int h, int bpp, const DWORD *table, const DWORD *masks, void **bits)
{
    DIBDRAW_INFO b; int i; ZeroMemory(&b, sizeof(b));
    b.h.biSize = 40; b.h.biWidth = w; b.h.biHeight = h; b.h.biPlanes = 1; b.h.biBitCount = (WORD)bpp; b.h.biCompression = masks ? BI_BITFIELDS : BI_RGB;
    for (i = 0; table && i < 1 << bpp; i++) b.c[i] = table[i];
    for (i = 0; masks && i < 3; i++) b.c[i] = masks[i];
    return CreateDIBSection(NULL, (BITMAPINFO *)&b, DIB_RGB_COLORS, bits, NULL, 0);
}

static void dibdraw_hex(const BYTE *b, int n)
{
    int i; GdiFlush(); for (i = 0; i < n; i++) printf("%s%02X", i && i % 4 == 0 ? " " : "", b[i]);
}

/* 出现过哪几号；`bpp` 位 */
static void dibdraw_seen(const BYTE *b, int bytes, int bpp)
{
    int i, k, seen[256] = {0}; GdiFlush();
    for (i = 0; i < bytes; i++) for (k = 0; k < 8 / bpp; k++) seen[b[i] >> (k * bpp) & ((1 << bpp) - 1)]++;
    for (i = 0; i < 256; i++) if (seen[i]) printf(" %02X", i);
}

static void dibdraw_lines(int bpp)
{
    DWORD table[256]; int i, stride = 32 * bpp / 8; BYTE *b, fill = bpp == 8 ? 0x3C : bpp == 4 ? 0x33 : 0x5A;
    HDC dc = CreateCompatibleDC(NULL); HGDIOBJ old, pen, first; HBITMAP dib; RECT r = {1, 1, 14, 7}; POINT zig[4] = {{1, 1}, {9, 6}, {14, 2}, {28, 5}}; HBRUSH br;
    static const int styles[] = {PS_DOT, PS_DASH, PS_DASHDOT, PS_DASHDOTDOT};
    dibdraw_seed = 777; for (i = 0; i < 256; i++) table[i] = dibdraw_random() & 0xFFFFFF;
    dib = dibdraw_make(32, -8, bpp, table, NULL, (void **)&b); first = SelectObject(dc, dib);
    pen = CreatePen(PS_SOLID, 1, RGB(0x64, 0x96, 0xC8)); old = SelectObject(dc, pen);
    printf("Window/dibdraw_rop_%d\t", bpp);
    for (i = 1; i <= 16; i++) { int ok; memset(b, fill, stride); SetROP2(dc, i); MoveToEx(dc, 1, 0, NULL); ok = LineTo(dc, 21, 0); GdiFlush(); printf("%s%d:%d:%02X%02X", i > 1 ? " " : "", i, ok, b[0], b[1]); }
    printf("\n"); SetROP2(dc, R2_COPYPEN); SelectObject(dc, old); DeleteObject(pen);
    SetBkColor(dc, RGB(0xC8, 0x64, 0x32));
    for (i = 0; i < 8; i++) {
        pen = CreatePen(styles[i / 2], 1, RGB(0x64, 0x96, 0xC8)); old = SelectObject(dc, pen); SetBkMode(dc, i % 2 ? TRANSPARENT : OPAQUE);
        memset(b, fill, stride); MoveToEx(dc, 0, 0, NULL); LineTo(dc, 32, 0);
        printf("Window/dibdraw_dash_%d_%d\t", bpp, i); dibdraw_hex(b, stride); printf("\n"); SelectObject(dc, old); DeleteObject(pen);
    }
    SetBkMode(dc, OPAQUE);
    pen = CreatePen(PS_SOLID, 3, RGB(0x64, 0x96, 0xC8)); old = SelectObject(dc, pen); memset(b, fill, stride * 8); MoveToEx(dc, 4, 3, NULL); LineTo(dc, 20, 3);
    printf("Window/dibdraw_wide_%d\t", bpp); dibdraw_hex(b + stride * 3, stride); printf("\n"); SelectObject(dc, old); DeleteObject(pen);
    /* 默认的黑笔白刷，和别的颜色的 */
    memset(b, fill, stride * 8); i = Rectangle(dc, 1, 1, 14, 7); printf("Window/dibdraw_rect_%d\tok=%d ", bpp, i); dibdraw_hex(b, stride * 8); printf("\n");
    pen = CreatePen(PS_SOLID, 1, RGB(0x64, 0x96, 0xC8)); old = SelectObject(dc, pen); br = CreateSolidBrush(RGB(0x20, 0xC0, 0x40)); SelectObject(dc, br);
    memset(b, fill, stride * 8); i = Ellipse(dc, 1, 0, 24, 8); printf("Window/dibdraw_ellipse_%d\tok=%d ", bpp, i); dibdraw_hex(b, stride * 8); printf("\n");
    memset(b, fill, stride * 8); SetROP2(dc, R2_XORPEN); i = Rectangle(dc, 1, 1, 14, 7); printf("Window/dibdraw_rect_xor_%d\tok=%d ", bpp, i); dibdraw_hex(b, stride * 8); printf("\n"); SetROP2(dc, R2_COPYPEN);
    memset(b, fill, stride * 8); i = Polyline(dc, zig, 4); printf("Window/dibdraw_polyline_%d\tok=%d ", bpp, i); dibdraw_hex(b, stride * 8); printf("\n");
    memset(b, fill, stride * 8); i = Polygon(dc, zig, 4); printf("Window/dibdraw_polygon_%d\tok=%d ", bpp, i); dibdraw_hex(b, stride * 8); printf("\n");
    SelectObject(dc, GetStockObject(WHITE_BRUSH)); DeleteObject(br); SelectObject(dc, old); DeleteObject(pen);
    /* 线上抠掉一块裁剪：外面的字节不动 */
    memset(b, fill, stride * 8); ExcludeClipRect(dc, 5, 0, 11, 8); MoveToEx(dc, 0, 2, NULL); i = LineTo(dc, 32, 2);
    printf("Window/dibdraw_clipped_%d\tok=%d ", bpp, i); dibdraw_hex(b + stride * 2, stride); printf("\n"); SelectClipRgn(dc, NULL);
    SetTextColor(dc, 0); SetBkColor(dc, RGB(255, 255, 255));
    memset(b, fill, stride * 8); i = DrawFocusRect(dc, &r); printf("Window/dibdraw_focus_%d\tok=%d ", bpp, i); dibdraw_hex(b, stride * 8); printf("\n");
    SelectObject(dc, first); DeleteObject(dib); DeleteDC(dc);
}

/* 1 位的：颜色落到哪一号。每个颜色五位：LineTo、FillRect、PatBlt 异或在 0 上、SetPixel、ExtTextOut 涂的底 */
static void dibdraw_mono(void)
{
    static const DWORD tables[][2] = {{0x000000, 0xFFFFFF}, {0xFFFFFF, 0x000000}, {0xFF0000, 0x0000FF}, {0x204060, 0x90A0B0}, {0x808080, 0x808080}};
    static const COLORREF backs[] = {0xFFFFFF, 0x000000, 0x0000FF, 0x3264C8}, colors[] = {0x000000, 0xFFFFFF, 0x0000FF, 0xFF0000, 0x00FF00, 0x808080, 0xC89664, 0x3264C8, 0x604020, 0xB0A090};
    int t, k, c; BYTE *b; HDC dc = CreateCompatibleDC(NULL);
    for (t = 0; t < 5; t++) {
        HBITMAP dib = dibdraw_make(32, -4, 1, tables[t], NULL, (void **)&b); HGDIOBJ first = SelectObject(dc, dib);
        for (k = 0; k < 4; k++) {
            SetBkColor(dc, backs[k]); printf("Window/dibdraw_mono_%d_%06lX\t", t, backs[k]);
            for (c = 0; c < 10; c++) {
                RECT r = {0, 0, 8, 1}; int got[5]; HBRUSH br = CreateSolidBrush(colors[c]); HGDIOBJ pen = SelectObject(dc, CreatePen(PS_SOLID, 1, colors[c])), old;
                b[0] = 0xFF; MoveToEx(dc, 0, 0, NULL); LineTo(dc, 8, 0); GdiFlush(); got[0] = b[0];
                FillRect(dc, &r, br); GdiFlush(); got[1] = b[0];
                old = SelectObject(dc, br); b[0] = 0; PatBlt(dc, 0, 0, 8, 1, PATINVERT); GdiFlush(); got[2] = b[0]; SelectObject(dc, old);
                b[0] = 0; SetPixel(dc, 0, 0, colors[c]); GdiFlush(); got[3] = b[0];
                SetBkColor(dc, colors[c]); ExtTextOutW(dc, 0, 0, ETO_OPAQUE, &r, L"", 0, NULL); GdiFlush(); got[4] = b[0]; SetBkColor(dc, backs[k]);
                printf("%s%d%d%d%d%d", c ? " " : "", got[0] >> 7, got[1] >> 7, got[2] >> 7, got[3] >> 7, got[4] >> 7);
                DeleteObject(SelectObject(dc, pen)); DeleteObject(br);
            }
            printf("\n");
        }
        SelectObject(dc, first); DeleteObject(dib);
    }
    DeleteDC(dc);
}

/* 字：灰的颜色表，抗锯齿的话会出现中间的灰 */
static void dibdraw_text(int bpp)
{
    static const BYTE qualities[] = {DEFAULT_QUALITY, NONANTIALIASED_QUALITY, ANTIALIASED_QUALITY, CLEARTYPE_QUALITY};
    DWORD table[256]; int i, bytes = 160 * bpp / 8 * 32; BYTE *b; HDC dc = CreateCompatibleDC(NULL); HBITMAP dib; HGDIOBJ first;
    for (i = 0; i < 1 << bpp; i++) table[i] = (DWORD)(i * 255 / ((1 << bpp) - 1)) * 0x010101;
    dib = dibdraw_make(160, -32, bpp, table, NULL, (void **)&b); first = SelectObject(dc, dib);
    printf("Window/dibdraw_text_%d\t", bpp);
    for (i = 0; i < 4; i++) {
        RECT r = {2, 2, 150, 30}; int ok; HGDIOBJ old = SelectObject(dc, CreateFontW(-24, 0, 0, 0, 400, 0, 1, 0, 0, 0, 0, qualities[i], 0, L"Arial"));
        SetTextColor(dc, RGB(0, 0, 0)); SetBkColor(dc, RGB(255, 255, 255)); SetBkMode(dc, TRANSPARENT);
        memset(b, 0xFF, bytes); ok = TextOutW(dc, 2, 2, L"Hello", 5); printf("q%d=%d:", qualities[i], ok); dibdraw_seen(b, bytes, bpp);
        SetTextColor(dc, RGB(0xFF, 0xFF, 0xFF)); SetBkColor(dc, 0); SetBkMode(dc, OPAQUE);
        memset(b, 0x55, bytes); ok = DrawTextW(dc, L"Hello", 5, &r, DT_SINGLELINE); printf(" %d:", ok > 0); dibdraw_seen(b, bytes, bpp); printf("%s", i < 3 ? " " : "\n");
        DeleteObject(SelectObject(dc, old));
    }
    SelectObject(dc, first); DeleteObject(dib); DeleteDC(dc);
}

static void dibdraw_brush(const char *id, HBRUSH br)
{
    DWORD *px; HDC dc = CreateCompatibleDC(NULL); HBITMAP dib = dibdraw_make(8, -8, 32, NULL, NULL, (void **)&px); HGDIOBJ first = SelectObject(dc, dib); RECT r = {0, 0, 8, 8}; int i, n;
    static const COLORREF names[] = {0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xC0C0C0, 0xC0DCC0, 0xA6CAF0, 0xFFFBF0, 0xA0A0A4, 0x808080, 0xFF0000,
                                     0x00FF00, 0xFFFF00, 0x0000FF, 0xFF00FF, 0x00FFFF, 0xFFFFFF};
    FillRect(dc, &r, br); GdiFlush(); printf("Window/dibdraw_%s\tok=%d ", id, br != NULL);
    for (i = 0; i < 64; i++) { for (n = 0; n < 20 && names[n] != (px[i] & 0xFFFFFF); n++) {} printf("%c%s", n < 20 ? 'a' + n : '?', i % 8 == 7 && i < 63 ? " " : ""); }
    printf("\n"); SelectObject(dc, first); DeleteObject(dib); DeleteDC(dc); if (br) DeleteObject(br);
}

/* 颜色表是系统调色板下标的打包 DIB：1 位 2 项、4 位 3 项（奇数）、8 位 256 项 */
static void dibdraw_brushes(void)
{
    static const int depths[] = {1, 4, 8}, used[] = {0, 3, 0}, counts[] = {2, 3, 256}; int k, i; char id[32];
    for (k = 0; k < 3; k++) {
        struct { BITMAPINFOHEADER h; BYTE raw[1024]; } p; WORD *w = (WORD *)p.raw; HGLOBAL g; int from = (counts[k] * 2 + 3) / 4 * 4;
        ZeroMemory(&p.h, sizeof(p.h)); memset(p.raw, 0xEE, sizeof(p.raw));
        p.h.biSize = 40; p.h.biWidth = 8; p.h.biHeight = -8; p.h.biPlanes = 1; p.h.biBitCount = (WORD)depths[k]; p.h.biClrUsed = used[k];
        for (i = 0; i < counts[k]; i++) w[i] = (WORD)(k == 0 ? i * 19 : k == 1 ? i * 7 : i % 20);
        for (i = counts[k] * 2; i < from; i++) p.raw[i] = 0x11;
        for (i = 0; i < 64; i++) p.raw[from + i] = (BYTE)(k == 0 ? 0x11 * (i / 4 + 1) : k == 1 ? (i % 3) << 4 | (i / 4 + i) % 3 : i * 7 % 20);
        snprintf(id, sizeof(id), "brush_pt_%d", depths[k]); dibdraw_brush(id, CreateDIBPatternBrushPt(&p, DIB_PAL_COLORS));
        g = GlobalAlloc(GMEM_MOVEABLE, sizeof(p)); memcpy(GlobalLock(g), &p, sizeof(p)); GlobalUnlock(g);
        snprintf(id, sizeof(id), "brush_global_%d", depths[k]); dibdraw_brush(id, CreateDIBPatternBrush(g, DIB_PAL_COLORS)); GlobalFree(g);
    }
}

static void dibdraw_masks(void)
{
    static const DWORD tables[3][2] = {{0, 0xFFFFFF}, {0xFFFFFF, 0}, {0xFF0000, 0x0000FF}}; static const char *names[] = {"01", "10", "colors", "up", "ddb", "8", "32"};
    int m, i, ok; DWORD e, *to, *from, gray[256]; HDC dc = CreateCompatibleDC(NULL), src = CreateCompatibleDC(NULL), other = CreateCompatibleDC(NULL);
    HGDIOBJ old = SelectObject(dc, dibdraw_make(16, -8, 32, NULL, NULL, (void **)&to)), old2 = SelectObject(src, dibdraw_make(16, -8, 32, NULL, NULL, (void **)&from)), old3;
    for (i = 0; i < 256; i++) gray[i] = i * 0x010101;
    for (m = 0; m < 7; m++) {
        HBITMAP mask; BYTE *b = NULL; WORD words[8]; POINT corners[3] = {{0, 0}, {8, 0}, {0, 8}};
        if (m == 4) { for (i = 0; i < 8; i++) words[i] = (WORD)(0x0FF0 >> i); mask = CreateBitmap(16, 8, 1, 1, words); }
        else { mask = dibdraw_make(16, m == 3 ? 8 : -8, m < 4 ? 1 : m == 5 ? 8 : 32, m < 3 ? tables[m] : m == 5 ? gray : tables[0], NULL, (void **)&b);
               for (i = 0; i < 8 && m < 4; i++) { b[i * 4] = (BYTE)(0xF0 >> i); b[i * 4 + 1] = (BYTE)(0x0F | i << 4); } }
        for (i = 0; i < 128; i++) { to[i] = 0x22; from[i] = 0x11; }
        SetLastError(1234); ok = MaskBlt(dc, 0, 0, 8, 6, src, 0, 0, mask, 3, 1, MAKEROP4(SRCCOPY, 0x00AA0029)); e = GetLastError(); GdiFlush();
        printf("Window/dibdraw_mask_%s\tok=%d err=%lu ", names[m], ok, e); for (i = 0; i < 128; i++) if (i % 16 < 8) printf("%s%lX", i % 16 == 0 && i ? " " : "", to[i] >> 4);
        for (i = 0; i < 128; i++) to[i] = 0x22;
        SetLastError(1234); ok = PlgBlt(dc, corners, src, 0, 0, 8, 8, mask, 2, 0); e = GetLastError(); GdiFlush();
        printf(" plg=%d err=%lu ", ok, e); for (i = 0; i < 128; i++) if (i % 16 < 8) printf("%s%lX", i % 16 == 0 && i ? " " : "", to[i] >> 4);
        /* 掩码正选在别的 DC 里 */
        old3 = SelectObject(other, mask); SetLastError(1234); ok = MaskBlt(dc, 0, 0, 8, 6, src, 0, 0, mask, 3, 1, MAKEROP4(SRCCOPY, 0x00AA0029)); printf(" selected=%d err=%lu", ok, GetLastError());
        ok = MaskBlt(dc, 0, 0, 8, 8, src, 0, 0, mask, 9, 1, MAKEROP4(SRCCOPY, 0x00AA0029)); printf(" beyond=%d err=%lu\n", ok, GetLastError());
        SelectObject(other, old3); DeleteObject(mask);
    }
    DeleteObject(SelectObject(dc, old)); DeleteObject(SelectObject(src, old2)); DeleteDC(dc); DeleteDC(src); DeleteDC(other);
}

/* GetBitmapBits、SetBitmapBits：DIB section 是原样的字节还是换过颜色的，一行对齐到几个字节，从下往上的，只写一部分 */
static void dibdraw_bits(void)
{
    static const DWORD tables[3][2] = {{0, 0xFFFFFF}, {0xFFFFFF, 0}, {0xFF0000, 0x0000FF}}, m565[3] = {0xF800, 0x07E0, 0x001F}, swapped[3] = {0xFF, 0xFF00, 0xFF0000};
    static const struct { const char *name; int w, h, bpp, table, part; } cases[] = {
        {"1", 18, -2, 1, 0, 5}, {"1_white_first", 18, -2, 1, 1, 5}, {"1_colors", 18, -2, 1, 2, 5}, {"1_up", 18, 2, 1, 1, 5}, {"4", 6, -2, 4, -1, 7}, {"4_up", 7, 3, 4, -1, 6}, {"8", 6, -2, 8, -1, 7},
        {"8_up", 5, 2, 8, -1, 8}, {"555", 3, -2, 16, -1, 7}, {"565", 3, -2, 16, -2, 7}, {"24", 5, -2, 24, -1, 18}, {"24_up", 5, 2, 24, -1, 18}, {"32", 2, -2, 32, -1, 6}, {"32_swapped", 2, -2, 32, -3, 6}};
    int k, i, n; DWORD gray[256]; BYTE *b, got[64], give[64]; for (i = 0; i < 256; i++) gray[i] = (DWORD)i * 0x010101;
    for (k = 0; k < (int)(sizeof(cases) / sizeof(cases[0])); k++) {
        int bytes = (cases[k].w * cases[k].bpp + 31) / 32 * 4 * abs(cases[k].h);
        HBITMAP dib = dibdraw_make(cases[k].w, cases[k].h, cases[k].bpp, cases[k].table >= 0 ? tables[cases[k].table] : cases[k].bpp <= 8 ? gray : NULL, cases[k].table == -2 ? m565 : cases[k].table == -3 ? swapped : NULL, (void **)&b);
        for (i = 0; i < bytes; i++) b[i] = (BYTE)(i * 37 + 0xA5);
        memset(got, 0xEE, sizeof(got)); n = GetBitmapBits(dib, sizeof(got), got); printf("Window/dibdraw_bits_%s\tall=%ld got=%d ", cases[k].name, GetBitmapBits(dib, 0, NULL), n); dibdraw_hex(got, n + 1);
        for (i = 0; i < 64; i++) give[i] = (BYTE)(0xF0 - i * 3);
        n = SetBitmapBits(dib, cases[k].part, give); printf(" part=%d ", n); dibdraw_hex(b, bytes);
        n = SetBitmapBits(dib, sizeof(give), give); printf(" set=%d ", n); dibdraw_hex(b, bytes); printf("\n"); DeleteObject(dib);
    }
}

static void dibdraw_triangles(void)
{
    int n, i, painted; DWORD *px, t; HDC dc = CreateCompatibleDC(NULL); HBITMAP dib = dibdraw_make(100, -50, 32, NULL, NULL, (void **)&px); HGDIOBJ first = SelectObject(dc, dib);
    for (n = 1000; n <= 10000000; n *= 10) {
        TRIVERTEX v[3] = {{-n, -n, 0xFF00, 0, 0, 0}, {n, -n, 0, 0xFF00, 0, 0}, {0, n, 0, 0, 0xFF00, 0}}; GRADIENT_TRIANGLE mesh = {0, 1, 2}; int ok;
        memset(px, 0, 100 * 50 * 4); t = GetTickCount(); ok = GdiGradientFill(dc, v, 3, &mesh, 1, GRADIENT_FILL_TRIANGLE); GdiFlush(); t = GetTickCount() - t;
        for (i = painted = 0; i < 5000; i++) painted += px[i] != 0;
        printf("Window/dibdraw_triangle_%d\tok=%d painted=%d %06lX %06lX %06lX quick=%d\n", n, ok, painted, px[0] & 0xFFFFFF, px[2550] & 0xFFFFFF, px[4999] & 0xFFFFFF, t < 1000);
    }
    SelectObject(dc, first); DeleteObject(dib); DeleteDC(dc);
}

static volatile LONG dibdraw_stop;
static DWORD WINAPI dibdraw_painter(void *p)
{
    RECT r = {0, 0, 8, 200}; int n = 0; HGDIOBJ old = SelectObject(p, GetStockObject(WHITE_PEN));
    while (!dibdraw_stop) { FillRect(p, &r, GetStockObject(n & 1 ? WHITE_BRUSH : BLACK_BRUSH)); MoveToEx(p, 3, 0, NULL); LineTo(p, 3, 200); GdiFlush(); n++; }
    SelectObject(p, old); return n;
}

/* 一条线程画每行左边 8 点，这条直接写每行的右半边：写的不能丢 */
static void dibdraw_race(int bpp)
{
    DWORD gray[256]; int i, y, k, lost = 0, stride = 640 * bpp / 8; BYTE *b; HDC dc = CreateCompatibleDC(NULL); HBITMAP dib; HGDIOBJ first; HANDLE t;
    for (i = 0; i < 256; i++) gray[i] = (DWORD)(i * 255 / (bpp < 8 ? 15 : 255) & 255) * 0x010101;
    dib = dibdraw_make(640, -200, bpp, bpp <= 8 ? gray : NULL, NULL, (void **)&b); first = SelectObject(dc, dib);
    dibdraw_stop = 0; t = CreateThread(NULL, 0, dibdraw_painter, dc, 0, NULL); Sleep(50);
    for (k = 1; k <= 400; k++) {
        volatile int z;
        for (y = 0; y < 200; y++) memset(b + y * stride + stride / 2, k & 0xFF, 16);
        for (z = 0; z < 20000; z++) {}
        for (y = 0; y < 200; y++) lost += b[y * stride + stride / 2] != (BYTE)k;
    }
    dibdraw_stop = 1; WaitForSingleObject(t, INFINITE); CloseHandle(t);
    printf("Window/dibdraw_race_%d\tlost=%d\n", bpp, lost); SelectObject(dc, first); DeleteObject(dib); DeleteDC(dc);
}

static DWORD dibdraw_sum(const BYTE *b, int n)
{
    DWORD s = 2166136261u; int i; GdiFlush(); for (i = 0; i < n; i++) s = (s ^ b[i]) * 16777619u; return s;
}

/* 圆的裁剪里画：32 位、8 位的 DIB section，屏幕那样的位图。颜色都是灰的，8 位的表里都有；真 Windows 把 32 位的图换成
 * 号码时每种颜色只看高 5 位（灰 0 到 7 都落第 4 号），所以图案里的灰都是 8 的倍数加 4 */
static void dibdraw_round(void)
{
    static const BYTE dots[] = {20, 204, 92, 252, 4, 12, 132, 68, 180};
    static const char *names[] = {"32", "8", "ddb"}; int k, i, step; DWORD gray[256]; HDC screen = GetDC(NULL); for (i = 0; i < 256; i++) gray[i] = (DWORD)i * 0x010101;
    for (k = 0; k < 3; k++) {
        BYTE *b, *copy = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, 100 * 80 * 4); HDC dc = CreateCompatibleDC(NULL), tile = CreateCompatibleDC(NULL); HRGN round = CreateEllipticRgn(5, 3, 91, 77), piece = CreateRoundRectRgn(20, 10, 60, 40, 9, 7), hole = CreateRectRgn(30, 20, 55, 50);
        HBITMAP dib = k == 2 ? CreateCompatibleBitmap(screen, 100, 80) : dibdraw_make(100, -80, k ? 8 : 32, k ? gray : NULL, NULL, (void **)&b), small = CreateCompatibleBitmap(screen, 3, 3);
        HGDIOBJ first = SelectObject(dc, dib), old = SelectObject(tile, small), brush, pen; HBRUSH pattern, hatch, solid = CreateSolidBrush(RGB(0x66, 0x66, 0x66)); int size = k == 1 ? 8000 : 32000;
        for (i = 0; i < 9; i++) SetPixel(tile, i % 3, i / 3, dots[i] * 0x010101);
        SelectObject(tile, old); pattern = CreatePatternBrush(small); hatch = CreateHatchBrush(HS_DIAGCROSS, RGB(0xC8, 0xC8, 0xC8));
        CombineRgn(round, round, hole, RGN_DIFF); SelectClipRgn(dc, round); SetBrushOrgEx(dc, 7, 5, NULL); SetBkMode(dc, TRANSPARENT);
        brush = SelectObject(dc, solid); pen = SelectObject(dc, GetStockObject(NULL_PEN));
        printf("Window/dibdraw_round_%s\t", names[k]);
        for (step = 0; step < 10; step++) {
            RECT r = {2, 1, 97, 78}; POINT star[5] = {{50, 2}, {75, 76}, {4, 30}, {96, 28}, {20, 74}};
            if (step == 2) SetROP2(dc, R2_XORPEN); else SetROP2(dc, R2_COPYPEN);
            switch (step) {
            case 0: Ellipse(dc, 0, 0, 100, 80); break;
            case 1: SelectObject(dc, pattern); FillRect(dc, &r, pattern); break;
            case 2: SelectObject(dc, hatch); RoundRect(dc, 3, 3, 95, 70, 20, 16); break;
            case 3: FillRgn(dc, piece, pattern); break;
            case 4: InvertRgn(dc, piece); break;
            case 5: SelectObject(dc, pattern); Polygon(dc, star, 5); break;
            case 6: SelectObject(dc, solid); PatBlt(dc, 10, 5, 80, 60, PATINVERT); break;
            case 7: SelectObject(dc, GetStockObject(BLACK_PEN)); Polyline(dc, star, 5); break;
            case 8: FrameRgn(dc, piece, solid, 3, 2); break;
            default: SelectObject(dc, pattern); ExtFloodFill(dc, 50, 60, GetPixel(dc, 50, 60), FLOODFILLSURFACE); break;
            }
            if (k == 2) GetBitmapBits(dib, 32000, copy);
            printf("%s%d:%08lX", step ? " " : "", step, dibdraw_sum(k == 2 ? copy : b, size));
        }
        printf("\n"); SelectObject(dc, brush); SelectObject(dc, pen); SelectObject(dc, first); DeleteObject(dib); DeleteObject(small); DeleteObject(pattern); DeleteObject(hatch); DeleteObject(solid);
        DeleteObject(round); DeleteObject(piece); DeleteObject(hole); DeleteDC(dc); DeleteDC(tile); HeapFree(GetProcessHeap(), 0, copy);
    }
    ReleaseDC(NULL, screen);
}

/* 图案画刷的原点挪过，裁剪是挖了两个洞的矩形：3×3 的图案每一格是几号，照抄下来。原点左边、上边的地方怎么取余，一块块裁剪各自从哪儿起 */
static void dibdraw_tiles(void)
{
    static const POINT origins[] = {{0, 0}, {7, 5}, {8, 4}, {-2, -1}, {30, 20}}; static const char *names[] = {"free", "clip", "region", "shape", "patblt"};
    DWORD *px, *small; RECT r = {1, 1, 23, 11}; int i, k, way; HDC dc = CreateCompatibleDC(NULL); HBITMAP dib = dibdraw_make(24, -12, 32, NULL, NULL, (void **)&px), tile = dibdraw_make(3, -3, 32, NULL, NULL, (void **)&small);
    HGDIOBJ first = SelectObject(dc, dib), pen = SelectObject(dc, GetStockObject(NULL_PEN)); HBRUSH br; HRGN holes = CreateRectRgn(1, 1, 23, 11), hole = CreateRectRgn(4, 3, 9, 8);
    for (i = 0; i < 9; i++) small[i] = i + 1;
    br = CreatePatternBrush(tile); CombineRgn(holes, holes, hole, RGN_DIFF); SetRectRgn(hole, 12, 5, 15, 7); CombineRgn(holes, holes, hole, RGN_DIFF);
    for (k = 0; k < 5; k++) {
        SetBrushOrgEx(dc, origins[k].x, origins[k].y, NULL);
        for (way = 0; way < 5; way++) {
            memset(px, 0xFF, 24 * 12 * 4); SelectClipRgn(dc, way == 0 || way == 2 ? NULL : holes);
            if (way < 2) FillRect(dc, &r, br);
            else if (way == 2) FillRgn(dc, holes, br);
            else {
                HGDIOBJ old = SelectObject(dc, br);
                if (way == 3) Rectangle(dc, 1, 1, 24, 12); else { IntersectClipRect(dc, 2, 2, 22, 10); PatBlt(dc, 0, 0, 24, 12, PATCOPY); }
                SelectObject(dc, old);
            }
            GdiFlush(); printf("Window/dibdraw_tile_%d_%s\t", k, names[way]);
            for (i = 24; i < 24 * 11; i++) { DWORD p = px[i] & 0xFFFFFF; printf("%s%c", i > 24 && i % 24 == 0 ? " " : "", p >= 1 && p <= 9 ? '0' + (int)p : p == 0xFFFFFF ? '.' : '?'); }
            printf("\n");
        }
    }
    SelectClipRgn(dc, NULL); SelectObject(dc, first); SelectObject(dc, pen); DeleteObject(br); DeleteObject(dib); DeleteObject(tile); DeleteObject(holes); DeleteObject(hole); DeleteDC(dc);
}

static void probe_dibdraw(void)
{
    static const int depths[] = {8, 4, 1}; int i;
    for (i = 0; i < 3; i++) dibdraw_lines(depths[i]);
    dibdraw_mono();
    for (i = 0; i < 3; i++) dibdraw_text(depths[i]);
    dibdraw_brushes(); dibdraw_masks(); dibdraw_bits(); dibdraw_triangles();
    dibdraw_race(8); dibdraw_race(4); dibdraw_race(32);
    dibdraw_tiles(); dibdraw_round();
}
