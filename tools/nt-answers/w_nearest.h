/* SPDX-License-Identifier: MIT
 * 最接近的颜色（里程碑 M5：Everything 画结果列表前拿它挑背景、字的颜色，底座没做答 0，列表黑底黑字；文档「GetNearestColor」
 * 「PALETTEINDEX」「PALETTERGB」「COLORREF」）。几种 DC 各问同一组颜色：白、一个随便的颜色、PALETTEINDEX(5)、PALETTERGB、CLR_INVALID。
 * DC：屏幕的（GetDC(NULL)）、内存 DC 不选位图（默认 1x1 单色）、选 32 位 DIB section、选 8 位 DIB section（颜色表只有 4 个颜色）、
 * 选 1 位 DIB section（黑、白）；再问不是 DC 的句柄。答案按 16 进制打，错误码先设成 0xdead 再看。
 * window.c 在 main 前包含这个文件，probe_hook() 以后调 probe_nearest()。 */
static void nr_ask(const char *name, HDC dc)
{
    static const COLORREF colors[] = {RGB(255, 255, 255), RGB(0x12, 0x34, 0x56), PALETTEINDEX(5), PALETTERGB(0x80, 0x81, 0x7f),
                                      RGB(0xf0, 0xf0, 0xf0), CLR_INVALID};
    int i;
    DWORD e;
    printf("Window/nearest_%s\t", name);
    for (i = 0; i < (int)(sizeof colors / sizeof colors[0]); i++) {
        COLORREF got;
        SetLastError(0xdead);
        got = GetNearestColor(dc, colors[i]);
        e = GetLastError();
        printf(i ? " %lx" : "%lx", (unsigned long)got);
        if (e != 0xdead) printf("(e%lu)", e);
    }
    printf("\n");
}

static HBITMAP nr_dib(HDC dc, int bits)
{
    struct { BITMAPINFOHEADER h; RGBQUAD table[4]; } info;
    void *pixels;
    memset(&info, 0, sizeof info);
    info.h.biSize = sizeof info.h;
    info.h.biWidth = 4;
    info.h.biHeight = 4;
    info.h.biPlanes = 1;
    info.h.biBitCount = (WORD)bits;
    info.h.biCompression = BI_RGB;
    if (bits <= 8) {
        info.h.biClrUsed = bits == 1 ? 2 : 4;
        /* 黑、白，8 位的再加深红、浅灰 */
        info.table[1].rgbRed = info.table[1].rgbGreen = info.table[1].rgbBlue = 0xff;
        info.table[2].rgbRed = 0x80;
        info.table[3].rgbRed = info.table[3].rgbGreen = info.table[3].rgbBlue = 0xc0;
    }
    return CreateDIBSection(dc, (BITMAPINFO *)&info, DIB_RGB_COLORS, &pixels, NULL, 0);
}

static void probe_nearest(void)
{
    HDC screen = GetDC(NULL), mem = CreateCompatibleDC(screen);
    int bits[3] = {32, 8, 1};
    const char *names[3] = {"dib32", "dib8", "dib1"};
    int i;
    nr_ask("screen", screen);
    nr_ask("memory", mem);
    for (i = 0; i < 3; i++) {
        HBITMAP b = nr_dib(screen, bits[i]), old;
        if (!b) {
            printf("Window/nearest_%s\tno_bitmap\n", names[i]);
            continue;
        }
        old = (HBITMAP)SelectObject(mem, b);
        nr_ask(names[i], mem);
        SelectObject(mem, old);
        DeleteObject(b);
    }
    nr_ask("not_dc", (HDC)(INT_PTR)0x1234);
    DeleteDC(mem);
    ReleaseDC(NULL, screen);
}
