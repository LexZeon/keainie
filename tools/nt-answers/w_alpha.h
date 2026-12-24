/* SPDX-License-Identifier: MIT
 * 32 位位图的第四个字节（v5-94；文档「BITMAPINFOHEADER」说 BI_RGB 的 32 位高字节不用，「BITMAPV4HEADER」有 bV4AlphaMask，「AlphaBlend」拿它当不透明度，
 * 哪几样留着它、哪几样清掉文档没说）：图标、图像列表的不透明度就在里面。
 * window.c 在 main 前包含这个文件，调 probe_alpha()。 */

static DWORD *al_bits, al_seed[4] = {0x80102030, 0x00405060, 0xff708090, 0x01a0b0c0};
static HDC al_dc;
static HBITMAP al_dib;

static void al_fresh(void) { GdiFlush(); memcpy(al_bits, al_seed, sizeof al_seed); }
static void al_say(const char *name, int ok)
{
    GdiFlush();
    printf("Window/al_%s\t%d %08lx %08lx %08lx %08lx\n", name, ok, al_bits[0], al_bits[1], al_bits[2], al_bits[3]);
}

static HBITMAP al_make(DWORD **bits, int bpp)
{
    BITMAPINFO bi;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader; bi.bmiHeader.biWidth = 4; bi.bmiHeader.biHeight = -1;
    bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = (WORD)bpp;
    return CreateDIBSection(NULL, &bi, DIB_RGB_COLORS, (void **)bits, NULL, 0);
}

static void probe_alpha(void)
{
    static const DWORD src[4] = {0xc0112233, 0x00445566, 0xff778899, 0x7faabbcc};
    struct { BITMAPINFOHEADER h; DWORD masks[4]; } bi;
    BITMAPV4HEADER v4;
    HDC other = CreateCompatibleDC(NULL), screen = GetDC(NULL);
    HBITMAP mono, ddb, dib2, old, oldo;
    DWORD *bits2, got[4];
    BYTE monobits[2] = {0x50, 0};
    HBRUSH brush;
    int i;

    al_dc = CreateCompatibleDC(NULL);
    al_dib = al_make(&al_bits, 32);
    old = SelectObject(al_dc, al_dib);
    memset(&bi, 0, sizeof bi);
    bi.h.biSize = sizeof bi.h; bi.h.biWidth = 4; bi.h.biHeight = 1; bi.h.biPlanes = 1; bi.h.biBitCount = 32;
    al_fresh(); al_say("stretchdi_rgb", StretchDIBits(al_dc, 0, 0, 4, 1, 0, 0, 4, 1, src, (BITMAPINFO *)&bi, DIB_RGB_COLORS, SRCCOPY));
    al_fresh(); al_say("setdi_rgb", SetDIBits(al_dc, al_dib, 0, 1, src, (BITMAPINFO *)&bi, DIB_RGB_COLORS));
    al_fresh(); al_say("setdev_rgb", SetDIBitsToDevice(al_dc, 0, 0, 4, 1, 0, 0, 0, 1, src, (BITMAPINFO *)&bi, DIB_RGB_COLORS));
    bi.h.biCompression = BI_BITFIELDS; bi.masks[0] = 0xff0000; bi.masks[1] = 0xff00; bi.masks[2] = 0xff;
    al_fresh(); al_say("stretchdi_fields", StretchDIBits(al_dc, 0, 0, 4, 1, 0, 0, 4, 1, src, (BITMAPINFO *)&bi, DIB_RGB_COLORS, SRCCOPY));
    al_fresh(); al_say("setdi_fields", SetDIBits(al_dc, al_dib, 0, 1, src, (BITMAPINFO *)&bi, DIB_RGB_COLORS));
    memset(&v4, 0, sizeof v4);
    v4.bV4Size = sizeof v4; v4.bV4Width = 4; v4.bV4Height = 1; v4.bV4Planes = 1; v4.bV4BitCount = 32; v4.bV4V4Compression = BI_BITFIELDS;
    v4.bV4RedMask = 0xff0000; v4.bV4GreenMask = 0xff00; v4.bV4BlueMask = 0xff; v4.bV4AlphaMask = 0xff000000;
    al_fresh(); al_say("stretchdi_v4", StretchDIBits(al_dc, 0, 0, 4, 1, 0, 0, 4, 1, src, (BITMAPINFO *)&v4, DIB_RGB_COLORS, SRCCOPY));
    al_fresh(); al_say("setdi_v4", SetDIBits(al_dc, al_dib, 0, 1, src, (BITMAPINFO *)&v4, DIB_RGB_COLORS));
    v4.bV4AlphaMask = 0;
    al_fresh(); al_say("stretchdi_v4_noalpha", StretchDIBits(al_dc, 0, 0, 4, 1, 0, 0, 4, 1, src, (BITMAPINFO *)&v4, DIB_RGB_COLORS, SRCCOPY));
    /* 1:1 以外的 */
    bi.h.biCompression = BI_RGB;
    al_fresh(); al_say("stretchdi_half", StretchDIBits(al_dc, 0, 0, 2, 1, 0, 0, 4, 1, src, (BITMAPINFO *)&bi, DIB_RGB_COLORS, SRCCOPY));
    /* 黑白的当来源 */
    mono = CreateBitmap(4, 1, 1, 1, monobits);
    oldo = SelectObject(other, mono);
    SetBkColor(al_dc, RGB(255, 255, 255)); SetTextColor(al_dc, 0);
    al_fresh(); al_say("mono_copy", BitBlt(al_dc, 0, 0, 4, 1, other, 0, 0, SRCCOPY));
    al_fresh(); al_say("mono_notsrcand", BitBlt(al_dc, 0, 0, 4, 1, other, 0, 0, 0x220326));
    al_fresh(); al_say("mono_and", BitBlt(al_dc, 0, 0, 4, 1, other, 0, 0, SRCAND));
    al_fresh(); al_say("mono_or", BitBlt(al_dc, 0, 0, 4, 1, other, 0, 0, SRCPAINT));
    al_fresh(); al_say("mono_xor", BitBlt(al_dc, 0, 0, 4, 1, other, 0, 0, SRCINVERT));
    /* 往黑白的拷：背景色是哪个的变白，第四个字节比不比 */
    SetBkColor(al_dc, RGB(0x70, 0x80, 0x90)); al_fresh();
    BitBlt(other, 0, 0, 4, 1, al_dc, 0, 0, SRCCOPY);
    monobits[0] = 0; GetBitmapBits(mono, 2, monobits); printf("Window/al_to_mono\t%02x\n", monobits[0] & 0xf0);
    /* 32 位的互相拷 */
    dib2 = al_make(&bits2, 32); SelectObject(other, dib2); memcpy(bits2, src, sizeof src);
    al_fresh(); al_say("dib_copy", BitBlt(al_dc, 0, 0, 4, 1, other, 0, 0, SRCCOPY));
    al_fresh(); al_say("dib_and", BitBlt(al_dc, 0, 0, 4, 1, other, 0, 0, SRCAND));
    al_fresh(); al_say("dib_or", BitBlt(al_dc, 0, 0, 4, 1, other, 0, 0, SRCPAINT));
    al_fresh(); al_say("dib_stretch", StretchBlt(al_dc, 0, 0, 4, 1, other, 0, 0, 2, 1, SRCCOPY));
    /* 和屏幕一样的位图 */
    ddb = CreateCompatibleBitmap(screen, 4, 1);
    SelectObject(other, ddb);
    al_fresh(); BitBlt(other, 0, 0, 4, 1, al_dc, 0, 0, SRCCOPY); memset(al_bits, 0, 16); al_say("ddb_round", BitBlt(al_dc, 0, 0, 4, 1, other, 0, 0, SRCCOPY));
    SelectObject(other, dib2);
    memset(got, 0x55, sizeof got); bi.h.biHeight = -1; al_fresh();
    printf("Window/al_getdi_dib\t%d", GetDIBits(al_dc, dib2, 0, 1, got, (BITMAPINFO *)&bi, DIB_RGB_COLORS)); printf(" %08lx %08lx %08lx %08lx\n", got[0], got[1], got[2], got[3]);
    memset(got, 0x55, sizeof got); SelectObject(other, oldo);
    printf("Window/al_getdi_ddb\t%d", GetDIBits(al_dc, ddb, 0, 1, got, (BITMAPINFO *)&bi, DIB_RGB_COLORS)); printf(" %08lx %08lx %08lx %08lx\n", got[0], got[1], got[2], got[3]);
    /* 和屏幕一样的位图上画的、拿它往黑白的拷 */
    SelectObject(other, ddb); al_fresh(); BitBlt(other, 0, 0, 4, 1, al_dc, 0, 0, SRCCOPY); PatBlt(other, 0, 0, 2, 1, DSTINVERT); PatBlt(other, 2, 0, 1, 1, WHITENESS);
    al_say("ddb_invert", BitBlt(al_dc, 0, 0, 4, 1, other, 0, 0, SRCCOPY));
    al_fresh(); BitBlt(other, 0, 0, 4, 1, al_dc, 0, 0, SRCCOPY); SelectObject(al_dc, mono);
    for (i = 0; i < 3; i++) {
        static const COLORREF back[3] = {RGB(0x10, 0x20, 0x30), RGB(0x40, 0x50, 0x60), RGB(0xa0, 0xb0, 0xc0)};
        SetBkColor(other, back[i]); BitBlt(al_dc, 0, 0, 4, 1, other, 0, 0, SRCCOPY);
        monobits[0] = 0; GetBitmapBits(mono, 2, monobits); printf("Window/al_ddb_to_mono_%d\t%02x\n", i, monobits[0] & 0xf0);
    }
    SelectObject(other, oldo); SelectObject(al_dc, al_dib);
    /* 画别的 */
    brush = CreateSolidBrush(RGB(1, 2, 3)); SelectObject(al_dc, brush);
    al_fresh(); al_say("patblt", PatBlt(al_dc, 0, 0, 3, 1, PATCOPY));
    al_fresh(); { RECT r = {0, 0, 3, 1}; al_say("fillrect", FillRect(al_dc, &r, brush)); }
    al_fresh(); al_say("setpixel", (int)SetPixel(al_dc, 0, 0, RGB(1, 2, 3)));
    al_fresh(); al_say("dstinvert", PatBlt(al_dc, 0, 0, 3, 1, DSTINVERT));
    al_fresh(); al_say("whiteness", PatBlt(al_dc, 0, 0, 3, 1, WHITENESS));
    SelectObject(al_dc, old); DeleteDC(al_dc); DeleteDC(other); ReleaseDC(NULL, screen);
    DeleteObject(al_dib); DeleteObject(dib2); DeleteObject(ddb); DeleteObject(mono); DeleteObject(brush);
}
