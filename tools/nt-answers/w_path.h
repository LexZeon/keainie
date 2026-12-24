/* SPDX-License-Identifier: MIT
 * DC 里记下的路径（文档「Paths」）：BeginPath 到 EndPath 之间画的不上屏、记成一条路，再填、描、变区域、裁。
 * 点的种类：6 是起头、2 是直线、4 是贝塞尔，加 1 是合上。最简单的几样在 w_dcs.h 的 dc_path_*，这里问别的。
 * window.c 在 main 前包含这个文件，调 probe_path()、probe_path_more()、probe_path_left()。只问公开接口。 */

static HDC pa_dc;

static void pa_points(const char *name)
{
    static POINT p[512]; static BYTE t[512]; int n = GetPath(pa_dc, p, t, 512), i;
    POINT at; GetCurrentPositionEx(pa_dc, &at);
    printf("Window/path_%s\tn=%d", name, n);
    for (i = 0; i < n; i++) printf("%c%ld,%ld/%d", i ? ' ' : ':', p[i].x, p[i].y, t[i]);
    printf(" at=%ld,%ld\n", at.x, at.y);
}

static unsigned long pa_hash(void)
{
    unsigned long h = 2166136261u; int x, y;
    for (y = 0; y < 60; y++) for (x = 0; x < 80; x++) h = (h ^ GetPixel(pa_dc, x, y)) * 16777619u;
    return h;
}
/* 画出来的：几个不是白的点，占的框，上中下三行（一行一个 64 位数） */
static void pa_shot(void)
{
    int x, y, n = 0; RECT r = {99, 99, -1, -1};
    for (y = 0; y < 60; y++) for (x = 0; x < 80; x++) if (GetPixel(pa_dc, x, y) != RGB(255, 255, 255)) {
        n++; if (x < r.left) r.left = x;
        if (x > r.right) r.right = x;
        if (y < r.top) r.top = y;
        if (y > r.bottom) r.bottom = y;
    }
    printf(" ink=%d box=%ld,%ld,%ld,%ld", n, r.left, r.top, r.right, r.bottom);
    for (y = 10; y < 60; y += 10) { unsigned long long bits = 0; for (x = 0; x < 64; x++) bits = bits << 1 | (GetPixel(pa_dc, x, y) != RGB(255, 255, 255)); printf(" %llx", bits); }
}
static void pa_white(void) { PatBlt(pa_dc, 0, 0, 80, 60, WHITENESS); }

static void pa_star(void)
{
    static const POINT p[] = {{40, 2}, {60, 55}, {4, 20}, {76, 20}, {16, 55}};
    BeginPath(pa_dc); Polygon(pa_dc, p, 5); EndPath(pa_dc);
}

static void probe_path(void)
{
    HDC s = GetDC(NULL); HBITMAP bm = CreateCompatibleBitmap(s, 80, 60); HGDIOBJ was; HFONT ft; HPEN pen; HBRUSH brush; RECT r; HRGN g; int i, a; XFORM x;
    POINT p[8]; BYTE t[8];
    pa_dc = CreateCompatibleDC(s); was = SelectObject(pa_dc, bm); pa_white();
#define PA(name, what) BeginPath(pa_dc); MoveToEx(pa_dc, 7, 9, NULL); what; EndPath(pa_dc); pa_points(name)
    PA("rect", Rectangle(pa_dc, 40, 30, 10, 5));
    PA("ellipse", Ellipse(pa_dc, 3, 3, 40, 30));
    PA("round", RoundRect(pa_dc, 3, 3, 40, 30, 10, 8));
    PA("arc", Arc(pa_dc, 3, 3, 40, 30, 50, 10, 0, 5));
    PA("arc_to", ArcTo(pa_dc, 3, 3, 40, 30, 50, 10, 0, 5); LineTo(pa_dc, 1, 1));
    PA("chord", Chord(pa_dc, 3, 3, 40, 30, 50, 10, 0, 5));
    PA("pie", Pie(pa_dc, 3, 3, 40, 30, 50, 10, 0, 5); LineTo(pa_dc, 1, 1));
    PA("angle", AngleArc(pa_dc, 30, 30, 15, 10.0f, 100.0f); LineTo(pa_dc, 1, 1));
    PA("lines", LineTo(pa_dc, 20, 9); LineTo(pa_dc, 20, 9); LineTo(pa_dc, 30, 12); MoveToEx(pa_dc, 30, 12, NULL); LineTo(pa_dc, 40, 40); MoveToEx(pa_dc, 1, 1, NULL); MoveToEx(pa_dc, 2, 2, NULL));
    PA("close_twice", LineTo(pa_dc, 20, 9); LineTo(pa_dc, 20, 30); CloseFigure(pa_dc); CloseFigure(pa_dc); LineTo(pa_dc, 5, 5); CloseFigure(pa_dc));
    PA("shape_between", LineTo(pa_dc, 20, 9); Rectangle(pa_dc, 1, 1, 5, 5); LineTo(pa_dc, 30, 30));
    p[0].x = 10; p[0].y = 5; p[1].x = 20; p[1].y = 25; p[2].x = 30; p[2].y = 1; p[3].x = 40; p[3].y = 20;
    PA("bezier", PolyBezier(pa_dc, p, 4); LineTo(pa_dc, 50, 50));
    PA("bezier_to", PolyBezierTo(pa_dc, p, 3); LineTo(pa_dc, 50, 50); PolylineTo(pa_dc, p, 2));
    PA("polyline", LineTo(pa_dc, 3, 3); Polyline(pa_dc, p, 3); LineTo(pa_dc, 50, 50));
    t[0] = PT_LINETO; t[1] = PT_MOVETO; t[2] = PT_LINETO; t[3] = PT_LINETO | PT_CLOSEFIGURE;
    PA("polydraw", LineTo(pa_dc, 3, 3); PolyDraw(pa_dc, p, t, 4); LineTo(pa_dc, 50, 50));
    t[0] = PT_MOVETO; t[1] = PT_BEZIERTO; t[2] = PT_BEZIERTO; t[3] = PT_BEZIERTO | PT_CLOSEFIGURE;
    PA("polydraw_curve", PolyDraw(pa_dc, p, t, 4); LineTo(pa_dc, 50, 50));
    PA("other_calls", PatBlt(pa_dc, 0, 0, 5, 5, BLACKNESS); SetPixel(pa_dc, 6, 6, 0); LineTo(pa_dc, 3, 3));
    printf("Window/path_drawn_inside\tpatblt=%lx pixel=%lx\n", GetPixel(pa_dc, 1, 1), GetPixel(pa_dc, 6, 6)); pa_white();
    SelectObject(pa_dc, GetStockObject(NULL_PEN)); PA("no_pen", Rectangle(pa_dc, 10, 5, 40, 30); Ellipse(pa_dc, 3, 3, 40, 30); Arc(pa_dc, 3, 3, 40, 30, 50, 10, 0, 5); LineTo(pa_dc, 1, 1)); SelectObject(pa_dc, GetStockObject(BLACK_PEN));
    pen = CreatePen(PS_INSIDEFRAME, 6, 0); SelectObject(pa_dc, pen); PA("inside_pen", Rectangle(pa_dc, 10, 5, 40, 30)); SelectObject(pa_dc, GetStockObject(BLACK_PEN)); DeleteObject(pen);
    SetGraphicsMode(pa_dc, GM_ADVANCED); PA("advanced", Rectangle(pa_dc, 10, 5, 40, 30); Ellipse(pa_dc, 3, 3, 40, 30));
    memset(&x, 0, sizeof x); x.eM11 = x.eM22 = 0.5f; x.eDx = 4; x.eDy = 2; SetWorldTransform(pa_dc, &x); PA("half", Rectangle(pa_dc, 10, 6, 40, 30); LineTo(pa_dc, 21, 21));
    x.eM11 = 0.6f; x.eM12 = 0.8f; x.eM21 = -0.8f; x.eM22 = 0.6f; x.eDx = 30; x.eDy = 0; SetWorldTransform(pa_dc, &x); PA("turned", Rectangle(pa_dc, 10, 5, 40, 30); LineTo(pa_dc, 20, 20));
    ModifyWorldTransform(pa_dc, NULL, MWT_IDENTITY); pa_points("turned_back"); SetGraphicsMode(pa_dc, GM_COMPATIBLE);
    /* 记下以后再换坐标 */
    BeginPath(pa_dc); LineTo(pa_dc, 20, 20); SetViewportOrgEx(pa_dc, 5, 5, NULL); LineTo(pa_dc, 20, 30); EndPath(pa_dc); pa_points("moved_origin"); SetViewportOrgEx(pa_dc, 0, 0, NULL); pa_points("origin_back");
    /* 字 */
    ft = CreateFontW(-24, 0, 0, 0, 400, 0, 0, 0, 0, OUT_TT_ONLY_PRECIS, 0, 0, 0, L"Arial"); SelectObject(pa_dc, ft);
    SetBkMode(pa_dc, TRANSPARENT); PA("text", TextOutW(pa_dc, 2, 2, L"IL", 2)); SetBkMode(pa_dc, OPAQUE); PA("text_opaque", TextOutW(pa_dc, 2, 2, L"I", 1));
    SetRect(&r, 1, 1, 30, 20); SetBkMode(pa_dc, TRANSPARENT); PA("text_rect", ExtTextOutW(pa_dc, 2, 2, ETO_OPAQUE | ETO_CLIPPED, &r, L"I", 1, NULL)); PA("text_empty", TextOutW(pa_dc, 2, 2, L" ", 1));
    SetTextAlign(pa_dc, TA_UPDATECP | TA_BASELINE); PA("text_cp", TextOutW(pa_dc, 0, 0, L"I", 1); LineTo(pa_dc, 60, 50)); SetTextAlign(pa_dc, 0);
    SelectObject(pa_dc, GetStockObject(SYSTEM_FONT)); DeleteObject(ft);
    /* 存、还 */
    BeginPath(pa_dc); MoveToEx(pa_dc, 5, 5, NULL); LineTo(pa_dc, 9, 9); a = SaveDC(pa_dc); LineTo(pa_dc, 20, 9); EndPath(pa_dc); pa_points("saved_ended"); a = RestoreDC(pa_dc, a);
    printf("Window/path_restored\trestore=%d get=%d", a, GetPath(pa_dc, NULL, NULL, 0)); LineTo(pa_dc, 30, 30); a = EndPath(pa_dc); printf(" end=%d\n", a); pa_points("restored_ended");
    pa_star(); a = SaveDC(pa_dc); FillPath(pa_dc); printf("Window/path_saved_filled\tgone=%d", GetPath(pa_dc, NULL, NULL, 0)); RestoreDC(pa_dc, a); printf(" back=%d\n", GetPath(pa_dc, NULL, NULL, 0)); pa_white();
    /* 画出来的 */
    brush = CreateSolidBrush(RGB(255, 0, 0));
    for (i = 0; i < 8; i++) {
        static const char *const names[] = {"star_fill", "star_fill_winding", "star_stroke", "star_both", "star_wide", "star_wide_fill", "star_xor", "star_clipped"};
        pen = CreatePen(PS_SOLID, i == 4 || i == 5 ? 5 : 1, 0); SelectObject(pa_dc, pen); SelectObject(pa_dc, brush); SetPolyFillMode(pa_dc, i == 1 ? WINDING : ALTERNATE);
        if (i == 6) SetROP2(pa_dc, R2_XORPEN);
        pa_white(); pa_star(); if (i == 7) IntersectClipRect(pa_dc, 20, 10, 50, 40);
        a = i == 2 || i == 4 ? StrokePath(pa_dc) : i == 3 || i == 5 ? StrokeAndFillPath(pa_dc) : FillPath(pa_dc);
        SelectClipRgn(pa_dc, NULL); SetROP2(pa_dc, R2_COPYPEN); printf("Window/path_%s\tok=%d after=%d hash=%lx", names[i], a, GetPath(pa_dc, NULL, NULL, 0), pa_hash()); pa_shot(); printf("\n");
        SelectObject(pa_dc, GetStockObject(BLACK_PEN)); DeleteObject(pen);
    }
    SetPolyFillMode(pa_dc, ALTERNATE);
    /* 变区域、裁 */
    pa_star(); g = PathToRegion(pa_dc); a = GetRgnBox(g, &r); printf("Window/path_region\tkind=%d box=%ld,%ld,%ld,%ld size=%lu after=%d", a, r.left, r.top, r.right, r.bottom, (unsigned long)GetRegionData(g, 0, NULL), GetPath(pa_dc, NULL, NULL, 0));
    pa_white(); FillRgn(pa_dc, g, brush); pa_shot(); printf("\n"); DeleteObject(g);
    pa_star(); a = SelectClipPath(pa_dc, RGN_COPY); printf("Window/path_clip\tok=%d after=%d", a, GetPath(pa_dc, NULL, NULL, 0)); pa_white(); PatBlt(pa_dc, 0, 0, 80, 60, BLACKNESS); SelectClipRgn(pa_dc, NULL); pa_shot(); printf("\n");
    BeginPath(pa_dc); LineTo(pa_dc, 50, 10); EndPath(pa_dc); a = SelectClipPath(pa_dc, RGN_COPY); printf("Window/path_clip_line\tok=%d kind=%d", a, GetClipBox(pa_dc, &r)); SelectClipRgn(pa_dc, NULL);
    BeginPath(pa_dc); EndPath(pa_dc); a = SelectClipPath(pa_dc, RGN_COPY); i = GetClipBox(pa_dc, &r); SelectClipRgn(pa_dc, NULL); printf(" empty=%d,%d", a, i); BeginPath(pa_dc); EndPath(pa_dc); SetLastError(0xdead); g = PathToRegion(pa_dc); printf(" region=%d,%lu\n", g != NULL, GetLastError()); if (g) DeleteObject(g);
    /* 不是 DC、窗口 DC */
    SetLastError(0xdead); a = BeginPath((HDC)0x1234); printf("Window/path_bad_dc\tbegin=%d,%lu", a, GetLastError()); SetLastError(0xdead); a = EndPath((HDC)0x1234); printf(" end=%d,%lu", a, GetLastError());
    SetLastError(0xdead); a = GetPath((HDC)0x1234, NULL, NULL, 0); printf(" get=%d,%lu", a, GetLastError()); SetLastError(0xdead); a = FillPath((HDC)0x1234); printf(" fill=%d,%lu", a, GetLastError()); SetLastError(0xdead); a = AbortPath((HDC)0x1234); printf(" abort=%d,%lu\n", a, GetLastError());
    SelectObject(pa_dc, was); DeleteDC(pa_dc); DeleteObject(bm); DeleteObject(brush); ReleaseDC(NULL, s);
}
/* 路径变区域时哪些点算里面：矩形、直线围的、椭圆、菱形各来一份；填出来的和区域、裁剪一样不一样 */
static void pm_region(const char *name)
{
    static char data[4096]; RGNDATA *d = (RGNDATA *)data; HRGN g; RECT r; int a, i; HBRUSH brush = GetStockObject(BLACK_BRUSH); HGDIOBJ old = SelectObject(pa_dc, brush); int s = SaveDC(pa_dc);
    pa_white(); a = FillPath(pa_dc); printf("Window/path_in_%s\tok=%d hash=%lx", name, a, pa_hash()); pa_shot(); RestoreDC(pa_dc, s);
    s = SaveDC(pa_dc); a = SelectClipPath(pa_dc, RGN_COPY); GetClipBox(pa_dc, &r); printf(" clip=%d:%ld,%ld,%ld,%ld", a, r.left, r.top, r.right, r.bottom); RestoreDC(pa_dc, s);
    g = PathToRegion(pa_dc); a = GetRegionData(g, sizeof data, d); printf(" rgn=%d:", a);
    if (a) for (i = 0; i < (int)d->rdh.nCount && i < 6; i++) { RECT *q = (RECT *)d->Buffer + i; printf("%s%ld,%ld,%ld,%ld", i ? " " : "", q->left, q->top, q->right, q->bottom); }
    if (a) printf("/%lu", d->rdh.nCount);
    printf("\n"); DeleteObject(g); SelectObject(pa_dc, old);
}

static void probe_path_more(void)
{
    HDC s = GetDC(NULL); HBITMAP bm = CreateCompatibleBitmap(s, 80, 60); HGDIOBJ was; HFONT ft; HPEN pen; RECT r; int i, a, b; WORD glyphs[4]; INT dx[4] = {20, 5, 9, 9};
    static const POINT box[] = {{20, 5}, {49, 5}, {49, 29}, {20, 29}}, diamond[] = {{30, 10}, {40, 20}, {30, 30}, {20, 20}}, slant[] = {{10, 5}, {40, 5}, {50, 25}, {20, 25}}, two[] = {{1, 1}, {9, 9}, {20, 1}, {20, 9}, {30, 9}};
    static const DWORD counts[] = {2, 3};
    pa_dc = CreateCompatibleDC(s); was = SelectObject(pa_dc, bm); pa_white(); SetBkMode(pa_dc, TRANSPARENT);
#define PR(name, what) BeginPath(pa_dc); what; EndPath(pa_dc); pm_region(name)
    PR("rect", Rectangle(pa_dc, 20, 5, 50, 30));
    PR("lines", MoveToEx(pa_dc, 20, 5, NULL); LineTo(pa_dc, 49, 5); LineTo(pa_dc, 49, 29); LineTo(pa_dc, 20, 29); CloseFigure(pa_dc));
    PR("open_lines", MoveToEx(pa_dc, 20, 5, NULL); LineTo(pa_dc, 49, 5); LineTo(pa_dc, 49, 29); LineTo(pa_dc, 20, 29));
    PR("polygon", Polygon(pa_dc, box, 4));
    PR("diamond", Polygon(pa_dc, diamond, 4));
    PR("slant", Polygon(pa_dc, slant, 4));
    PR("ellipse", Ellipse(pa_dc, 3, 3, 40, 30));
    PR("ellipse_even", Ellipse(pa_dc, 20, 10, 60, 38));
    PR("round", RoundRect(pa_dc, 3, 3, 40, 30, 10, 8));
    PR("rects", Rectangle(pa_dc, 20, 5, 50, 30); Rectangle(pa_dc, 30, 10, 40, 50));
    SelectObject(pa_dc, GetStockObject(NULL_PEN));
    PR("rect_no_pen", Rectangle(pa_dc, 20, 5, 50, 30)); PR("ellipse_no_pen", Ellipse(pa_dc, 3, 3, 40, 30));
    PA("round_no_pen", RoundRect(pa_dc, 3, 3, 40, 30, 10, 8)); PA("chord_no_pen", Chord(pa_dc, 3, 3, 40, 30, 50, 10, 0, 5));
    BeginPath(pa_dc); Rectangle(pa_dc, 20, 5, 50, 30); EndPath(pa_dc); pa_white(); a = StrokePath(pa_dc); printf("Window/path_stroke_no_pen\tok=%d after=%d", a, GetPath(pa_dc, NULL, NULL, 0)); pa_shot(); printf("\n");
    SelectObject(pa_dc, GetStockObject(BLACK_PEN)); SelectObject(pa_dc, GetStockObject(NULL_BRUSH));
    BeginPath(pa_dc); Rectangle(pa_dc, 20, 5, 50, 30); EndPath(pa_dc); pa_white(); a = FillPath(pa_dc); printf("Window/path_fill_no_brush\tok=%d after=%d", a, GetPath(pa_dc, NULL, NULL, 0)); pa_shot(); printf("\n");
    BeginPath(pa_dc); Rectangle(pa_dc, 20, 5, 50, 30); EndPath(pa_dc); pa_white(); a = StrokeAndFillPath(pa_dc); printf("Window/path_both_no_brush\tok=%d after=%d", a, GetPath(pa_dc, NULL, NULL, 0)); pa_shot(); printf("\n");
    SelectObject(pa_dc, GetStockObject(BLACK_BRUSH));
    SetGraphicsMode(pa_dc, GM_ADVANCED); PR("rect_advanced", Rectangle(pa_dc, 20, 5, 50, 30)); SetGraphicsMode(pa_dc, GM_COMPATIBLE);
    PA("rect_wide_pen", pen = CreatePen(PS_SOLID, 5, 0); SelectObject(pa_dc, pen); Rectangle(pa_dc, 10, 5, 40, 30)); SelectObject(pa_dc, GetStockObject(BLACK_PEN)); DeleteObject(pen);
    PA("empty_shapes", a = Rectangle(pa_dc, 10, 5, 10, 30); b = Ellipse(pa_dc, 10, 5, 40, 5); LineTo(pa_dc, 3, 3)); printf("Window/path_empty_shapes_ok\t%d,%d\n", a, b);
    PA("tiny_shapes", a = Rectangle(pa_dc, 10, 5, 11, 6); b = Ellipse(pa_dc, 20, 5, 21, 6)); printf("Window/path_tiny_shapes_ok\t%d,%d\n", a, b);
    PA("poly_polyline", PolyPolyline(pa_dc, two, counts, 2); LineTo(pa_dc, 3, 3));
    PA("move_only", MoveToEx(pa_dc, 20, 20, NULL)); PA("close_first", a = CloseFigure(pa_dc); LineTo(pa_dc, 20, 20)); printf("Window/path_close_first_ok\t%d\n", a);
    /* 空的路上做别的 */
    BeginPath(pa_dc); EndPath(pa_dc); a = FlattenPath(pa_dc); b = WidenPath(pa_dc); printf("Window/path_empty\tflatten=%d widen=%d", a, b); a = StrokePath(pa_dc); printf(" stroke=%d after=%d", a, GetPath(pa_dc, NULL, NULL, 0)); BeginPath(pa_dc); EndPath(pa_dc); a = StrokeAndFillPath(pa_dc); printf(" both=%d\n", a);
    /* 没有裁剪时拿路径裁 */
    for (i = 1; i <= 5; i++) { BeginPath(pa_dc); Rectangle(pa_dc, 20, 5, 50, 30); EndPath(pa_dc); SetLastError(0xdead); a = SelectClipPath(pa_dc, i); b = GetClipBox(pa_dc, &r); printf("%s%d,%lu:%d:%ld,%ld,%ld,%ld", i == 1 ? "Window/path_clip_fresh\t" : " ", a, GetLastError(), b, r.left, r.top, r.right, r.bottom); SelectClipRgn(pa_dc, NULL); }
    printf("\n");
    /* 虚线、粗虚线描 */
    for (i = 0; i < 3; i++) {
        pen = i == 0 ? CreatePen(PS_DASH, 1, 0) : i == 1 ? CreatePen(PS_SOLID, 4, 0) : CreatePen(PS_INSIDEFRAME, 4, 0); SelectObject(pa_dc, pen); pa_white(); BeginPath(pa_dc); MoveToEx(pa_dc, 5, 10, NULL); LineTo(pa_dc, 60, 10); LineTo(pa_dc, 60, 40); PolyBezierTo(pa_dc, diamond, 3); EndPath(pa_dc);
        a = StrokePath(pa_dc); printf("Window/path_line_%d\tok=%d hash=%lx", i, a, pa_hash()); pa_shot(); printf("\n"); SelectObject(pa_dc, GetStockObject(BLACK_PEN)); DeleteObject(pen);
    }
    /* 从右往左 */
    SetLayout(pa_dc, LAYOUT_RTL); PA("rtl", Rectangle(pa_dc, 20, 5, 50, 30); LineTo(pa_dc, 15, 9); Ellipse(pa_dc, 3, 3, 40, 30)); SetLayout(pa_dc, 0); pa_points("rtl_back");
    /* 放大（不是 GM_ADVANCED） */
    SetMapMode(pa_dc, MM_ANISOTROPIC); SetWindowExtEx(pa_dc, 2, 2, NULL); SetViewportExtEx(pa_dc, 3, 3, NULL); PA("zoom", LineTo(pa_dc, 11, 21); Rectangle(pa_dc, 3, 3, 10, 10); PolyBezierTo(pa_dc, two, 3); LineTo(pa_dc, 5, 5)); SetMapMode(pa_dc, MM_TEXT); pa_points("zoom_back");
    /* 字：曲线、两圈、字形号、每个多宽、带矩形、下划线、点阵字体 */
    ft = CreateFontW(-24, 0, 0, 0, 400, 0, 0, 0, 0, OUT_TT_ONLY_PRECIS, 0, 0, 0, L"Arial"); SelectObject(pa_dc, ft); SetRect(&r, 1, 1, 30, 20);
    PA("text_o", a = TextOutW(pa_dc, 2, 2, L"o", 1)); printf("Window/path_text_ok\t%d\n", a);
    PA("text_i", TextOutW(pa_dc, 2, 2, L"i", 1));
    GetGlyphIndicesW(pa_dc, L"I", 1, glyphs, 0); PA("text_glyph", ExtTextOutW(pa_dc, 2, 2, ETO_GLYPH_INDEX, NULL, glyphs, 1, NULL));
    PA("text_dx", ExtTextOutW(pa_dc, 2, 2, 0, NULL, L"II", 2, dx));
    PA("text_opaque_rect", a = ExtTextOutW(pa_dc, 2, 2, ETO_OPAQUE, &r, L"I", 1, NULL)); printf("Window/path_text_opaque_rect_ok\t%d", a); pa_shot(); printf("\n");
    PA("text_clipped", a = ExtTextOutW(pa_dc, 2, 2, ETO_CLIPPED, &r, L"I", 1, NULL)); printf("Window/path_text_clipped_ok\t%d\n", a);
    PA("text_no_rect", a = ExtTextOutW(pa_dc, 2, 2, ETO_OPAQUE | ETO_CLIPPED, NULL, L"I", 1, NULL)); printf("Window/path_text_no_rect_ok\t%d\n", a);
    pa_white(); SetBkColor(pa_dc, 0); BeginPath(pa_dc); a = ExtTextOutW(pa_dc, 2, 2, ETO_OPAQUE, &r, L"", 0, NULL); EndPath(pa_dc); printf("Window/path_text_fill\tok=%d n=%d", a, GetPath(pa_dc, NULL, NULL, 0)); pa_shot(); printf("\n"); SetBkColor(pa_dc, RGB(255, 255, 255));
    SetTextAlign(pa_dc, TA_RIGHT | TA_BOTTOM); PA("text_right", TextOutW(pa_dc, 40, 40, L"I", 1)); SetTextAlign(pa_dc, 0);
    SelectObject(pa_dc, GetStockObject(SYSTEM_FONT)); DeleteObject(ft); PA("text_raster", a = TextOutW(pa_dc, 2, 2, L"I", 1)); printf("Window/path_text_raster_ok\t%d\n", a);
    ft = CreateFontW(-24, 0, 0, 0, 400, 0, 1, 1, 0, OUT_TT_ONLY_PRECIS, 0, 0, 0, L"Arial"); SelectObject(pa_dc, ft); PA("text_lined", TextOutW(pa_dc, 2, 2, L"I", 1)); SelectObject(pa_dc, GetStockObject(SYSTEM_FONT)); DeleteObject(ft);
    ft = CreateFontW(-24, 0, 900, 900, 400, 0, 0, 0, 0, OUT_TT_ONLY_PRECIS, 0, 0, 0, L"Arial"); SelectObject(pa_dc, ft); PA("text_turned", TextOutW(pa_dc, 20, 40, L"I", 1)); SelectObject(pa_dc, GetStockObject(SYSTEM_FONT)); DeleteObject(ft);
    ft = CreateFontW(-24, 0, 0, 0, 700, 1, 0, 0, 0, OUT_TT_ONLY_PRECIS, 0, 0, 0, L"Arial"); SelectObject(pa_dc, ft); PA("text_bold_italic", TextOutW(pa_dc, 2, 2, L"I", 1)); SelectObject(pa_dc, GetStockObject(SYSTEM_FONT)); DeleteObject(ft);
    SelectObject(pa_dc, was); DeleteDC(pa_dc); DeleteObject(bm); ReleaseDC(NULL, s);
}

/* 用掉没有：不认得的合法、空的路径；带矩形的字画没画到屏上；放大过的贝塞尔、细笔加宽 */
static void probe_path_left(void)
{
    HDC s = GetDC(NULL); HBITMAP bm = CreateCompatibleBitmap(s, 80, 60); HGDIOBJ was; HFONT ft; HPEN pen; RECT r; HRGN g; int i, a;
    static const POINT curve[] = {{3, 3}, {13, 21}, {30, 1}, {41, 27}};
    pa_dc = CreateCompatibleDC(s); was = SelectObject(pa_dc, bm); pa_white(); SetBkMode(pa_dc, TRANSPARENT);
    BeginPath(pa_dc); Rectangle(pa_dc, 20, 5, 50, 30); EndPath(pa_dc); a = SelectClipPath(pa_dc, 9); printf("Window/path_left_bad_mode\tok=%d n=%d\n", a, GetPath(pa_dc, NULL, NULL, 0));
    BeginPath(pa_dc); EndPath(pa_dc); a = SelectClipPath(pa_dc, RGN_COPY); printf("Window/path_left_empty\tclip=%d n=%d", a, GetPath(pa_dc, NULL, NULL, 0)); BeginPath(pa_dc); EndPath(pa_dc); g = PathToRegion(pa_dc); printf(" region=%d n=%d", g != NULL, GetPath(pa_dc, NULL, NULL, 0)); if (g) DeleteObject(g);
    BeginPath(pa_dc); LineTo(pa_dc, 9, 9); EndPath(pa_dc); g = PathToRegion(pa_dc); a = g ? GetRgnBox(g, &r) : -1; printf(" line=%d,%d n=%d\n", g != NULL, a, GetPath(pa_dc, NULL, NULL, 0)); if (g) DeleteObject(g);
    ft = CreateFontW(-24, 0, 0, 0, 400, 0, 0, 0, 0, OUT_TT_ONLY_PRECIS, 0, 0, 0, L"Arial"); SelectObject(pa_dc, ft); SetRect(&r, 1, 1, 30, 20); SetBkColor(pa_dc, RGB(0, 0, 255));
    for (i = 0; i < 3; i++) { pa_white(); BeginPath(pa_dc); a = ExtTextOutW(pa_dc, 2, 2, i == 0 ? ETO_CLIPPED : i == 1 ? ETO_CLIPPED | ETO_OPAQUE : 0, &r, L"I", 1, NULL); EndPath(pa_dc); printf("Window/path_left_text_%d\tok=%d n=%d", i, a, GetPath(pa_dc, NULL, NULL, 0)); pa_shot(); printf("\n"); }
    SetBkMode(pa_dc, OPAQUE); PA("left_both_backs", ExtTextOutW(pa_dc, 2, 2, ETO_OPAQUE, &r, L"I", 1, NULL)); SetTextCharacterExtra(pa_dc, 3); PA("left_wide_back", TextOutW(pa_dc, 2, 2, L"II", 2)); SetTextCharacterExtra(pa_dc, 0); PA("left_space_back", TextOutW(pa_dc, 2, 2, L" ", 1));
    SelectObject(pa_dc, GetStockObject(SYSTEM_FONT)); DeleteObject(ft); PA("left_raster_back", TextOutW(pa_dc, 2, 2, L"I", 1)); SetBkMode(pa_dc, TRANSPARENT);
    for (i = 0; i < 4; i++) { pen = i == 0 ? GetStockObject(BLACK_PEN) : i == 1 ? CreatePen(PS_DASH, 1, 0) : i == 2 ? CreatePen(PS_SOLID, 2, 0) : GetStockObject(NULL_PEN); SelectObject(pa_dc, pen); BeginPath(pa_dc); MoveToEx(pa_dc, 5, 5, NULL); LineTo(pa_dc, 20, 5); EndPath(pa_dc); SetLastError(0xdead); a = WidenPath(pa_dc); printf("Window/path_left_widen_%d\tok=%d,%lu n=%d\n", i, a, GetLastError(), GetPath(pa_dc, NULL, NULL, 0)); SelectObject(pa_dc, GetStockObject(BLACK_PEN)); DeleteObject(pen); }
    SetMapMode(pa_dc, MM_ANISOTROPIC); SetWindowExtEx(pa_dc, 2, 2, NULL); SetViewportExtEx(pa_dc, 3, 3, NULL);
    pa_white(); PolyBezier(pa_dc, curve, 4); printf("Window/path_left_zoomed_curve\thash=%lx", pa_hash()); pa_shot(); printf("\n"); pa_white(); BeginPath(pa_dc); PolyBezier(pa_dc, curve, 4); EndPath(pa_dc); StrokePath(pa_dc); printf("Window/path_left_zoomed_stroke\thash=%lx", pa_hash()); pa_shot(); printf("\n");
    SelectObject(pa_dc, was); DeleteDC(pa_dc); DeleteObject(bm); ReleaseDC(NULL, s);
}
