// SPDX-License-Identifier: MIT
/* 接 paletteuse 的 PalUse/read_0_2_4、read_0_2_1。微软 GetDIBits、GetNearestPaletteIndex。
 * 32 位真彩读成 DIB_PAL_COLORS，选的调色板比目标表大，从几项开始改变？
 * 比较整表的最近项和实际 8、4、1 位的号码。只用内存 DC。库 -lgdi32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { WIDTH = 32 };
typedef struct { BITMAPINFOHEADER h; WORD table[256]; } Info;

static void header(Info *b, WORD bits)
{
    memset(b, 0, sizeof(*b));
    b->h.biSize = sizeof(b->h);
    b->h.biWidth = WIDTH;
    b->h.biHeight = -1;
    b->h.biPlanes = 1;
    b->h.biBitCount = bits;
}

static void read_row(HDC dc, HBITMAP image, WORD bits)
{
    BYTE bytes[WIDTH + 8];
    unsigned i, size = WIDTH * bits / 8, outside = 0;
    Info b;
    header(&b, bits);
    memset(bytes, 0xcc, sizeof bytes);
    if (GetDIBits(dc, image, 0, 1, bytes + 4, (BITMAPINFO *)&b, DIB_PAL_COLORS) != 1) {
        printf(" b%u failed", bits);
        return;
    }
    for (i = 0; i < sizeof bytes; ++i)
        if ((i < 4 || i >= size + 4) && bytes[i] != 0xcc) ++outside;
    printf(" b%u=", bits);
    for (i = 0; i < size; ++i) printf("%02x", bytes[i+4]);
    printf(" last=%u outside=%u", b.table[(1u << bits)-1], outside);
}

int main(void)
{
    static const WORD counts[] = {2, 16, 17, 20, 32, 64, 128, 255, 256};
    struct { WORD version, count; PALETTEENTRY colors[256]; } p = {0x300, 0, {{0}}};
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP image;
    Info b;
    void *data = NULL;
    unsigned k, i, variant;
    if (!dc) return 1;
    header(&b, 32);
    image = CreateDIBSection(dc, (BITMAPINFO *)&b, DIB_RGB_COLORS, &data, NULL, 0);
    if (!image || !data) { DeleteDC(dc); return 1; }
    for (i = 0; i < 256; ++i) {
        p.colors[i].peRed = (BYTE)(i * 3);
        p.colors[i].peGreen = (BYTE)(255 - i);
        p.colors[i].peBlue = (BYTE)(i * 7);
    }
    for (k = 0; k < ARRAYSIZE(counts); ++k) {
        HPALETTE pal, old;
        p.count = counts[k];
        pal = CreatePalette((LOGPALETTE *)&p);
        if (!pal || !(old = SelectPalette(dc, pal, FALSE))) return 1;
        for (variant = 0; variant < 4; ++variant) {
            printf("count=%u variant=%u nearest=", p.count, variant);
            GdiFlush();
            for (i = 0; i < WIDTH; ++i) {
                /* 精确命中、红蓝末位各翻一位。后两行反向排，检查打包相邻点有没有互相影响。 */
                unsigned j = 3 * (variant < 2 ? i : WIDTH - 1 - i);
                PALETTEENTRY e = p.colors[j];
                BYTE r = e.peRed ^ (variant & 1), g = e.peGreen, blue = e.peBlue ^ (variant & 1);
                ((DWORD *)data)[i] = RGB(blue, g, r);
                printf("%02x", GetNearestPaletteIndex(pal, RGB(r, g, blue)));
            }
            GdiFlush();
            read_row(dc, image, 8);
            read_row(dc, image, 4);
            read_row(dc, image, 1);
            putchar('\n');
        }
        SelectPalette(dc, old, FALSE);
        DeleteObject(pal);
    }
    DeleteObject(image);
    DeleteDC(dc);
    return 0;
}
