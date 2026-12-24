/* SPDX-License-Identifier: MIT
 * GetDIBits 只要格式、不要像素时，1、4、8 位的颜色表填不填、填什么（文档「GetDIBits」：lpvBits 是 NULL 就只填 BITMAPINFO；
 * 图像列表这么拿系统的颜色表去建 8 位的 DIB）。window.c 在 main 前包含这个文件，调 probe_tables()。 */
static void probe_tables(void)
{
    static const char *const from[] = {"stock", "screen", "dib8", "dib4"};
    struct { BITMAPINFOHEADER h; DWORD c[256]; } b, mine;
    HDC dc = CreateCompatibleDC(NULL), screen = GetDC(NULL);
    HBITMAP bitmaps[4];
    void *bits;
    DWORD pixels[64 * 8];
    int i, j, k, n;
    memset(&mine, 0, sizeof mine);
    mine.h.biSize = sizeof mine.h; mine.h.biWidth = 4; mine.h.biHeight = 4; mine.h.biPlanes = 1;
    for (i = 0; i < 256; i++) mine.c[i] = 0x010203 * i & 0xffffff;
    bitmaps[0] = GetCurrentObject(dc, OBJ_BITMAP) /* 系统自带的 1×1 单色 */;
    bitmaps[1] = CreateCompatibleBitmap(screen, 4, 4);
    mine.h.biBitCount = 8; bitmaps[2] = CreateDIBSection(NULL, (BITMAPINFO *)&mine, DIB_RGB_COLORS, &bits, NULL, 0);
    mine.h.biBitCount = 4; mine.h.biClrUsed = 5; bitmaps[3] = CreateDIBSection(NULL, (BITMAPINFO *)&mine, DIB_RGB_COLORS, &bits, NULL, 0);
    for (i = 0; i < 4; i++)
        for (j = 1; j <= 8; j = j == 1 ? 4 : j * 2)
            for (k = 0; k < 5; k++) { /* 0：0 条、NULL；1：4 条、NULL；2：0 条、有地方；3：0 条、NULL、调色板号码；4：0 条、NULL、宽高是 0 */
                int ret, sum = 0;
                memset(&b, 0, sizeof b); memset(b.c, 0x77, sizeof b.c);
                b.h.biSize = sizeof b.h; b.h.biWidth = k == 4 ? 0 : 4; b.h.biHeight = k == 4 ? 0 : 4; b.h.biPlanes = 1; b.h.biBitCount = (WORD)j;
                SetLastError(0);
                ret = GetDIBits(dc, bitmaps[i], 0, k == 1 ? 4 : 0, k == 2 ? pixels : NULL, (BITMAPINFO *)&b, k == 3 ? DIB_PAL_COLORS : DIB_RGB_COLORS);
                for (n = 256; n > 0 && b.c[n - 1] == 0x77777777; n--) {}
                { int m; for (m = 0; m < n; m++) sum = sum * 31 + (int)b.c[m]; }
                printf("Window/tables_%s_%d_%d\tret=%d err=%lu size=%lu %ldx%ld used=%lu n=%d first=%08lx,%08lx,%08lx sum=%08x\n", from[i], j, k, ret, ret ? 0 : GetLastError(),
                       b.h.biSizeImage, b.h.biWidth, b.h.biHeight, b.h.biClrUsed, n, b.c[0], b.c[1], b.c[2], sum);
            }
    DeleteDC(dc); ReleaseDC(NULL, screen);
    for (i = 1; i < 4; i++) DeleteObject(bitmaps[i]);
}
