/* SPDX-License-Identifier: MIT
 * 画刷、多边形、渐变和几种拷贝（v5-93；文档「CreateHatchBrush」「CreateDIBPatternBrushPt」「Polygon」「PolyPolygon」「PolyBezier」
 * 「SetPolyFillMode」「GdiGradientFill」「AlphaBlend」「TransparentBlt」「MaskBlt」「PlgBlt」「ExtFloodFill」「SetArcDirection」）：
 * 按钮的渐变底、半透明的图、抠掉一种颜色的图标、图表里的扇形和折线下面的面，老程序和界面库都这样画。
 * 在 32 位、从上往下的 DIB section 上画（内存 DC，白底），GdiFlush 以后直接读内存。样子一行行打（# 黑、. 白、r 红、g 绿、b 蓝、y 黄、
 * 认不得的 ? 再在方括号里打十六进制），颜色打 RRGGBB，要看最高字节的打 AARRGGBB。
 * window.c 在 main 前包含这个文件。 */

#define BE_W 48
#define BE_H 40
static HDC be_d;
static DWORD *be_px;
static HBITMAP be_bm;

static char be_id(DWORD c)
{
    switch (c & 0xffffff) {
    case 0x000000: return '#';
    case 0xffffff: return '.';
    case 0xff0000: return 'r';
    case 0x00ff00: return 'g';
    case 0x0000ff: return 'b';
    case 0xffff00: return 'y';
    default: return '?';
    }
}

static void be_rows(int x0, int y0, int w, int h)
{
    char odd[260] = "";
    size_t o = 0;
    int x, y;
    GdiFlush();
    for (y = y0; y < y0 + h; y++) {
        if (y > y0) putchar('/');
        for (x = x0; x < x0 + w; x++) {
            DWORD c = be_px[y * BE_W + x];
            char id = be_id(c);
            putchar(id);
            if (id == '?' && o + 8 < sizeof odd) o += (size_t)snprintf(odd + o, sizeof odd - o, "%s%06lX", o ? "," : "", (unsigned long)(c & 0xffffff));
        }
    }
    if (o) printf("[%s]", odd);
}

static void be_colors(int x0, int y0, int n, int whole)
{
    int x;
    GdiFlush();
    for (x = x0; x < x0 + n; x++)
        printf(whole ? "%s%08lX" : "%s%06lX", x > x0 ? "," : "", (unsigned long)(be_px[y0 * BE_W + x] & (whole ? 0xffffffff : 0xffffff)));
}

static void be_clear(void)
{
    int i;
    GdiFlush();
    for (i = 0; i < BE_W * BE_H; i++) be_px[i] = 0xffffff;
}

static HBITMAP be_dib(HDC d, int w, int h, int bpp, void **bits)
{
    BITMAPINFO bi;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = (WORD)bpp;
    return CreateDIBSection(d, &bi, DIB_RGB_COLORS, bits, NULL, 0);
}

static void probe_blend(void)
{
    HDC scr = GetDC(NULL);
    HGDIOBJ old_pen, old_brush;
    int i, k;

    be_d = CreateCompatibleDC(scr);
    be_bm = be_dib(be_d, BE_W, -BE_H, 32, (void **)&be_px);
    if (!be_bm) {
        printf("Window/be_none\tdib=0\n");
        return;
    }
    SelectObject(be_d, be_bm);
    old_pen = GetCurrentObject(be_d, OBJ_PEN);
    old_brush = GetCurrentObject(be_d, OBJ_BRUSH);

    /* 阴影线画刷：六种样子，不透明（底色黄）和透明；画刷原点；GetObject；认不得的样式 */
    for (i = 0; i < 6; i++) {
        HBRUSH h = CreateHatchBrush(i, RGB(0, 0, 0));
        RECT r = {1, 1, 17, 10};
        LOGBRUSH lb;
        int got = GetObjectW(h, sizeof lb, &lb);
        be_clear();
        SetBkColor(be_d, RGB(255, 255, 0));
        FillRect(be_d, &r, h);
        printf("Window/be_hatch_%d\tget=%d:%u,%06lX,%lld ", i, got, lb.lbStyle, (unsigned long)lb.lbColor, (long long)lb.lbHatch);
        be_rows(0, 0, 18, 11);
        be_clear();
        SetBkMode(be_d, TRANSPARENT);
        FillRect(be_d, &r, h);
        printf(" trans=");
        be_rows(0, 0, 9, 9);
        SetBrushOrgEx(be_d, 3, 2, NULL);
        be_clear();
        FillRect(be_d, &r, h);
        printf(" org=");
        be_rows(0, 0, 9, 9);
        SetBrushOrgEx(be_d, 0, 0, NULL);
        SetBkMode(be_d, OPAQUE);
        DeleteObject(h);
    }
    printf("Window/be_hatch_bad\t");
    for (i = -1; i < 54; i++) {
        HBRUSH h;
        if (i >= 0 && i < 6) continue;
        SetLastError(57005);
        h = CreateHatchBrush(i, RGB(0, 0, 0));
        if (h || GetLastError() != 57005) printf("%d:%d,%lu ", i, h != NULL, (unsigned long)GetLastError());
        if (h) DeleteObject(h);
    }
    printf("\n");

    /* DIB 图案画刷：8×8 的 24 位、1 位带颜色表的、DIB_PAL_COLORS 认不得的 */
    {
        struct { BITMAPINFOHEADER h; RGBQUAD c[2]; BYTE bits[8 * 24]; } p;
        HBRUSH b;
        LOGBRUSH lb;
        RECT r = {1, 1, 14, 12};
        int got;
        memset(&p, 0, sizeof p);
        p.h.biSize = sizeof p.h;
        p.h.biWidth = 8;
        p.h.biHeight = 8;
        p.h.biPlanes = 1;
        p.h.biBitCount = 1;
        p.c[0].rgbRed = 255;
        p.c[1].rgbBlue = 255;
        for (i = 0; i < 8; i++) p.bits[i * 4] = (BYTE)(0x81 | (0x10 >> (i & 3)));
        b = CreateDIBPatternBrushPt(&p, DIB_RGB_COLORS);
        got = GetObjectW(b, sizeof lb, &lb);
        be_clear();
        FillRect(be_d, &r, b);
        printf("Window/be_dibpattern\tmono=%d,%d:%u,%06lX ", b != NULL, got, lb.lbStyle, (unsigned long)lb.lbColor);
        be_rows(0, 0, 15, 13);
        DeleteObject(b);
        p.h.biBitCount = 24;
        {
            BYTE *at = (BYTE *)&p + sizeof p.h;
            for (i = 0; i < 8; i++)
                for (k = 0; k < 8; k++) {
                    at[i * 24 + k * 3] = k == i ? 255 : 0;
                    at[i * 24 + k * 3 + 1] = i == 0 ? 255 : 0;
                    at[i * 24 + k * 3 + 2] = 0;
                }
        }
        b = CreateDIBPatternBrushPt(&p, DIB_RGB_COLORS);
        be_clear();
        FillRect(be_d, &r, b);
        printf(" c24=%d ", b != NULL);
        be_rows(0, 0, 15, 13);
        DeleteObject(b);
        SetLastError(57005);
        b = CreateDIBPatternBrushPt(NULL, DIB_RGB_COLORS);
        printf(" null=%d,%lu\n", b != NULL, (unsigned long)GetLastError());
    }

    /* 多边形：两种填法、只有边、只有里面、粗笔；几点的答什么；一次几个的 */
    {
        POINT star[5] = {{10, 1}, {16, 18}, {1, 7}, {19, 7}, {4, 18}};
        POINT tri[3] = {{2, 2}, {18, 6}, {6, 17}};
        POINT two[2] = {{3, 3}, {12, 8}};
        POINT many[7] = {{1, 1}, {15, 1}, {8, 12}, {5, 3}, {20, 3}, {20, 15}, {5, 15}};
        INT counts[2] = {3, 4};
        INT bad[2] = {1, 4};
        POINT pos;
        HPEN red = CreatePen(PS_SOLID, 1, RGB(255, 0, 0)), thick = CreatePen(PS_SOLID, 3, RGB(255, 0, 0));
        HPEN dash = CreatePen(PS_DOT, 1, RGB(255, 0, 0));
        HBRUSH blue = CreateSolidBrush(RGB(0, 0, 255));
        BOOL ok, ok2, ok3;
        SelectObject(be_d, red);
        SelectObject(be_d, blue);
        MoveToEx(be_d, 7, 9, NULL);
        be_clear();
        ok = Polygon(be_d, star, 5);
        GetCurrentPositionEx(be_d, &pos);
        printf("Window/be_polygon_star\tok=%d pos=%ld,%ld alt=", ok, pos.x, pos.y);
        be_rows(0, 0, 21, 20);
        SetPolyFillMode(be_d, WINDING);
        be_clear();
        Polygon(be_d, star, 5);
        printf(" wind=");
        be_rows(0, 0, 21, 20);
        SetPolyFillMode(be_d, ALTERNATE);
        printf("\n");
        be_clear();
        Polygon(be_d, tri, 3);
        printf("Window/be_polygon_tri\tboth=");
        be_rows(0, 0, 20, 19);
        SelectObject(be_d, GetStockObject(NULL_PEN));
        be_clear();
        Polygon(be_d, tri, 3);
        printf(" fill=");
        be_rows(0, 0, 20, 19);
        SelectObject(be_d, red);
        SelectObject(be_d, GetStockObject(NULL_BRUSH));
        be_clear();
        Polygon(be_d, tri, 3);
        printf(" line=");
        be_rows(0, 0, 20, 19);
        SelectObject(be_d, dash);
        be_clear();
        Polygon(be_d, tri, 3);
        printf(" dot=");
        be_rows(0, 0, 20, 19);
        printf("\n");
        SelectObject(be_d, blue);
        SelectObject(be_d, thick);
        be_clear();
        Polygon(be_d, tri, 3);
        printf("Window/be_polygon_thick\t");
        be_rows(0, 0, 22, 21);
        printf("\n");
        SelectObject(be_d, red);
        be_clear();
        SetLastError(57005);
        ok = Polygon(be_d, two, 2);
        printf("Window/be_polygon_few\ttwo=%d,%lu ", ok, (unsigned long)GetLastError());
        be_rows(0, 0, 14, 10);
        be_clear();
        SetLastError(57005);
        ok = Polygon(be_d, two, 1);
        ok2 = GetLastError();
        ok3 = Polygon(be_d, two, 0);
        printf(" one=%d,%d zero=%d,%lu null=%d\n", ok, ok2, ok3, (unsigned long)GetLastError(), Polygon(be_d, NULL, 3));
        be_clear();
        ok = PolyPolygon(be_d, many, counts, 2);
        printf("Window/be_polypolygon\tok=%d ", ok);
        be_rows(0, 0, 22, 17);
        be_clear();
        SetLastError(57005);
        ok = PolyPolygon(be_d, many, bad, 2);
        printf(" bad=%d,%lu ", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = PolyPolygon(be_d, many, counts, 0);
        printf("zero=%d,%lu\n", ok, (unsigned long)GetLastError());
        SelectObject(be_d, old_pen);
        SelectObject(be_d, old_brush);
        DeleteObject(red);
        DeleteObject(thick);
        DeleteObject(dash);
        DeleteObject(blue);
    }

    /* 贝塞尔：几点的答什么、当前位置动不动 */
    {
        POINT b[7] = {{2, 20}, {8, 1}, {16, 1}, {22, 20}, {26, 36}, {38, 36}, {44, 8}};
        POINT p1, p2;
        BOOL ok[6];
        be_clear();
        MoveToEx(be_d, 1, 1, NULL);
        ok[0] = PolyBezier(be_d, b, 7);
        GetCurrentPositionEx(be_d, &p1);
        printf("Window/be_bezier\tok=%d pos=%ld,%ld ", ok[0], p1.x, p1.y);
        be_rows(0, 0, 48, 36);
        be_clear();
        ok[1] = PolyBezierTo(be_d, b, 3);
        GetCurrentPositionEx(be_d, &p2);
        printf(" to=%d pos=%ld,%ld ", ok[1], p2.x, p2.y);
        be_rows(0, 0, 18, 21);
        SetLastError(57005);
        ok[2] = PolyBezier(be_d, b, 3);
        ok[3] = PolyBezier(be_d, b, 1);
        ok[4] = PolyBezierTo(be_d, b, 2);
        ok[5] = PolyBezierTo(be_d, b, 0);
        printf(" bad=%d,%d,%d,%d,%lu\n", ok[2], ok[3], ok[4], ok[5], (unsigned long)GetLastError());
    }

    /* 渐变：横、竖、三角形；颜色怎么取；顶点给反的；号超了的；负的坐标裁掉 */
    {
        TRIVERTEX v[4] = {{0, 0, 0x0000, 0xff00, 0x8000, 0}, {8, 3, 0xff00, 0x0000, 0x8000, 0}, {3, 5, 0x1234, 0x5678, 0x9abc, 0}, {20, 9, 0xffff, 0x0000, 0x0100, 0}};
        GRADIENT_RECT g[2] = {{0, 1}, {2, 3}};
        GRADIENT_RECT back = {1, 0}, over = {0, 9};
        BOOL ok;
        be_clear();
        ok = GdiGradientFill(be_d, v, 4, g, 2, GRADIENT_FILL_RECT_H);
        printf("Window/be_gradient_h\tok=%d ", ok);
        be_colors(0, 0, 9, 1);
        printf(" ");
        be_colors(2, 5, 19, 0);
        printf(" row3=");
        be_colors(0, 3, 4, 0);
        printf(" row8=");
        be_colors(2, 8, 3, 0);
        printf(" row9=");
        be_colors(2, 9, 3, 0);
        printf("\n");
        be_clear();
        ok = GdiGradientFill(be_d, v, 4, g, 2, GRADIENT_FILL_RECT_V);
        printf("Window/be_gradient_v\tok=%d", ok);
        for (i = 0; i < 10; i++) printf(" %06lX,%06lX", (unsigned long)(be_px[i * BE_W + 1] & 0xffffff), (unsigned long)(be_px[i * BE_W + 10] & 0xffffff));
        printf("\n");
        be_clear();
        ok = GdiGradientFill(be_d, v, 4, &back, 1, GRADIENT_FILL_RECT_H);
        printf("Window/be_gradient_back\tok=%d ", ok);
        be_colors(0, 0, 9, 0);
        be_clear();
        ok = GdiGradientFill(be_d, v, 4, &back, 1, GRADIENT_FILL_RECT_V);
        GdiFlush();
        printf(" v=%d %06lX,%06lX,%06lX,%06lX", ok, (unsigned long)be_px[1] & 0xffffff, (unsigned long)be_px[BE_W + 1] & 0xffffff, (unsigned long)be_px[2 * BE_W + 1] & 0xffffff, (unsigned long)be_px[3 * BE_W + 1] & 0xffffff);
        SetLastError(57005);
        ok = GdiGradientFill(be_d, v, 4, &over, 1, GRADIENT_FILL_RECT_H);
        printf(" over=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiGradientFill(be_d, v, 4, g, 1, 7);
        printf(" mode=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiGradientFill(be_d, v, 4, g, 0, GRADIENT_FILL_RECT_H);
        printf(" none=%d,%lu\n", ok, (unsigned long)GetLastError());
        {
            TRIVERTEX t[3] = {{1, 1, 0xff00, 0, 0, 0}, {17, 3, 0, 0xff00, 0, 0}, {5, 14, 0, 0, 0xff00, 0}};
            GRADIENT_TRIANGLE gt = {0, 1, 2};
            be_clear();
            ok = GdiGradientFill(be_d, t, 3, &gt, 1, GRADIENT_FILL_TRIANGLE);
            printf("Window/be_gradient_tri\tok=%d ", ok);
            GdiFlush();
            for (i = 0; i < 16; i++) {
                int first = -1, last = -1;
                for (k = 0; k < 20; k++)
                    if ((be_px[i * BE_W + k] & 0xffffff) != 0xffffff) {
                        if (first < 0) first = k;
                        last = k;
                    }
                if (first < 0) printf(" -");
                else printf(" %d-%d:%06lX,%06lX", first, last, (unsigned long)(be_px[i * BE_W + first] & 0xffffff), (unsigned long)(be_px[i * BE_W + last] & 0xffffff));
            }
            printf("\n");
        }
        {
            TRIVERTEX w[2] = {{-8, 1, 0, 0, 0, 0}, {8, 3, 0xff00, 0xff00, 0xff00, 0}};
            GRADIENT_RECT one = {0, 1};
            be_clear();
            ok = GdiGradientFill(be_d, w, 2, &one, 1, GRADIENT_FILL_RECT_H);
            printf("Window/be_gradient_clip\tok=%d ", ok);
            be_colors(0, 1, 9, 1);
            printf("\n");
        }
    }

    /* 半透明拷贝：整张一个透明度、每点自己的、两样一起；目标的最高字节；放大；来源超出、负的宽；不是 32 位的来源要每点的 */
    {
        HDC s = CreateCompatibleDC(be_d);
        DWORD *sp;
        HBITMAP sb = be_dib(s, 8, -4, 32, (void **)&sp);
        HBITMAP b24;
        void *p24;
        HGDIOBJ was = SelectObject(s, sb);
        BLENDFUNCTION f = {AC_SRC_OVER, 0, 128, 0}, a = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA}, both = {AC_SRC_OVER, 0, 100, AC_SRC_ALPHA};
        BLENDFUNCTION badop = {1, 0, 128, 0}, badflag = {AC_SRC_OVER, 5, 128, 0}, badfmt = {AC_SRC_OVER, 0, 128, 2};
        static const DWORD src[8] = {0x00000000, 0xff0000ff, 0x80008000, 0x40402010, 0x80ffffff, 0x00ffffff, 0xff123456, 0x01010101};
        static const DWORD dst[8] = {0x00ffffff, 0xff336699, 0x80336699, 0x00336699, 0x10203040, 0x80402010, 0xff000000, 0x00808080};
        BOOL ok;
        GdiFlush();
        for (i = 0; i < 32; i++) sp[i] = src[i % 8];
#define BE_DST() do { be_clear(); for (i = 0; i < 8; i++) be_px[i] = dst[i]; for (i = 0; i < 8; i++) be_px[BE_W + i] = dst[i]; } while (0)
        BE_DST();
        ok = GdiAlphaBlend(be_d, 0, 0, 8, 1, s, 0, 0, 8, 1, f);
        printf("Window/be_alpha_const\tok=%d ", ok);
        be_colors(0, 0, 9, 1);
        printf(" next=");
        be_colors(0, 1, 2, 1);
        printf("\n");
        for (k = 0; k < 256; k += 51) {
            BLENDFUNCTION fk = {AC_SRC_OVER, 0, (BYTE)(k == 0 ? 1 : k == 255 ? 254 : k), 0};
            BE_DST();
            ok = GdiAlphaBlend(be_d, 0, 0, 8, 1, s, 0, 0, 8, 1, fk);
            printf("Window/be_alpha_const_%d\tok=%d ", k, ok);
            be_colors(0, 0, 8, 1);
            printf("\n");
        }
        BE_DST();
        ok = GdiAlphaBlend(be_d, 0, 0, 8, 1, s, 0, 0, 8, 1, a);
        printf("Window/be_alpha_pixel\tok=%d ", ok);
        be_colors(0, 0, 8, 1);
        BE_DST();
        ok = GdiAlphaBlend(be_d, 0, 0, 8, 1, s, 0, 0, 8, 1, both);
        printf(" both=%d ", ok);
        be_colors(0, 0, 8, 1);
        printf("\n");
        BE_DST();
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 0, 0, 8, 1, s, 4, 0, 8, 1, f);
        printf("Window/be_alpha_bad\tpast=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 0, 0, 8, 1, s, -1, 0, 8, 1, f);
        printf(" before=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 7, 0, -8, 1, s, 0, 0, 8, 1, f);
        printf(" negdst=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 0, 0, 8, 1, s, 8, 0, -8, 1, f);
        printf(" negsrc=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 0, 0, 8, 1, s, 0, 0, 8, 1, badop);
        printf(" op=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 0, 0, 8, 1, s, 0, 0, 8, 1, badflag);
        printf(" flag=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 0, 0, 8, 1, s, 0, 0, 8, 1, badfmt);
        printf(" fmt=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 0, 0, 0, 1, s, 0, 0, 8, 1, f);
        printf(" empty=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 0, 0, 8, 1, NULL, 0, 0, 8, 1, f);
        printf(" nosrc=%d,%lu\n", ok, (unsigned long)GetLastError());
        be_clear();
        f.SourceConstantAlpha = 255;
        ok = GdiAlphaBlend(be_d, 1, 1, 16, 4, s, 0, 0, 8, 2, f);
        printf("Window/be_alpha_stretch\tup=%d ", ok);
        be_colors(0, 2, 18, 1);
        be_clear();
        ok = GdiAlphaBlend(be_d, 1, 1, 12, 2, s, 0, 0, 8, 2, f);
        printf(" half=%d ", ok);
        be_colors(0, 1, 14, 0);
        be_clear();
        ok = GdiAlphaBlend(be_d, 1, 1, 4, 1, s, 0, 0, 8, 2, f);
        printf(" down=%d ", ok);
        be_colors(0, 1, 6, 0);
        printf("\n");
        /* 一张图自己拷自己（重叠）：文档说同一个面上两块重叠的答失败 */
        be_clear();
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 1, 1, 8, 2, be_d, 0, 0, 8, 2, f);
        printf("Window/be_alpha_self\toverlap=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 20, 1, 8, 2, be_d, 0, 0, 8, 2, f);
        printf(" apart=%d,%lu\n", ok, (unsigned long)GetLastError());
        b24 = be_dib(s, 8, -4, 24, &p24);
        SelectObject(s, b24);
        SetPixel(s, 0, 0, RGB(10, 20, 30));
        BE_DST();
        SetLastError(57005);
        ok = GdiAlphaBlend(be_d, 0, 0, 2, 1, s, 0, 0, 2, 1, a);
        printf("Window/be_alpha_24\tpixel=%d,%lu ", ok, (unsigned long)GetLastError());
        be_colors(0, 0, 2, 1);
        BE_DST();
        f.SourceConstantAlpha = 128;
        ok = GdiAlphaBlend(be_d, 0, 0, 2, 1, s, 0, 0, 2, 1, f);
        printf(" const=%d ", ok);
        be_colors(0, 0, 2, 1);
        BE_DST();
        GdiFlush();
        SelectObject(s, sb);
        {
            /* 画到 24 位上 */
            HDC t = CreateCompatibleDC(be_d);
            HGDIOBJ twas = SelectObject(t, b24);
            SelectObject(s, sb);
            PatBlt(t, 0, 0, 8, 4, WHITENESS);
            ok = GdiAlphaBlend(t, 0, 0, 8, 1, s, 0, 0, 8, 1, a);
            printf(" to24=%d", ok);
            for (i = 0; i < 8; i++) printf("%s%06lX", i ? "," : " ", (unsigned long)GetPixel(t, i, 0));
            SelectObject(t, twas);
            DeleteDC(t);
        }
        printf("\n");

        /* 抠掉一种颜色的拷贝：最高字节不管、放大、超出来源的、反的宽、单色来源 */
        SelectObject(s, sb);
        BE_DST();
        ok = GdiTransparentBlt(be_d, 0, 0, 8, 1, s, 0, 0, 8, 1, RGB(255, 255, 255));
        printf("Window/be_transparent\tok=%d ", ok);
        be_colors(0, 0, 9, 1);
        BE_DST();
        ok = GdiTransparentBlt(be_d, 1, 0, 16, 2, s, 0, 0, 8, 1, 0x80000000 | RGB(0, 0, 0));
        printf(" up=%d ", ok);
        be_colors(0, 1, 18, 1);
        BE_DST();
        SetLastError(57005);
        ok = GdiTransparentBlt(be_d, 0, 0, 8, 1, s, 4, 0, 8, 1, RGB(255, 255, 255));
        printf(" past=%d,%lu ", ok, (unsigned long)GetLastError());
        be_colors(0, 0, 8, 1);
        SetLastError(57005);
        ok = GdiTransparentBlt(be_d, 8, 0, -8, 1, s, 0, 0, 8, 1, RGB(255, 255, 255));
        printf(" neg=%d,%lu", ok, (unsigned long)GetLastError());
        SetLastError(57005);
        ok = GdiTransparentBlt(be_d, 0, 0, 8, 1, s, 0, 0, 8, 0, RGB(255, 255, 255));
        printf(" empty=%d,%lu\n", ok, (unsigned long)GetLastError());
        BE_DST();
        ok = GdiTransparentBlt(be_d, 0, 0, 4, 1, s, 0, 0, 8, 1, RGB(255, 255, 255));
        printf("Window/be_transparent_down\tok=%d ", ok);
        be_colors(0, 0, 5, 1);
        SetStretchBltMode(be_d, HALFTONE);
        BE_DST();
        ok = GdiTransparentBlt(be_d, 0, 0, 4, 1, s, 0, 0, 8, 1, RGB(255, 255, 255));
        printf(" halftone=%d ", ok);
        be_colors(0, 0, 5, 1);
        SetStretchBltMode(be_d, BLACKONWHITE);
        printf("\n");

        /* 带掩码的拷贝：掩码 1 的照前景那种、0 的照背景那种；掩码不够大、不给掩码、不是单色的 */
        {
            static const BYTE bits[] = {0xaa, 0, 0xf0, 0, 0xff, 0, 0x00, 0};
            HBITMAP mask = CreateBitmap(8, 4, 1, 1, bits);
            HBITMAP color = CreateCompatibleBitmap(scr, 8, 4);
            SelectObject(be_d, GetStockObject(LTGRAY_BRUSH));
            BE_DST();
            ok = MaskBlt(be_d, 0, 0, 8, 2, s, 0, 0, mask, 0, 0, MAKEROP4(SRCCOPY, BLACKNESS));
            printf("Window/be_maskblt\tok=%d ", ok);
            be_colors(0, 0, 9, 1);
            printf(" ");
            be_colors(0, 1, 9, 1);
            BE_DST();
            ok = MaskBlt(be_d, 0, 0, 8, 1, s, 0, 0, mask, 0, 0, MAKEROP4(SRCAND, PATCOPY));
            printf(" and=%d ", ok);
            be_colors(0, 0, 8, 1);
            BE_DST();
            ok = MaskBlt(be_d, 0, 0, 8, 1, s, 0, 0, NULL, 0, 0, MAKEROP4(BLACKNESS, SRCCOPY));
            printf(" nomask=%d ", ok);
            be_colors(0, 0, 8, 1);
            BE_DST();
            SetLastError(57005);
            ok = MaskBlt(be_d, 0, 0, 8, 1, s, 0, 0, mask, 1, 0, MAKEROP4(SRCCOPY, BLACKNESS));
            printf(" small=%d,%lu ", ok, (unsigned long)GetLastError());
            be_colors(0, 0, 8, 1);
            SetLastError(57005);
            ok = MaskBlt(be_d, 0, 0, 8, 1, s, 0, 0, color, 0, 0, MAKEROP4(SRCCOPY, BLACKNESS));
            printf(" color=%d,%lu\n", ok, (unsigned long)GetLastError());
            SelectObject(be_d, old_brush);

            /* 拷进平行四边形 */
            {
                POINT same[3] = {{1, 1}, {9, 1}, {1, 5}}, turn[3] = {{12, 1}, {12, 9}, {8, 1}}, flip[3] = {{9, 1}, {1, 1}, {9, 5}};
                POINT skew[3] = {{1, 1}, {9, 3}, {3, 9}};
                be_clear();
                ok = PlgBlt(be_d, same, s, 0, 0, 8, 4, NULL, 0, 0);
                printf("Window/be_plgblt\tsame=%d ", ok);
                be_colors(0, 1, 10, 0);
                printf(" ");
                be_colors(0, 5, 3, 0);
                be_clear();
                ok = PlgBlt(be_d, same, s, 0, 0, 8, 4, mask, 0, 0);
                printf(" mask=%d ", ok);
                be_colors(0, 1, 10, 0);
                be_clear();
                ok = PlgBlt(be_d, turn, s, 0, 0, 8, 4, NULL, 0, 0);
                printf(" turn=%d", ok);
                GdiFlush();
                for (i = 0; i < 10; i++) printf(" %06lX", (unsigned long)(be_px[i * BE_W + 10] & 0xffffff));
                be_clear();
                ok = PlgBlt(be_d, flip, s, 0, 0, 8, 4, NULL, 0, 0);
                printf(" flip=%d ", ok);
                be_colors(0, 1, 11, 0);
                printf("\n");
                PatBlt(s, 0, 0, 8, 4, BLACKNESS);
                be_clear();
                ok = PlgBlt(be_d, skew, s, 0, 0, 8, 4, NULL, 0, 0);
                printf("Window/be_plgblt_skew\tok=%d ", ok);
                be_rows(0, 0, 13, 12);
                SetLastError(57005);
                ok = PlgBlt(be_d, skew, s, 0, 0, 8, 4, color, 0, 0);
                printf(" color=%d,%lu", ok, (unsigned long)GetLastError());
                SetLastError(57005);
                ok = PlgBlt(be_d, NULL, s, 0, 0, 8, 4, NULL, 0, 0);
                printf(" null=%d,%lu\n", ok, (unsigned long)GetLastError());
            }
            DeleteObject(mask);
            DeleteObject(color);
        }
        SelectObject(s, was);
        DeleteObject(sb);
        DeleteObject(b24);
        DeleteDC(s);
    }

    /* 灌色：到边为止、同一种颜色的一片；起点在边上、在外面；换成图案画刷 */
    {
        HBRUSH blue = CreateSolidBrush(RGB(0, 0, 255)), cross = CreateHatchBrush(HS_CROSS, RGB(255, 0, 0));
        BOOL ok;
        DWORD e;
        SelectObject(be_d, blue);
        be_clear();
        SelectObject(be_d, GetStockObject(NULL_BRUSH));
        Rectangle(be_d, 2, 2, 14, 11);
        Rectangle(be_d, 5, 5, 9, 8);
        be_px[2 * BE_W + 7] = 0xffffff;
        SelectObject(be_d, blue);
        ok = ExtFloodFill(be_d, 3, 3, RGB(0, 0, 0), FLOODFILLBORDER);
        printf("Window/be_flood\tborder=%d ", ok);
        be_rows(0, 0, 18, 13);
        ok = ExtFloodFill(be_d, 6, 6, RGB(255, 255, 255), FLOODFILLSURFACE);
        printf(" surface=%d ", ok);
        be_rows(4, 4, 6, 5);
        SetLastError(57005);
        ok = ExtFloodFill(be_d, 6, 6, RGB(255, 255, 255), FLOODFILLSURFACE);
        e = GetLastError();
        printf(" again=%d,%lu", ok, (unsigned long)e);
        SetLastError(57005);
        ok = ExtFloodFill(be_d, 5, 5, RGB(0, 0, 0), FLOODFILLBORDER);
        e = GetLastError();
        printf(" onborder=%d,%lu", ok, (unsigned long)e);
        SetLastError(57005);
        ok = ExtFloodFill(be_d, -5, 5, RGB(0, 0, 0), FLOODFILLBORDER);
        e = GetLastError();
        printf(" outside=%d,%lu ", ok, (unsigned long)e);
        SelectObject(be_d, cross);
        SetBkMode(be_d, TRANSPARENT);
        ok = ExtFloodFill(be_d, 3, 3, RGB(0, 0, 255), FLOODFILLSURFACE);
        SetBkMode(be_d, OPAQUE);
        printf(" hatch=%d ", ok);
        be_rows(0, 0, 18, 13);
        printf("\n");
        SelectObject(be_d, old_brush);
        DeleteObject(blue);
        DeleteObject(cross);
    }

    DeleteDC(be_d);
    DeleteObject(be_bm);
    ReleaseDC(NULL, scr);
}
