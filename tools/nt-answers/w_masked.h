/* SPDX-License-Identifier: MIT
 * 图像列表：加进去时抠掉一种颜色，再画出来（文档「ImageList_AddMasked」「ImageList_Draw」，工具栏的图标都走这里）。
 * window.c 在 main 前包含这个文件，调 probe_masked()；要链接 comctl32。 */
#include <commctrl.h>

/* 4×1 的来源：底色、红、底色、蓝；1、4、8、24、32 位的 DIB，和屏幕一样的位图 */
static HBITMAP mk_source(int bpp, COLORREF back)
{
    struct { BITMAPINFOHEADER h; RGBQUAD c[256]; } bi;
    HDC dc = CreateCompatibleDC(NULL), screen = GetDC(NULL);
    HBITMAP b, old;
    void *bits;
    int i;
    memset(&bi, 0, sizeof bi);
    bi.h.biSize = sizeof bi.h; bi.h.biWidth = 4; bi.h.biHeight = 4; bi.h.biPlanes = 1; bi.h.biBitCount = (WORD)bpp;
    bi.c[1].rgbRed = 255; bi.c[2].rgbBlue = 255;
    bi.c[3].rgbRed = GetRValue(back); bi.c[3].rgbGreen = GetGValue(back); bi.c[3].rgbBlue = GetBValue(back);
    b = bpp ? CreateDIBSection(NULL, (BITMAPINFO *)&bi, DIB_RGB_COLORS, &bits, NULL, 0) : CreateCompatibleBitmap(screen, 4, 4);
    old = SelectObject(dc, b);
    for (i = 0; i < 16; i++) SetPixel(dc, i % 4, i / 4, i % 4 == 1 ? RGB(255, 0, 0) : i % 4 == 3 ? RGB(0, 0, 255) : back);
    SelectObject(dc, old); DeleteDC(dc); ReleaseDC(NULL, screen);
    return b;
}

static void probe_masked(void)
{
    static const struct { const char *name; UINT flags; } kinds[] = {
        {"ddb", ILC_COLORDDB}, {"c8", ILC_COLOR8}, {"c16", ILC_COLOR16}, {"c24", ILC_COLOR24}, {"c32", ILC_COLOR32}};
    static const int from[] = {0, 4, 8, 24, 32};
    static const struct { const char *name; UINT style; } draws[] = {
        {"normal", ILD_NORMAL}, {"transparent", ILD_TRANSPARENT}, {"mask", ILD_MASK}, {"image", ILD_IMAGE}, {"blend", ILD_BLEND50}};
    BITMAPINFO bi;
    DWORD *bits;
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP dib, old;
    unsigned i, j, k;
    int back;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader; bi.bmiHeader.biWidth = 4; bi.bmiHeader.biHeight = -4;
    bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32;
    dib = CreateDIBSection(NULL, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    old = SelectObject(dc, dib);
    for (i = 0; i < sizeof kinds / sizeof *kinds; i++)
        for (j = 0; j < sizeof from / sizeof *from; j++) {
            HIMAGELIST list = ImageList_Create(4, 4, kinds[i].flags | ILC_MASK, 1, 1);
            COLORREF key = RGB(0xc0, 0xc0, 0xc0);
            HBITMAP b = mk_source(from[j], key);
            int at = ImageList_AddMasked(list, b, key);
            printf("Window/mk_%s_from%d\t%d", kinds[i].name, from[j], at);
            for (back = 0; back < 2; back++) {
                ImageList_SetBkColor(list, back ? RGB(0, 128, 0) : CLR_NONE);
                for (k = 0; k < sizeof draws / sizeof *draws; k++) {
                    int n, ok;
                    for (n = 0; n < 16; n++) bits[n] = 0x00102030;
                    ok = ImageList_Draw(list, at, dc, 0, 0, draws[k].style);
                    GdiFlush();
                    printf(" | %s%s %d %08lx,%08lx,%08lx", draws[k].name, back ? "_bk" : "", ok, bits[4], bits[5], bits[7]);
                }
            }
            printf("\n");
            ImageList_Destroy(list); DeleteObject(b);
        }
    SelectObject(dc, old); DeleteObject(dib); DeleteDC(dc);
}
