/* SPDX-License-Identifier: MIT
 * 光栅操作怎么动 32 位像素的最高字节、渐变写不写 alpha（v5-93；文档「BitBlt」「StretchBlt」「MaskBlt」「PatBlt」「GradientFill」）：
 * 带 alpha 的图标、贴图拿这个字节放透明度，拷贝时清掉还是跟着算，画出来就两样。用 w_blend.h 的那块位图。
 * window.c 在 main 前、w_blend.h 后包含这个文件。 */
static void probe_rops(void)
{
    static const DWORD rops[] = {SRCCOPY, SRCPAINT, SRCAND, SRCINVERT, SRCERASE, NOTSRCCOPY, NOTSRCERASE, MERGECOPY, MERGEPAINT, PATCOPY, PATPAINT, PATINVERT, DSTINVERT, BLACKNESS, WHITENESS, 0x00AA0029, 0x00B8074A, 0x00E20746};
    static const DWORD src[4] = {0x00102030, 0xff0000ff, 0x8000ff80, 0x40ffffff}, dst[4] = {0xff336699, 0x40336699, 0x0f0f0f0f, 0x00ffffff};
    HDC s, m;
    HBITMAP sb, ddb;
    DWORD *sp;
    HBRUSH brush = CreateSolidBrush(RGB(0x12, 0x34, 0x56));
    HGDIOBJ old;
    int i, k;
    be_d = CreateCompatibleDC(NULL);
    be_bm = be_dib(be_d, BE_W, -BE_H, 32, (void **)&be_px);
    if (!be_bm) return;
    SelectObject(be_d, be_bm);
    s = CreateCompatibleDC(be_d);
    sb = be_dib(s, 4, -1, 32, (void **)&sp);
    SelectObject(s, sb);
    for (i = 0; i < 4; i++) sp[i] = src[i];
    old = SelectObject(be_d, brush);
    m = CreateCompatibleDC(NULL);
    {
        HDC scr = GetDC(NULL);
        ddb = CreateCompatibleBitmap(scr, 4, 1);
        ReleaseDC(NULL, scr);
    }
    SelectObject(m, ddb);
    BitBlt(m, 0, 0, 4, 1, s, 0, 0, SRCCOPY);
#define RO_DST() do { GdiFlush(); for (k = 0; k < 8; k++) be_px[k] = dst[k % 4]; } while (0)
    for (i = 0; i < (int)(sizeof rops / sizeof rops[0]); i++) {
        printf("Window/ro_%02lx\t", rops[i] >> 16);
        RO_DST();
        BitBlt(be_d, 0, 0, 4, 1, s, 0, 0, rops[i]);
        be_colors(0, 0, 4, 1);
        RO_DST();
        StretchBlt(be_d, 0, 0, 8, 1, s, 0, 0, 4, 1, rops[i]);
        printf(" wide=");
        be_colors(0, 0, 8, 1);
        RO_DST();
        BitBlt(be_d, 0, 0, 4, 1, m, 0, 0, rops[i]);
        printf(" ddb=");
        be_colors(0, 0, 4, 1);
        {
            static const BYTE bits[] = {0xa0, 0};
            HBITMAP mask = CreateBitmap(4, 1, 1, 1, bits);
            RO_DST();
            MaskBlt(be_d, 0, 0, 4, 1, s, 0, 0, mask, 0, 0, MAKEROP4(rops[i], 0x00AA0029));
            printf(" mask=");
            be_colors(0, 0, 4, 1);
            DeleteObject(mask);
        }
        RO_DST();
        PatBlt(be_d, 0, 0, 4, 1, rops[i]);
        printf(" pat=");
        be_colors(0, 0, 4, 1);
        printf("\n");
    }
    {
        TRIVERTEX v[2] = {{0, 0, 0, 0, 0, 0xff00}, {8, 1, 0xff00, 0xff00, 0xff00, 0x1000}};
        TRIVERTEX t[3] = {{0, 0, 0xff00, 0, 0, 0xff00}, {8, 0, 0, 0xff00, 0, 0x8000}, {0, 8, 0, 0, 0xff00, 0x4000}};
        GRADIENT_RECT g = {0, 1};
        GRADIENT_TRIANGLE gt = {0, 1, 2};
        RO_DST();
        GdiGradientFill(be_d, v, 2, &g, 1, GRADIENT_FILL_RECT_H);
        printf("Window/ro_gradient\t");
        be_colors(0, 0, 8, 1);
        RO_DST();
        GdiGradientFill(be_d, t, 3, &gt, 1, GRADIENT_FILL_TRIANGLE);
        printf(" tri=");
        be_colors(0, 0, 8, 1);
        printf("\n");
    }
    {
        /* 单色的来源半透明、抠色；反着、负的宽高的 MaskBlt */
        static const BYTE bits[] = {0x50, 0};
        HBITMAP mono = CreateBitmap(4, 1, 1, 1, bits);
        BLENDFUNCTION f = {AC_SRC_OVER, 0, 128, 0};
        HGDIOBJ was = SelectObject(m, mono);
        SetTextColor(be_d, RGB(255, 0, 0));
        SetBkColor(be_d, RGB(0, 255, 0));
        RO_DST();
        i = GdiAlphaBlend(be_d, 0, 0, 4, 1, m, 0, 0, 4, 1, f);
        printf("Window/ro_mono\tblend=%d ", i);
        be_colors(0, 0, 4, 1);
        RO_DST();
        i = GdiTransparentBlt(be_d, 0, 0, 4, 1, m, 0, 0, 4, 1, RGB(255, 255, 255));
        printf(" white=%d ", i);
        be_colors(0, 0, 4, 1);
        RO_DST();
        i = GdiTransparentBlt(be_d, 0, 0, 4, 1, m, 0, 0, 4, 1, RGB(0, 255, 0));
        printf(" green=%d ", i);
        be_colors(0, 0, 4, 1);
        SelectObject(m, was);
        RO_DST();
        i = MaskBlt(be_d, 4, 0, -4, 1, s, 4, 0, mono, 4, 0, MAKEROP4(SRCCOPY, BLACKNESS));
        printf(" negative=%d ", i);
        be_colors(0, 0, 5, 1);
        printf("\n");
        DeleteObject(mono);
    }
    SelectObject(be_d, old);
    DeleteObject(brush);
    DeleteDC(s);
    DeleteDC(m);
    DeleteObject(sb);
    DeleteObject(ddb);
    DeleteDC(be_d);
    DeleteObject(be_bm);
    be_bm = NULL;
}
