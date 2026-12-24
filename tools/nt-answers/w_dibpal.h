/* SPDX-License-Identifier: MIT
 * 带颜色表的 DIB section（1、4、8 位；文档「CreateDIBSection」「BITMAPINFO」「RGBQUAD」「GetDIBColorTable」「SetDIBColorTable」「GetDIBits」
 * 「DIBSECTION」「SetPixel」「GetNearestColor」「BitBlt」「Ternary Raster Operations」）：建出来的样子、画上去的颜色落到哪一号、
 * 反色是反号码还是反颜色、换颜色表以后同样的号码变什么颜色、和 32 位的位图互相拷、GetDIBits 要 1、4、8 位时颜色表填什么。
 * window.c 在 main 前包含这个文件，probe_drives() 以后调 probe_dibpal()。 */

typedef struct { BITMAPINFOHEADER h; RGBQUAD c[256]; } DIBPAL_INFO;

static void dibpal_info(DIBPAL_INFO *b, int w, int h, int bpp, int used)
{
    static const DWORD few[] = {0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x808080, 0xFFFF00, 0x123456, 0xC0C0C0, 0x800000, 0x008000, 0x000080,
                                0x808000, 0x800080, 0x008080, 0xFF00FF};
    int i; ZeroMemory(b, sizeof(*b));
    b->h.biSize = sizeof(b->h); b->h.biWidth = w; b->h.biHeight = h; b->h.biPlanes = 1; b->h.biBitCount = (WORD)bpp; b->h.biClrUsed = used;
    for (i = 0; i < 256; i++) *(DWORD *)&b->c[i] = i < 16 ? few[i] : (DWORD)(i * 0x010101);
}

static void dibpal_bytes(const char *id, const void *bits, int n)
{
    int i; const BYTE *p = bits; GdiFlush();
    printf("Window/dibpal_%s\t", id);
    for (i = 0; i < n; i++) printf("%02X%s", p[i], i % 4 == 3 && i + 1 < n ? " " : "");
    printf("\n");
}

static DWORD dibpal_sum(const RGBQUAD *c, int n)
{
    DWORD s = 0; int i; for (i = 0; i < n; i++) s = s * 31 + *(const DWORD *)&c[i]; return s;
}

static void probe_dibpal(void)
{
    static const int depths[] = {1, 4, 8};
    static const COLORREF marks[] = {RGB(255, 0, 0), RGB(250, 10, 5), RGB(0, 0, 0), RGB(255, 255, 255), RGB(18, 52, 86), RGB(100, 100, 100), RGB(1, 2, 3), RGB(0, 200, 0),
                                     RGB(192, 192, 192), RGB(127, 127, 127), RGB(128, 128, 128), RGB(255, 0, 255), RGB(17, 17, 17), RGB(60, 60, 60), RGB(200, 100, 50), RGB(0, 0, 255)};
    DIBPAL_INFO b, q; int d, i, n; char id[64]; BYTE *bits, *more; HDC dc = CreateCompatibleDC(NULL), other = CreateCompatibleDC(NULL), screen = GetDC(NULL);
    HBITMAP dib, wide, old, old2; DIBSECTION ds; RGBQUAD table[256]; DWORD *px; BITMAPINFO bi; DWORD e; WORD *indices;

    for (d = 0; d < 3; d++) {
        int bpp = depths[d];
        dibpal_info(&b, 16, -4, bpp, 0);
        SetLastError(0); bits = NULL; dib = CreateDIBSection(dc, (BITMAPINFO *)&b, DIB_RGB_COLORS, (void **)&bits, NULL, 0); e = GetLastError();
        ZeroMemory(&ds, sizeof(ds)); n = GetObjectW(dib, sizeof(ds), &ds);
        printf("Window/dibpal_make_%d\tok=%d err=%lu got=%d bm=%ldx%ld stride=%ld bpp=%u bits=%d used=%lu important=%lu size=%lu comp=%lu\n", bpp, dib != NULL, e, n,
               ds.dsBm.bmWidth, ds.dsBm.bmHeight, ds.dsBm.bmWidthBytes, ds.dsBm.bmBitsPixel, ds.dsBm.bmBits == bits, ds.dsBmih.biClrUsed, ds.dsBmih.biClrImportant,
               ds.dsBmih.biSizeImage, ds.dsBmih.biCompression);
        if (!dib) continue;
        old = SelectObject(dc, dib);
        n = GetDIBColorTable(dc, 0, 256, table);
        printf("Window/dibpal_table_%d\tn=%d first=%06lX last=%06lX\n", bpp, n, *(DWORD *)&table[0], n ? *(DWORD *)&table[n - 1] : 0);
        /* 画的颜色落到几号 */
        printf("Window/dibpal_pixels_%d\t", bpp);
        for (i = 0; i < 16; i++) { COLORREF got = SetPixel(dc, i, 0, marks[i]); printf("%06lX/%06lX ", got, GetPixel(dc, i, 0)); }
        printf("nearest=%06lX\n", GetNearestColor(dc, RGB(250, 10, 5)));
        snprintf(id, sizeof(id), "pixel_bits_%d", bpp); dibpal_bytes(id, bits, 16);
        /* 刷子、反色、异或 */
        { RECT r = {0, 1, 16, 2}; HBRUSH br = CreateSolidBrush(RGB(18, 52, 86)); FillRect(dc, &r, br); DeleteObject(br); }
        PatBlt(dc, 0, 1, 5, 1, DSTINVERT); PatBlt(dc, 8, 1, 3, 1, WHITENESS); PatBlt(dc, 12, 1, 3, 1, BLACKNESS);
        snprintf(id, sizeof(id), "fill_bits_%d", bpp); dibpal_bytes(id, bits + ds.dsBm.bmWidthBytes, ds.dsBm.bmWidthBytes);
        { RECT r = {0, 2, 16, 3}; HBRUSH br = CreateSolidBrush(RGB(100, 90, 80)); FillRect(dc, &r, br); DeleteObject(br); }
        snprintf(id, sizeof(id), "dither_bits_%d", bpp); dibpal_bytes(id, bits + 2 * ds.dsBm.bmWidthBytes, ds.dsBm.bmWidthBytes);
        /* 换颜色表：号码不动，颜色跟着变 */
        ZeroMemory(bits, 4 * ds.dsBm.bmWidthBytes); for (i = 0; i < ds.dsBm.bmWidthBytes; i++) bits[i] = (BYTE)(0x1B + i * 0x27);
        { RGBQUAD two[2] = {{1, 2, 3, 0}, {7, 8, 9, 0}}; COLORREF before = GetPixel(dc, 0, 0), before3 = GetPixel(dc, 3, 0);
          n = SetDIBColorTable(dc, 0, 2, two); printf("Window/dibpal_set_%d\tn=%d %06lX>%06lX %06lX>%06lX", bpp, n, before, GetPixel(dc, 0, 0), before3, GetPixel(dc, 3, 0));
          n = SetDIBColorTable(dc, 300, 2, two); printf(" beyond=%d", n); n = GetDIBColorTable(dc, 1, 3, table); printf(" part=%d %06lX\n", n, *(DWORD *)&table[0]); }
        /* 拷到 32 位、从 32 位拷来 */
        ZeroMemory(&bi, sizeof(bi)); bi.bmiHeader.biSize = 40; bi.bmiHeader.biWidth = 16; bi.bmiHeader.biHeight = -4; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32;
        wide = CreateDIBSection(NULL, &bi, 0, (void **)&px, NULL, 0); old2 = SelectObject(other, wide);
        SetTextColor(other, RGB(10, 20, 30)); SetBkColor(other, RGB(40, 50, 60)); SetTextColor(dc, RGB(11, 21, 31)); SetBkColor(dc, RGB(41, 51, 61));
        n = BitBlt(other, 0, 0, 16, 1, dc, 0, 0, SRCCOPY); GdiFlush();
        printf("Window/dibpal_to_wide_%d\tok=%d", bpp, n); for (i = 0; i < 16; i++) printf(" %06lX", px[i] & 0xffffff); printf("\n");
        for (i = 0; i < 16; i++) px[16 + i] = (DWORD)(GetRValue(marks[i]) << 16 | GetGValue(marks[i]) << 8 | GetBValue(marks[i]));
        px[16 + 3] = 0x293340 - 3; px[16 + 4] = 0x29333D; /* 目标 DC 的底色 */
        n = BitBlt(dc, 0, 3, 16, 1, other, 0, 1, SRCCOPY);
        snprintf(id, sizeof(id), "from_wide_%d", bpp); dibpal_bytes(id, bits + 3 * ds.dsBm.bmWidthBytes, ds.dsBm.bmWidthBytes);
        n = BitBlt(dc, 0, 3, 16, 1, other, 0, 1, SRCINVERT);
        snprintf(id, sizeof(id), "xor_wide_%d", bpp); dibpal_bytes(id, bits + 3 * ds.dsBm.bmWidthBytes, ds.dsBm.bmWidthBytes);
        n = StretchBlt(other, 0, 2, 32, 1, dc, 0, 0, 16, 1, SRCCOPY); GdiFlush();
        printf("Window/dibpal_stretch_%d\tok=%d", bpp, n); for (i = 0; i < 8; i++) printf(" %06lX", px[32 + i] & 0xffffff); printf("\n");
        /* 同样位数、别的颜色表的拷过来：照颜色还是照号码 */
        { DIBPAL_INFO b2; HBITMAP dib2; HDC dc2 = CreateCompatibleDC(NULL); HGDIOBJ o; dibpal_info(&b2, 16, -1, bpp, 0);
          for (i = 0; i < 1 << bpp; i++) b2.c[i] = b.c[(1 << bpp) - 1 - i];
          dib2 = CreateDIBSection(NULL, (BITMAPINFO *)&b2, 0, (void **)&more, NULL, 0); o = SelectObject(dc2, dib2);
          for (i = 0; i < ds.dsBm.bmWidthBytes; i++) more[i] = (BYTE)(0x1B + i * 0x27);
          SetDIBColorTable(dc, 0, 2, b.c);
          BitBlt(dc, 0, 3, 16, 1, dc2, 0, 0, SRCCOPY); snprintf(id, sizeof(id), "other_table_%d", bpp); dibpal_bytes(id, bits + 3 * ds.dsBm.bmWidthBytes, ds.dsBm.bmWidthBytes);
          SelectObject(dc2, o); DeleteObject(dib2); DeleteDC(dc2); }
        /* 读回来：自己的位数、别的位数，颜色表填什么 */
        for (i = 0; i < ds.dsBm.bmWidthBytes; i++) bits[i] = (BYTE)(0x1B + i * 0x27);
        SelectObject(dc, old);
        ZeroMemory(&q, sizeof(q)); q.h.biSize = 40; n = GetDIBits(dc, dib, 0, 0, NULL, (BITMAPINFO *)&q, 0);
        printf("Window/dibpal_query_%d\tn=%d bpp=%u comp=%lu used=%lu important=%lu size=%lu h=%ld first=%06lX\n", bpp, n, q.h.biBitCount, q.h.biCompression, q.h.biClrUsed,
               q.h.biClrImportant, q.h.biSizeImage, q.h.biHeight, *(DWORD *)&q.c[1]);
        for (i = 0; i < 3; i++) {
            BYTE out[128]; memset(out, 0xEE, sizeof(out)); ZeroMemory(&q, sizeof(q)); q.h.biSize = 40; q.h.biWidth = 16; q.h.biHeight = -4; q.h.biPlanes = 1; q.h.biBitCount = (WORD)depths[i];
            n = GetDIBits(dc, dib, 0, 1, out, (BITMAPINFO *)&q, 0);
            printf("Window/dibpal_read_%d_as_%d\tn=%d used=%lu size=%lu c0=%06lX c1=%06lX c2=%06lX clast=%06lX sum=%08lX", bpp, depths[i], n, q.h.biClrUsed, q.h.biSizeImage, *(DWORD *)&q.c[0],
                   *(DWORD *)&q.c[1], *(DWORD *)&q.c[2], *(DWORD *)&q.c[(1 << depths[i]) - 1], dibpal_sum(q.c, 1 << depths[i]));
            printf(" bits="); for (n = 0; n < 16 * depths[i] / 8; n++) printf("%02X", out[n]);
            printf("\n");
        }
        SelectObject(other, old2); DeleteObject(wide); DeleteObject(dib);
    }
    /* 32 位的位图读成 1、4、8 位：颜色表是系统给的 */
    ZeroMemory(&bi, sizeof(bi)); bi.bmiHeader.biSize = 40; bi.bmiHeader.biWidth = 16; bi.bmiHeader.biHeight = -4; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32;
    wide = CreateDIBSection(NULL, &bi, 0, (void **)&px, NULL, 0);
    for (i = 0; i < 16; i++) px[i] = (DWORD)(GetRValue(marks[i]) << 16 | GetGValue(marks[i]) << 8 | GetBValue(marks[i]));
    for (d = 0; d < 2; d++) {
        HBITMAP from = wide;
        if (d) { from = CreateCompatibleBitmap(screen, 16, 4); SetDIBits(screen, from, 0, 4, px, &bi, 0); }
        for (i = 0; i < 3; i++) {
            BYTE out[128]; int k; memset(out, 0xEE, sizeof(out)); ZeroMemory(&q, sizeof(q)); q.h.biSize = 40; q.h.biWidth = 16; q.h.biHeight = -4; q.h.biPlanes = 1; q.h.biBitCount = (WORD)depths[i];
            n = GetDIBits(dc, from, 0, 1, out, (BITMAPINFO *)&q, 0);
            printf("Window/dibpal_read_%s_as_%d\tn=%d used=%lu size=%lu sum=%08lX bits=", d ? "ddb" : "wide", depths[i], n, q.h.biClrUsed, q.h.biSizeImage, dibpal_sum(q.c, 1 << depths[i]));
            for (k = 0; k < 16 * depths[i] / 8; k++) printf("%02X", out[k]);
            printf(" table="); for (k = 0; k < 1 << depths[i]; k++) printf("%06lX%s", *(DWORD *)&q.c[k], k + 1 < 1 << depths[i] ? "," : "");
            printf("\n");
        }
        if (d) DeleteObject(from);
    }
    DeleteObject(wide);
    /* biClrUsed 给少了、颜色号码（DIB_PAL_COLORS）、16 位以上带颜色表的 */
    dibpal_info(&b, 8, -1, 8, 3); dib = CreateDIBSection(dc, (BITMAPINFO *)&b, 0, (void **)&bits, NULL, 0); ZeroMemory(&ds, sizeof(ds)); GetObjectW(dib, sizeof(ds), &ds);
    old = SelectObject(dc, dib); memset(table, 0xEE, sizeof(table)); n = GetDIBColorTable(dc, 0, 256, table);
    printf("Window/dibpal_used\tok=%d used=%lu n=%d c2=%06lX c3=%06lX c255=%06lX", dib != NULL, ds.dsBmih.biClrUsed, n, *(DWORD *)&table[2], *(DWORD *)&table[3], *(DWORD *)&table[255]);
    SetPixel(dc, 0, 0, RGB(0, 0, 255)); SetPixel(dc, 1, 0, RGB(130, 130, 130)); SetPixel(dc, 2, 0, RGB(3, 3, 3)); GdiFlush(); printf(" bits=%02X%02X%02X\n", bits[0], bits[1], bits[2]);
    SelectObject(dc, old); DeleteObject(dib);
    dibpal_info(&b, 8, -1, 8, 0); indices = (WORD *)b.c; for (i = 0; i < 256; i++) indices[i] = (WORD)i;
    bits = NULL; dib = CreateDIBSection(dc, (BITMAPINFO *)&b, DIB_PAL_COLORS, (void **)&bits, NULL, 0); old = SelectObject(dc, dib); memset(table, 0xEE, sizeof(table)); n = GetDIBColorTable(dc, 0, 256, table);
    printf("Window/dibpal_pal\tok=%d n=%d c0=%06lX c1=%06lX c7=%06lX c8=%06lX c15=%06lX c19=%06lX c20=%06lX c255=%06lX\n", dib != NULL, n, *(DWORD *)&table[0], *(DWORD *)&table[1], *(DWORD *)&table[7],
           *(DWORD *)&table[8], *(DWORD *)&table[15], *(DWORD *)&table[19], *(DWORD *)&table[20], *(DWORD *)&table[255]);
    SelectObject(dc, old); if (dib) DeleteObject(dib);
    dibpal_info(&b, 8, -1, 24, 0); dib = CreateDIBSection(dc, (BITMAPINFO *)&b, 0, (void **)&bits, NULL, 0); old = SelectObject(dc, dib);
    n = GetDIBColorTable(dc, 0, 256, table); printf("Window/dibpal_24\tn=%d set=%d\n", n, SetDIBColorTable(dc, 0, 2, table)); SelectObject(dc, old); DeleteObject(dib);
    n = GetDIBColorTable(screen, 0, 256, table); printf("Window/dibpal_screen\tn=%d\n", n);
    /* 1 位 DIB 当掩码：和单色位图拷的不一样吗（文字颜色、底色管不管） */
    { HBITMAP mono = CreateBitmap(16, 1, 1, 1, NULL); BYTE words[2] = {0xA5, 0x3C}, got[2] = {0}; old = SelectObject(dc, mono); SetBitmapBits(mono, 2, words);
      dibpal_info(&b, 16, -1, 1, 0); dib = CreateDIBSection(dc, (BITMAPINFO *)&b, 0, (void **)&bits, NULL, 0); old2 = SelectObject(other, dib);
      SetTextColor(other, RGB(255, 0, 0)); SetBkColor(other, RGB(0, 0, 255)); BitBlt(other, 0, 0, 16, 1, dc, 0, 0, SRCCOPY); dibpal_bytes("mono_to_dib1", bits, 2);
      SetTextColor(other, RGB(0, 0, 0)); SetBkColor(other, RGB(255, 255, 255)); BitBlt(other, 0, 0, 16, 1, dc, 0, 0, SRCCOPY); dibpal_bytes("mono_to_dib1_plain", bits, 2);
      bits[0] = 0x5A; bits[1] = 0xF0; SetTextColor(dc, RGB(255, 0, 0)); SetBkColor(dc, RGB(0, 0, 255)); SetBkColor(other, RGB(0, 0, 0)); BitBlt(dc, 0, 0, 16, 1, other, 0, 0, SRCCOPY);
      GetBitmapBits(mono, 2, got); dibpal_bytes("dib1_to_mono", got, 2);
      SelectObject(other, old2); SelectObject(dc, old); DeleteObject(dib); DeleteObject(mono); }
    ReleaseDC(NULL, screen); DeleteDC(dc); DeleteDC(other);
}
