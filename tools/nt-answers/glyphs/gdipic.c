// SPDX-License-Identifier: LGPL-2.1-or-later
// 问 GDI 怎么用带图片（sbix）的字体：画的是轮廓还是图、OS/2 的 usWinAscent 和 usWinDescent 都是 0 时字高多少。
// 字体是 gdipic-font.py 造的。库：-lgdi32 -luser32
#include <windows.h>
#include <stdio.h>
#include <string.h>


#define PIC_SIZE 1460
static const DWORD pic_bytes[] = {
    0x00000100, 0x80000b00, 0x30000300, 0x322f534f, 0xbb4601c5, 0x38010000, 0x60000000, 0x70616d63,
    0x43507100, 0xb0010000, 0x98000000, 0x66796c67, 0x0fb2f2bd, 0x58020000, 0x66000000, 0x64616568,
    0x3843ff62, 0xbc000000, 0x36000000, 0x61656868, 0x85040a07, 0xf4000000, 0x24000000, 0x78746d68,
    0xc800c012, 0x98010000, 0x18000000, 0x61636f6c, 0x65007200, 0x48020000, 0x0e000000, 0x7078616d,
    0x06000800, 0x18010000, 0x20000000, 0x656d616e, 0xdd865e2f, 0xc0020000, 0xdb000000, 0x74736f70,
    0x7d404ba9, 0x9c030000, 0x3e000000, 0x78696273, 0xd292ff89, 0xdc030000, 0xd8010000, 0x00000100,
    0x00000100, 0x4250916b, 0xf53c0f5f, 0xe8030300, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x38ff0000, 0x2003e803, 0x03000000, 0x00000200, 0x00000000, 0x00000100, 0x38ff2003, 0xe2040000,
    0x64000000, 0x0100e803, 0x00000000, 0x00000000, 0x00000000, 0x06000000, 0x00000100, 0x04000600,
    0x00000100, 0x02000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x20030300, 0x05009001,
    0x00000400, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00020100, 0x00000080, 0x00000000, 0x3f3f0000, 0x00003f3f, 0xffff2000, 0x38ff2003,
    0x20030000, 0x0000c800, 0x00000000, 0x00000000, 0x00000000, 0x00002000, 0x00009001, 0x6400e204,
    0x64005802, 0x0000e803, 0x0000e204, 0x00002c01, 0x03000000, 0x03000000, 0x1c000000, 0x01000300,
    0x1c000000, 0x0a000300, 0x4c000000, 0x30000400, 0x08000000, 0x02000800, 0x20000000, 0x64274200,
    0x0000ffff, 0x42002000, 0xffff6427, 0xc0ffe5ff, 0x01009fd8, 0x00000000, 0x00000000, 0x00000c00,
    0x4c000000, 0x00000000, 0x05000000, 0x20000000, 0x20000000, 0x05000000, 0x42000000, 0x42000000,
    0x02000000, 0x64270000, 0x64270000, 0x03000000, 0x00f60100, 0x00f60100, 0x01000000, 0x01f60100,
    0x01f60100, 0x04000000, 0x0c000000, 0x26001900, 0x33002600, 0x00003300, 0x00000100, 0x2c010000,
    0x03002c01, 0x11310000, 0x2c011121, 0xd4fe2c01, 0x64000100, 0x84039cff, 0x0300bc02, 0x11170000,
    0x03641121, 0x20036420, 0x0100e0fc, 0x00006400, 0xbc02f401, 0x00000300, 0x11211133, 0x02900164,
    0x0044fdbc, 0x00000100, 0xe80338ff, 0x03002003, 0x11150000, 0xe8031121, 0xfce803c8, 0x00000018,
    0x0c000000, 0x01009600, 0x00000000, 0x05000100, 0x01000000, 0x00000000, 0x07000200, 0x01000500,
    0x00000000, 0x05000300, 0x01000000, 0x00000000, 0x05000400, 0x01000000, 0x00000000, 0x0b000500,
    0x01000c00, 0x00000000, 0x05000600, 0x03000000, 0x09040100, 0x0a000100, 0x03001700, 0x09040100,
    0x0e000200, 0x03002100, 0x09040100, 0x0a000300, 0x03001700, 0x09040100, 0x0a000400, 0x03001700,
    0x09040100, 0x16000500, 0x03002f00, 0x09040100, 0x0a000600, 0x514b1700, 0x52636970, 0x6c756765,
    0x65567261, 0x6f697372, 0x2e31206e, 0x004b0030, 0x00700051, 0x00630069, 0x00650052, 0x00750067,
    0x0061006c, 0x00560072, 0x00720065, 0x00690073, 0x006e006f, 0x00310020, 0x0030002e, 0x00000200,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000600,
    0x25000201, 0x04010301, 0x66040300, 0x05656361, 0x72616568, 0x77740474, 0x00006e69, 0x01000100,
    0x02000000, 0x10000000, 0xea000000, 0x48001400, 0x20000000, 0x20000000, 0x7c000000, 0x7c000000,
    0xd0000000, 0xda000000, 0xda000000, 0x00000000, 0x20676e70, 0x474e5089, 0x0a1a0a0d, 0x0d000000,
    0x52444849, 0x14000000, 0x14000000, 0x00000208, 0x8aeb0200, 0x0000005a, 0x4144491a, 0x63da7854,
    0x818275f8, 0xaa30c46c, 0xa8f35479, 0x03cd51e6, 0x570019ab, 0xea3fbfe7, 0x00fa6ab4, 0x49000000,
    0xae444e45, 0x00826042, 0x03000200, 0x20676e70, 0x474e5089, 0x0a1a0a0d, 0x0d000000, 0x52444849,
    0x0a000000, 0x0c000000, 0x00000208, 0xbb09d400, 0x000000f7, 0x41444913, 0x63da7854, 0x80c0c678,
    0x4a8c3107, 0x001a5f53, 0xd16bf6c6, 0x38441688, 0x00000000, 0x444e4549, 0x826042ae, 0x00000000,
    0x65707564, 0x28000100, 0x00004800, 0x00002000, 0x00002000, 0x00009000, 0x00009000, 0x0000ee00,
    0x0000ee00, 0x0000ee00, 0x6e700000, 0x50892067, 0x0a0d474e, 0x00000a1a, 0x48490d00, 0x00005244,
    0x00002800, 0x02082800, 0x03000000, 0x003a2f9c, 0x492f0000, 0x78544144, 0x31cdedda, 0x0800000d,
    0x57f9b003, 0x99ae2686, 0xd269e120, 0x8bc9d9bf, 0xb162c588, 0x8b162c58, 0x58b162c5, 0xc58b162c,
    0xf12d0a77, 0x3b4617fd, 0x0000a726, 0x45490000, 0x42ae444e, 0xfcff8260, 0x6e70faff, 0x50892067,
    0x0a0d474e, 0x00000a1a, 0x48490d00, 0x00005244, 0x00001400, 0x02081800, 0x75000000, 0x00214a29,
    0x491c0000, 0x78544144, 0xc67863da, 0x623640c0, 0xaa3cd518, 0xa8f35479, 0xf4cd51e6, 0x18000cd6,
    0x0650af55, 0x00f9a5ef, 0x49000000, 0xae444e45, 0x00826042,
};

static unsigned int be32(const unsigned char *p) { return p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }

static unsigned char *table(unsigned char *font, const char *tag)
{
    int i, n = font[4] << 8 | font[5];
    for (i = 0; i < n; ++i)
        if (!memcmp(font + 12 + i * 16, tag, 4)) return font + be32(font + 12 + i * 16 + 8);
    return NULL;
}

static void metrics(const char *name, HDC dc)
{
    static const int heights[] = {-40, 40, -13, 24};
    LOGFONTA lf = {0};
    int i;

    for (i = 0; i < 4; ++i)
    {
        TEXTMETRICA tm = {0};
        SIZE size = {0};
        HFONT font, old;

        lf.lfHeight = heights[i];
        lf.lfCharSet = DEFAULT_CHARSET;
        strcpy(lf.lfFaceName, "KQpic");
        old = SelectObject(dc, font = CreateFontIndirectA(&lf));
        GetTextMetricsA(dc, &tm);
        GetTextExtentPoint32A(dc, "B", 1, &size);
        printf("gdipic_%s_%d\th=%ld a=%ld d=%ld in=%ld ex=%ld ave=%ld max=%ld B=%ld,%ld\n", name, heights[i], tm.tmHeight,
               tm.tmAscent, tm.tmDescent, tm.tmInternalLeading, tm.tmExternalLeading, tm.tmAveCharWidth,
               tm.tmMaxCharWidth, size.cx, size.cy);
        DeleteObject(SelectObject(dc, old));
    }
}

// 一样东西画出来占哪、多少点：`glyph` 不是 0 的按字形号画，不然画 `text`
static void ink(const char *name, HDC dc, DWORD *bits, const WCHAR *text, WORD glyph)
{
    int x, y, x0 = 64, y0 = 64, x1 = 0, y1 = 0, ink = 0;

    memset(bits, 0xff, 64 * 64 * 4);
    if (glyph) ExtTextOutW(dc, 10, 4, ETO_GLYPH_INDEX, NULL, (LPCWSTR)&glyph, 1, NULL);
    else TextOutW(dc, 10, 4, text, lstrlenW(text));
    GdiFlush();
    for (y = 0; y < 64; ++y)
        for (x = 0; x < 64; ++x)
        {
            if ((bits[y * 64 + x] & 0xffffff) == 0xffffff) continue;
            ++ink;
            x0 = min(x0, x); y0 = min(y0, y); x1 = max(x1, x + 1); y1 = max(y1, y + 1);
        }
    // 按字写的，真 Windows 有几个换成系统的字体，两边的不一样：只比画没画出来
    if (glyph) printf("%s\tbox=%d,%d,%d,%d ink=%d\n", name, x0, y0, x1, y1, ink);
    else printf("%s\tdrawn=%d\ninfo_%s\tbox=%d,%d,%d,%d ink=%d\n", name, ink > 60, name, x0, y0, x1, y1, ink);
}

// 按字形号、按字各画一遍：1 有轮廓又有图，2 只有轮廓，3 只有图，4 有轮廓、图是照抄 1 的
static void shapes(const char *name, HDC dc, DWORD *bits, HFONT font)
{
    static const WCHAR *const texts[] = {L"\xd83d\xde00", L"B", L"\x2764", L"\xd83d\xde01", L"B\x2764"};
    HFONT old = SelectObject(dc, font);
    char full[64];
    WORD g;
    int i;

    for (g = 1; g <= 4; ++g)
    {
        sprintf(full, "gdipic_%s_glyph_%u", name, g);
        ink(full, dc, bits, NULL, g);
    }
    for (i = 0; i < 5; ++i)
    {
        sprintf(full, "gdipic_%s_text_%d", name, i);
        ink(full, dc, bits, texts[i], 0);
    }
    DeleteObject(SelectObject(dc, old));
}

int main(void)
{
    static unsigned char copy[PIC_SIZE];
    BITMAPINFO info = {{sizeof(BITMAPINFOHEADER), 64, -64, 1, 32}};
    DWORD *bits, count = 0;
    unsigned char *os2;
    HANDLE one;
    HBITMAP bitmap;
    HDC dc = CreateCompatibleDC(NULL);
    LOGFONTA lf = {0};
    static const WCHAR *texts[] = {L"B", L"\x2764", L"\xd83d\xde00"};
    int c;

    setvbuf(stdout, NULL, _IONBF, 0);
    memcpy(copy, pic_bytes, PIC_SIZE);
    one = AddFontMemResourceEx(copy, PIC_SIZE, NULL, &count);
    printf("gdipic_added\t%lu\n", count);
    metrics("plain", dc);

    bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    SelectObject(dc, bitmap);
    lf.lfHeight = -40;
    lf.lfQuality = ANTIALIASED_QUALITY;
    lf.lfCharSet = DEFAULT_CHARSET;
    strcpy(lf.lfFaceName, "KQpic");
    SelectObject(dc, CreateFontIndirectA(&lf));
    SetTextColor(dc, RGB(0, 0, 255));
    SetBkMode(dc, TRANSPARENT);
    for (c = 0; c < 3; ++c)
    {
        int x, y, x0 = 64, y0 = 64, x1 = 0, y1 = 0, colors = 0, ink = 0;

        memset(bits, 0xff, 64 * 64 * 4);
        TextOutW(dc, 10, 4, texts[c], lstrlenW(texts[c]));
        GdiFlush();
        for (y = 0; y < 64; ++y)
            for (x = 0; x < 64; ++x)
            {
                DWORD p = bits[y * 64 + x] & 0xffffff;
                if (p == 0xffffff) continue;
                ++ink;
                x0 = min(x0, x); y0 = min(y0, y); x1 = max(x1, x + 1); y1 = max(y1, y + 1);
                // 蓝字画在白底上，绿和红总是一样多，蓝总是满的
                if ((p >> 16) != (p >> 8 & 0xff) || (p & 0xff) != 0xff) ++colors;
            }
        printf("gdipic_ink_%d\tbox=%d,%d,%d,%d ink=%d colors=%d\n", c, x0, y0, x1, y1, ink, colors);
    }
    DeleteObject(SelectObject(dc, GetStockObject(SYSTEM_FONT)));
    shapes("pictures", dc, bits, CreateFontIndirectA(&lf));
    RemoveFontMemResourceEx(one);

    // 图片表换个名字，别的一样
    memcpy(copy, pic_bytes, PIC_SIZE);
    for (c = 0; c < copy[5]; ++c)
        if (!memcmp(copy + 12 + c * 16, "sbix", 4)) copy[12 + c * 16 + 3] = 'w';
    one = AddFontMemResourceEx(copy, PIC_SIZE, NULL, &count);
    shapes("plain", dc, bits, CreateFontIndirectA(&lf));
    RemoveFontMemResourceEx(one);

    memcpy(copy, pic_bytes, PIC_SIZE);
    os2 = table(copy, "OS/2");
    printf("gdipic_win\t%d %d\n", os2[74] << 8 | os2[75], os2[76] << 8 | os2[77]);
    memset(os2 + 74, 0, 4);
    one = AddFontMemResourceEx(copy, PIC_SIZE, NULL, &count);
    printf("gdipic_added_zero\t%lu\n", count);
    metrics("zero", dc);
    RemoveFontMemResourceEx(one);
    return 0;
}
