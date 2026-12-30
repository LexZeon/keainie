/* SPDX-License-Identifier: MIT
 * 文档「SetWorldTransform」「StretchBlt」「StretchDIBits」「PlgBlt」。
 * Window/sh_map_turned 和 sc_draw_turned 的边缘还差几处。每个来源点用不同的数，
 * 看缩放、转动以后各取哪一点。全在内存里，输出的点号从左到右、从上到下。 */
#include <windows.h>
#include <stdio.h>

enum { W = 22, H = 18 };

static BITMAPINFO info(int w, int h)
{
    BITMAPINFO b = {0};
    b.bmiHeader.biSize = sizeof b.bmiHeader;
    b.bmiHeader.biWidth = w;
    b.bmiHeader.biHeight = -h;
    b.bmiHeader.biPlanes = 1;
    b.bmiHeader.biBitCount = 32;
    return b;
}

static void show(unsigned n, const char *what, int result, DWORD *image)
{
    GdiFlush();
    printf("Skew/%u_%s\t%d ", n, what, result);
    for (int i = 0; i < W * H; i++) {
        DWORD p = image[i] & 0xffffff;
        if (i && !(i % W)) putchar('/');
        putchar(p <= 12 ? ".123456789abc"[p] : '?');
        image[i] = 0;
    }
    putchar('\n');
}

int main(void)
{
    const XFORM maps[] = {
        {1, 0, 0, 1, 0, 0},
        {0.8f, 0.6f, -0.6f, 0.8f, 9, 0},
        {0.8f, 0.6f, -0.6f, 0.8f, 9.0625f, 0},
        {0.8f, 0.6f, -0.6f, 0.8f, 9.5f, 0.5f},
        {1, 0.25f, 0.5f, 1, 0, 0},
        {0, 1, -1, 0, 14, 0}
    };
    POINT box[] = {{2, 2}, {10, 2}, {2, 8}}, skew[] = {{2, 2}, {8, 3}, {3, 8}};
    const BYTE bits[] = {0, 0, 0x28, 0, 0x14, 0, 0x38, 0, 0, 0};
    BITMAPINFO a = info(4, 3), b = info(W, H);
    HDC src = CreateCompatibleDC(NULL), dst = CreateCompatibleDC(NULL);
    void *s = NULL, *d = NULL;
    HBITMAP from = CreateDIBSection(src, &a, DIB_RGB_COLORS, &s, NULL, 0);
    HBITMAP to = CreateDIBSection(dst, &b, DIB_RGB_COLORS, &d, NULL, 0);
    HBITMAP mask = CreateBitmap(8, 5, 1, 1, bits);
    HGDIOBJ old_s = NULL, old_d = NULL;
    int status = 1;
    if (!src || !dst || !from || !to || !mask || !s || !d) goto done;
    old_s = SelectObject(src, from);
    old_d = SelectObject(dst, to);
    if (!old_s || !old_d || !SetGraphicsMode(dst, GM_ADVANCED) || !SetStretchBltMode(dst, COLORONCOLOR)) goto done;
    GdiFlush();
    for (int i = 0; i < 12; i++) ((DWORD *)s)[i] = i + 1;
    ZeroMemory(d, W * H * sizeof(DWORD));
    for (unsigned n = 0; n < sizeof maps / sizeof *maps; n++) {
        if (!SetWorldTransform(dst, &maps[n])) goto done;
        show(n, "blt", BitBlt(dst, 2, 2, 4, 3, src, 0, 0, SRCCOPY), d);
        show(n, "stretch", StretchBlt(dst, 2, 2, 8, 6, src, 0, 0, 4, 3, SRCCOPY), d);
        show(n, "dib", StretchDIBits(dst, 2, 2, 8, 6, 0, 0, 4, 3, s, &a, DIB_RGB_COLORS, SRCCOPY), d);
        show(n, "box", PlgBlt(dst, box, src, 0, 0, 4, 3, NULL, 0, 0), d);
        show(n, "skew", PlgBlt(dst, skew, src, 0, 0, 4, 3, NULL, 0, 0), d);
        show(n, "mask", PlgBlt(dst, box, src, -1, -1, 6, 5, mask, 1, 0), d);
    }
    status = 0;
done:
    if (old_s) SelectObject(src, old_s);
    if (old_d) SelectObject(dst, old_d);
    if (mask) DeleteObject(mask);
    if (to) DeleteObject(to);
    if (from) DeleteObject(from);
    if (dst) DeleteDC(dst);
    if (src) DeleteDC(src);
    return status;
}
