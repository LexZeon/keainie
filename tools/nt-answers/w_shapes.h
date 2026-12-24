/* SPDX-License-Identifier: MIT
 * 椭圆、圆角矩形、弧、弦、饼、PolyDraw、AngleArc（v5-93；文档「Ellipse」「RoundRect」「Arc」「ArcTo」「Chord」「Pie」「PolyDraw」
 * 「AngleArc」「SetArcDirection」「SetBkMode」「SetROP2」「SetMapMode」「SetWorldTransform」）：又描边又填的、粗笔的、虚线的、
 * 阴影线画刷透明时的、异或的、反着给的，坐标放大、转过的，一样样问真 Windows 画在哪几点。
 * 用 w_blend.h 的那块 32 位位图和 be_rows（# 黑、. 白、r 红、b 蓝、y 黄）。
 * window.c 在 main 前、w_blend.h 后包含这个文件。 */

static void sh_pic(const char *name, BOOL ok, int w, int h)
{
    POINT p;
    GetCurrentPositionEx(be_d, &p);
    printf(" %s=%d,%lu@%ld,%ld ", name, ok, (unsigned long)GetLastError(), p.x, p.y);
    be_rows(0, 0, w, h);
}
#define SH(name, w, h, call) (be_clear(), MoveToEx(be_d, 2, 2, NULL), SetLastError(57005), sh_pic(name, call, w, h))

static void probe_shapes(void)
{
    HPEN red, thick, five, dash, inside, fat, null = GetStockObject(NULL_PEN);
    HBRUSH blue, hatch;
    HGDIOBJ old_pen, old_brush;
    int i;

    be_d = CreateCompatibleDC(NULL);
    be_bm = be_dib(be_d, BE_W, -BE_H, 32, (void **)&be_px);
    if (!be_bm) return;
    SelectObject(be_d, be_bm);
    SetBkColor(be_d, RGB(255, 255, 0));
    red = CreatePen(PS_SOLID, 1, RGB(255, 0, 0));
    thick = CreatePen(PS_SOLID, 3, RGB(255, 0, 0));
    fat = CreatePen(PS_SOLID, 4, RGB(255, 0, 0));
    five = CreatePen(PS_SOLID, 5, RGB(255, 0, 0));
    dash = CreatePen(PS_DASH, 1, RGB(255, 0, 0));
    inside = CreatePen(PS_INSIDEFRAME, 4, RGB(255, 0, 0));
    blue = CreateSolidBrush(RGB(0, 0, 255));
    hatch = CreateHatchBrush(HS_DIAGCROSS, RGB(0, 0, 0));
    old_pen = SelectObject(be_d, red);
    old_brush = SelectObject(be_d, blue);

    printf("Window/sh_both\t");
    SH("ell", 26, 20, Ellipse(be_d, 1, 1, 24, 18));
    SH("small", 9, 9, Ellipse(be_d, 1, 1, 7, 8));
    SH("round", 26, 20, RoundRect(be_d, 1, 1, 24, 18, 10, 8));
    SH("chord", 26, 20, Chord(be_d, 1, 1, 24, 18, 25, 4, 2, 18));
    SH("pie", 26, 20, Pie(be_d, 1, 1, 24, 18, 25, 4, 2, 18));
    printf("\nWindow/sh_edges\t");
    SH("back", 14, 12, Ellipse(be_d, 12, 10, 1, 1));
    SH("empty", 6, 6, Ellipse(be_d, 1, 1, 1, 5));
    SH("one", 6, 6, Ellipse(be_d, 1, 1, 2, 5));
    SH("two", 6, 6, Ellipse(be_d, 1, 1, 3, 5));
    SH("thin", 14, 6, Ellipse(be_d, 1, 1, 12, 3));
    SH("rnone", 6, 6, RoundRect(be_d, 1, 1, 1, 5, 2, 2));
    SH("rback", 14, 12, RoundRect(be_d, 12, 10, 1, 1, 5, 5));
    SH("rneg", 14, 12, RoundRect(be_d, 1, 1, 12, 10, -5, -5));
    SH("rzero", 14, 12, RoundRect(be_d, 1, 1, 12, 10, 0, 5));
    SH("aempty", 6, 6, Arc(be_d, 1, 1, 1, 5, 0, 0, 5, 5));
    SH("asame", 14, 12, Arc(be_d, 1, 1, 12, 10, 12, 3, 12, 3));
    SH("amid", 14, 12, Arc(be_d, 1, 1, 13, 11, 7, 6, 7, 0));
    SH("cempty", 6, 6, Chord(be_d, 1, 1, 5, 1, 0, 0, 5, 5));
    printf("\nWindow/sh_thick\t");
    SelectObject(be_d, thick);
    SH("ell3", 28, 22, Ellipse(be_d, 3, 3, 24, 18));
    SH("round3", 28, 22, RoundRect(be_d, 3, 3, 24, 18, 10, 8));
    SH("arc3", 28, 22, Arc(be_d, 3, 3, 24, 18, 25, 4, 2, 18));
    SH("pie3", 28, 22, Pie(be_d, 3, 3, 24, 18, 25, 4, 2, 18));
    SelectObject(be_d, fat);
    SH("ell4", 28, 22, Ellipse(be_d, 3, 3, 24, 18));
    SelectObject(be_d, five);
    SH("ell5", 30, 24, Ellipse(be_d, 4, 4, 25, 19));
    SH("tiny5", 14, 14, Ellipse(be_d, 4, 4, 8, 8));
    SelectObject(be_d, inside);
    SH("in4", 28, 22, Ellipse(be_d, 3, 3, 24, 18));
    SH("rin4", 28, 22, RoundRect(be_d, 3, 3, 24, 18, 10, 8));
    printf("\nWindow/sh_dash\t");
    SelectObject(be_d, dash);
    SH("ell", 32, 24, Ellipse(be_d, 1, 1, 30, 22));
    SH("round", 32, 24, RoundRect(be_d, 1, 1, 30, 22, 10, 10));
    SH("arc", 32, 24, Arc(be_d, 1, 1, 30, 22, 31, 4, 2, 23));
    SelectObject(be_d, GetStockObject(NULL_BRUSH));
    SetBkMode(be_d, TRANSPARENT);
    SH("clear", 32, 24, Ellipse(be_d, 1, 1, 30, 22));
    SetBkMode(be_d, OPAQUE);

    /* 阴影线画刷：FillRect 不看背景模式（w_blend.h），形状里面看不看 */
    printf("\nWindow/sh_hatch\t");
    SelectObject(be_d, red);
    SelectObject(be_d, hatch);
    SH("rect", 14, 12, Rectangle(be_d, 1, 1, 13, 11));
    SetBkMode(be_d, TRANSPARENT);
    SH("trect", 14, 12, Rectangle(be_d, 1, 1, 13, 11));
    SH("tell", 14, 12, Ellipse(be_d, 1, 1, 13, 11));
    SelectObject(be_d, null);
    SH("tnull", 14, 12, Rectangle(be_d, 1, 1, 13, 11));
    SH("tpat", 14, 12, PatBlt(be_d, 1, 1, 12, 10, PATCOPY));
    {
        HRGN g = CreateRectRgn(1, 1, 13, 11);
        SH("trgn", 14, 12, PaintRgn(be_d, g));
        DeleteObject(g);
    }
    SetBkMode(be_d, OPAQUE);
    SH("pnull", 14, 12, Rectangle(be_d, 1, 1, 13, 11));

    printf("\nWindow/sh_rop\t");
    SelectObject(be_d, red);
    SelectObject(be_d, blue);
    SetROP2(be_d, R2_XORPEN);
    SH("ell", 14, 12, Ellipse(be_d, 1, 1, 13, 11));
    SetROP2(be_d, R2_NOT);
    SH("not", 14, 12, Ellipse(be_d, 1, 1, 13, 11));
    SetROP2(be_d, R2_NOP);
    SH("nop", 6, 6, Ellipse(be_d, 1, 1, 5, 5));
    SetROP2(be_d, R2_COPYPEN);

    /* PolyDraw、AngleArc、ArcTo：接着当前位置，画完挪到哪；种类不对的 */
    {
        POINT p[6] = {{4, 4}, {20, 4}, {24, 10}, {20, 18}, {8, 18}, {4, 10}};
        BYTE a[6] = {PT_MOVETO, PT_LINETO, PT_BEZIERTO, PT_BEZIERTO, PT_BEZIERTO, PT_LINETO | PT_CLOSEFIGURE};
        BYTE bad[6] = {PT_MOVETO, PT_LINETO, PT_BEZIERTO, PT_BEZIERTO, PT_LINETO, PT_LINETO};
        BYTE first[6] = {PT_LINETO, PT_LINETO, PT_LINETO, PT_LINETO | PT_CLOSEFIGURE, PT_LINETO, PT_MOVETO};
        BYTE odd[6] = {PT_MOVETO, PT_LINETO, 9, PT_LINETO, PT_LINETO, PT_LINETO};
        printf("\nWindow/sh_polydraw\t");
        SH("ok", 28, 22, PolyDraw(be_d, p, a, 6));
        SH("bad", 28, 22, PolyDraw(be_d, p, bad, 6));
        SH("first", 28, 22, PolyDraw(be_d, p, first, 6));
        SH("odd", 28, 22, PolyDraw(be_d, p, odd, 6));
        SH("zero", 6, 6, PolyDraw(be_d, p, a, 0));
    }
    printf("\nWindow/sh_anglearc\t");
    SH("quarter", 24, 24, AngleArc(be_d, 12, 12, 9, 0.0f, 90.0f));
    SH("part", 24, 24, AngleArc(be_d, 12, 12, 9, 30.0f, 100.0f));
    SH("neg", 24, 24, AngleArc(be_d, 12, 12, 9, 30.0f, -100.0f));
    SH("full", 24, 24, AngleArc(be_d, 12, 12, 9, 45.0f, 360.0f));
    SH("more", 24, 24, AngleArc(be_d, 12, 12, 9, 45.0f, 500.0f));
    SH("zero", 24, 24, AngleArc(be_d, 12, 12, 0, 45.0f, 90.0f));
    SH("none", 24, 24, AngleArc(be_d, 12, 12, 9, 45.0f, 0.0f));
    SetArcDirection(be_d, AD_CLOCKWISE);
    SH("cw", 24, 24, AngleArc(be_d, 12, 12, 9, 0.0f, 90.0f));
    SH("arcto", 24, 24, ArcTo(be_d, 1, 1, 22, 20, 22, 10, 10, 1));
    SH("pie", 24, 24, Pie(be_d, 1, 1, 22, 20, 22, 10, 10, 1));
    SetArcDirection(be_d, AD_COUNTERCLOCKWISE);
    SH("arcto2", 24, 24, ArcTo(be_d, 1, 1, 22, 20, 22, 10, 10, 1));

    /* 坐标放大、反过来、转过的 */
    for (i = 0; i < 5; i++) {
        static const char *const names[] = {"twice", "half", "up", "advanced", "turned"};
        RECT r = {2, 2, 7, 6};
        POINT line[3] = {{1, 1}, {10, 3}, {4, 8}};
        XFORM x = {1, 0, 0, 1, 0, 0};
        SetMapMode(be_d, MM_ANISOTROPIC);
        SetWindowExtEx(be_d, i == 1 ? 2 : 1, i == 1 ? 2 : 1, NULL);
        SetViewportExtEx(be_d, i == 0 ? 2 : 1, i == 0 ? 2 : i == 2 ? -1 : 1, NULL);
        SetViewportOrgEx(be_d, 0, i == 2 ? 14 : 0, NULL);
        if (i >= 3) {
            SetMapMode(be_d, MM_TEXT);
            SetViewportOrgEx(be_d, 0, 0, NULL);
            SetGraphicsMode(be_d, GM_ADVANCED);
            if (i == 3) x.eM11 = x.eM22 = 1.5f;
            else x.eM11 = 0.8f, x.eM12 = 0.6f, x.eM21 = -0.6f, x.eM22 = 0.8f, x.eDx = 9.0f;
            SetWorldTransform(be_d, &x);
        }
        SelectObject(be_d, red);
        SelectObject(be_d, blue);
        printf("\nWindow/sh_map_%s\t", names[i]);
        SH("rect", 22, 18, Rectangle(be_d, 2, 2, 9, 7));
        SH("ell", 22, 18, Ellipse(be_d, 2, 2, 9, 7));
        SH("poly", 22, 18, Polygon(be_d, line, 3));
        SH("line", 22, 18, LineTo(be_d, 9, 6));
        SH("fill", 22, 18, FillRect(be_d, &r, blue) != 0);
        SH("pat", 22, 18, PatBlt(be_d, 2, 2, 5, 4, PATCOPY));
        SelectObject(be_d, thick);
        SH("wide", 22, 18, LineTo(be_d, 7, 7));
        SelectObject(be_d, null);
        SH("null", 22, 18, Rectangle(be_d, 2, 2, 9, 7));
        SH("arc", 22, 18, Pie(be_d, 2, 2, 9, 8, 9, 3, 3, 8));
        {
            /* 拷贝也照放大的画 */
            HDC m = CreateCompatibleDC(be_d);
            HBITMAP b = CreateBitmap(4, 3, 1, 32, NULL);
            HGDIOBJ was = SelectObject(m, b);
            BOOL ok;
            HRGN g;
            RECT box;
            PatBlt(m, 0, 0, 4, 3, BLACKNESS);
            SetPixel(m, 1, 1, RGB(255, 0, 0));
            SetPixel(m, 3, 0, RGB(0, 0, 255));
            SH("blt", 22, 18, BitBlt(be_d, 2, 2, 4, 3, m, 0, 0, SRCCOPY));
            SH("stretch", 22, 18, StretchBlt(be_d, 2, 2, 8, 6, m, 0, 0, 4, 3, SRCCOPY));
            SelectObject(m, was);
            DeleteObject(b);
            DeleteDC(m);
            /* 裁剪、区域、点 */
            be_clear();
            ok = IntersectClipRect(be_d, 2, 2, 6, 5);
            GetClipBox(be_d, &box);
            printf(" clip=%d:%ld,%ld,%ld,%ld", ok, box.left, box.top, box.right, box.bottom);
            g = CreateRectRgn(0, 0, 0, 0);
            GetClipRgn(be_d, g);
            GetRgnBox(g, &box);
            printf(":%ld,%ld,%ld,%ld", box.left, box.top, box.right, box.bottom);
            SelectClipRgn(be_d, NULL);
            SetRectRgn(g, 2, 2, 6, 5);
            SH("rgn", 22, 18, FillRgn(be_d, g, blue));
            DeleteObject(g);
            SH("dot", 22, 18, SetPixel(be_d, 3, 3, RGB(255, 0, 0)) != CLR_INVALID);
        }
    }
    {
        XFORM x = {1, 0, 0, 1, 0, 0};
        SetGraphicsMode(be_d, GM_ADVANCED);
        SetWorldTransform(be_d, &x);
        SelectObject(be_d, red);
        SelectObject(be_d, blue);
        printf("\nWindow/sh_advanced\t");
        SH("rect", 12, 10, Rectangle(be_d, 2, 2, 9, 7));
        SH("ell", 12, 10, Ellipse(be_d, 2, 2, 9, 7));
        SelectObject(be_d, null);
        SH("null", 12, 10, Rectangle(be_d, 2, 2, 9, 7));
        SetGraphicsMode(be_d, GM_COMPATIBLE);
    }
    printf("\n");
    SelectObject(be_d, old_pen);
    SelectObject(be_d, old_brush);
    DeleteObject(red);
    DeleteObject(thick);
    DeleteObject(fat);
    DeleteObject(five);
    DeleteObject(dash);
    DeleteObject(inside);
    DeleteObject(blue);
    DeleteObject(hatch);
    DeleteDC(be_d);
    DeleteObject(be_bm);
    be_bm = NULL;
}
