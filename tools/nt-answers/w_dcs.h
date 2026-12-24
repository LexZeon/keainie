/* SPDX-License-Identifier: MIT
 * 设备上下文记着的那些值，和靠它们算的坐标、路径、调色板（文档「Device Contexts」「Coordinate Spaces and Transformations」「Paths」
 * 「Colors」各页的函数）：答原来的还是成不成、错的参数答什么、存取一遍跟不跟着回来、映射模式和世界变换怎么算、
 * 路径压平加宽以后几个点、画出来哪几个点、调色板的项和最近的颜色。错误码先放 57005，没动的打 dead。
 * window.c 在 main 前包含这个文件，probe_bars() 以后调 probe_dcs()。 */

static const char *dc_err(void)
{
    static char at[8][16];
    static int i;
    DWORD e = GetLastError();
    char *b = at[i++ & 7];
    if (e == 57005) return "dead";
    snprintf(b, 16, "%lu", (unsigned long)e);
    return b;
}
#define DC_ERR(call) (SetLastError(57005), (call))
static unsigned long dc_hash(const void *p, size_t n)
{
    const unsigned char *b = p;
    unsigned long h = 2166136261u;
    while (n--) h = (h ^ *b++) * 16777619u;
    return h & 0xffffffffu;
}
/* 固定大小的映射模式的范围跟着屏幕多大走：是整个屏幕那么大的打 screen，免得换台机器就不一样 */
static void dc_ext(HDC dc, const SIZE *s, int viewport)
{
    static const int per_inch[] = {0, 0, 254, 2540, 100, 1000, 1440, 254, 0};
    int w = GetDeviceCaps(dc, HORZRES), h = GetDeviceCaps(dc, VERTRES), n = per_inch[GetMapMode(dc)];
    if (viewport ? s->cx == w && s->cy == -h : n && s->cx == MulDiv(w, n, 96) && s->cy == MulDiv(h, n, 96)) printf("screen");
    else printf("%ld,%ld", s->cx, s->cy);
}
static void dc_map(HDC dc, const char *name)
{
    SIZE we, ve;
    POINT wo, vo, p[3] = {{0, 0}, {100, 200}, {-37, 53}}, q[2] = {{100, 200}, {-37, 53}};
    GetWindowExtEx(dc, &we);
    GetViewportExtEx(dc, &ve);
    GetWindowOrgEx(dc, &wo);
    GetViewportOrgEx(dc, &vo);
    LPtoDP(dc, p, 3);
    DPtoLP(dc, q, 2);
    printf(" %s=%d:", name, GetMapMode(dc));
    dc_ext(dc, &we, 0);
    printf("/");
    dc_ext(dc, &ve, 1);
    printf("@%ld,%ld/%ld,%ld>%ld,%ld;%ld,%ld;%ld,%ld<%ld,%ld;%ld,%ld", wo.x, wo.y, vo.x, vo.y,
           p[0].x, p[0].y, p[1].x, p[1].y, p[2].x, p[2].y, q[0].x, q[0].y, q[1].x, q[1].y);
}
static void dc_path(HDC dc, const char *name)
{
    static POINT p[4000];
    static BYTE t[4000];
    int n = GetPath(dc, p, t, 4000), i;
    printf(" %s=%d", name, n);
    if (n > 0 && n <= 40)
        for (i = 0; i < n; i++) printf("%c%ld,%ld/%d", i ? ' ' : ':', p[i].x, p[i].y, t[i]);
    else if (n > 0) printf(":%08lx", dc_hash(p, n * sizeof *p));
}
/* 一块位图里不是底色的点，一行一段 */
static void dc_shot(HDC dc, int w, int h)
{
    int x, y;
    for (y = 0; y < h; y++) {
        unsigned long long bits = 0;
        for (x = 0; x < w; x++) bits = bits << 1 | (GetPixel(dc, x, y) != RGB(255, 255, 255));
        printf("%s%llx", y ? "/" : " ", bits);
    }
}

static void probe_dcs(void)
{
    HDC s = GetDC(NULL), m = CreateCompatibleDC(s), n;
    HBITMAP bm = CreateCompatibleBitmap(s, 64, 40);
    HGDIOBJ was = SelectObject(m, bm);
    int i, a, b;
    POINT p;
    SIZE z;
    RECT r;
    FLOAT f;
    XFORM x;
    DWORD d;

    /* 建出来的样子 */
    GetBrushOrgEx(m, &p);
    printf("Window/dc_fresh\tbk=%06lx mode=%d text=%06lx rop=%d poly=%d stretch=%d align=%x extra=%d gm=%d map=%d arc=%d layout=%lx brushorg=%ld,%ld", (unsigned long)GetBkColor(m), GetBkMode(m), (unsigned long)GetTextColor(m), GetROP2(m), GetPolyFillMode(m), GetStretchBltMode(m),
           GetTextAlign(m), GetTextCharacterExtra(m), GetGraphicsMode(m), GetMapMode(m), GetArcDirection(m), (unsigned long)GetLayout(m), p.x, p.y);
    GetCurrentPositionEx(m, &p);
    f = -1;
    a = GetMiterLimit(m, &f);
    printf(" cur=%ld,%ld miter=%d,%g dcbrush=%06lx dcpen=%06lx sysuse=%u type=%lu\n", p.x, p.y, a, f, (unsigned long)GetDCBrushColor(m), (unsigned long)GetDCPenColor(m), GetSystemPaletteUse(m), (unsigned long)GetObjectType(m));

    /* 设一遍：答什么；错的 */
    printf("Window/dc_set\trop=%d,%d", SetROP2(m, R2_XORPEN), GetROP2(m));
    a = DC_ERR(SetROP2(m, 0));
    printf(" rop0=%d,%s", a, dc_err());
    a = DC_ERR(SetROP2(m, 17));
    printf(" rop17=%d,%s,%d", a, dc_err(), GetROP2(m));
    SetROP2(m, R2_COPYPEN);
    printf(" bkmode=%d", SetBkMode(m, TRANSPARENT));
    a = DC_ERR(SetBkMode(m, 5));
    printf(",%d,%s,%d", a, dc_err(), GetBkMode(m));
    SetBkMode(m, OPAQUE);
    printf(" poly=%d", SetPolyFillMode(m, WINDING));
    a = DC_ERR(SetPolyFillMode(m, 0));
    printf(",%d,%s", a, dc_err());
    a = DC_ERR(SetPolyFillMode(m, 3));
    printf(",%d,%s,%d", a, dc_err(), GetPolyFillMode(m));
    SetPolyFillMode(m, ALTERNATE);
    printf(" stretch=%d", SetStretchBltMode(m, HALFTONE));
    a = DC_ERR(SetStretchBltMode(m, 0));
    printf(",%d,%s", a, dc_err());
    a = DC_ERR(SetStretchBltMode(m, 5));
    printf(",%d,%s,%d", a, dc_err(), GetStretchBltMode(m));
    SetStretchBltMode(m, BLACKONWHITE);
    printf(" align=%x,%x", SetTextAlign(m, TA_BASELINE | TA_CENTER), SetTextAlign(m, 0xffff));
    printf(",%x", GetTextAlign(m));
    SetTextAlign(m, 0);
    printf(" extra=%x,%x,%x", SetTextCharacterExtra(m, 7), SetTextCharacterExtra(m, -3), GetTextCharacterExtra(m));
    SetTextCharacterExtra(m, 0);
    printf(" arc=%d", SetArcDirection(m, AD_CLOCKWISE));
    a = DC_ERR(SetArcDirection(m, 0));
    printf(",%d,%s", a, dc_err());
    a = DC_ERR(SetArcDirection(m, 3));
    printf(",%d,%s,%d", a, dc_err(), GetArcDirection(m));
    SetArcDirection(m, AD_COUNTERCLOCKWISE);
    f = -1;
    a = SetMiterLimit(m, 3.5f, &f);
    printf(" miter=%d,%g", a, f);
    a = DC_ERR(SetMiterLimit(m, 0.5f, &f));
    printf(",%d,%s", a, dc_err());
    GetMiterLimit(m, &f);
    printf(",%g", f);
    SetMiterLimit(m, 10, NULL);
    printf(" dcbrush=%06lx,%06lx dcpen=%06lx", (unsigned long)SetDCBrushColor(m, RGB(1, 2, 3)), (unsigned long)GetDCBrushColor(m), (unsigned long)SetDCPenColor(m, RGB(4, 5, 6)));
    printf(" text=%06lx,%06lx", (unsigned long)SetTextColor(m, 0x01030507), (unsigned long)GetTextColor(m));
    printf(" bk=%06lx,%06lx\n", (unsigned long)SetBkColor(m, PALETTEINDEX(3)), (unsigned long)GetBkColor(m));
    SetTextColor(m, 0);
    SetBkColor(m, RGB(255, 255, 255));
    a = SetBrushOrgEx(m, 3, -5, &p);
    printf("Window/dc_more\tbrushorg=%d,%ld,%ld", a, p.x, p.y);
    GetBrushOrgEx(m, &p);
    printf(",%ld,%ld", p.x, p.y);
    SetBrushOrgEx(m, 0, 0, NULL);
    printf(" just=%d", SetTextJustification(m, 12, 3));
    SetTextJustification(m, 0, 0);
    a = SetBitmapDimensionEx(bm, 11, 22, &z);
    printf(" bdim=%d,%ld,%ld", a, z.cx, z.cy);
    a = GetBitmapDimensionEx(bm, &z);
    printf(",%d,%ld,%ld", a, z.cx, z.cy);
    a = DC_ERR(GetBitmapDimensionEx((HBITMAP)0x1234, &z));
    printf(",%d,%s", a, dc_err());
    GetDCOrgEx(m, &p);
    printf(" org=%ld,%ld", p.x, p.y);
    d = DC_ERR(SetLayout(m, LAYOUT_RTL));
    printf(" layout=%lx,%s,%lx map=%d", (unsigned long)d, dc_err(), (unsigned long)GetLayout(m), GetMapMode(m));
    dc_map(m, "rtl");
    printf(" back=%lx map=%d", (unsigned long)SetLayout(m, 0), GetMapMode(m));
    dc_map(m, "ltr");
    SetMapMode(m, MM_TEXT);
    d = DC_ERR(GetLayout((HDC)0x1234));
    printf(" bad=%lx,%s", (unsigned long)d, dc_err());
    d = DC_ERR(SetSystemPaletteUse(m, SYSPAL_NOSTATIC));
    printf(" sysuse=%lu,%s\n", (unsigned long)d, dc_err());
    /* 边框矩形：开、画、问、清 */
    memset(&r, 0x11, sizeof r);
    a = GetBoundsRect(m, &r, 0);
    printf("Window/dc_bounds\tfresh=%x:%ld,%ld,%ld,%ld", a, r.left, r.top, r.right, r.bottom);
    a = SetBoundsRect(m, NULL, DCB_ENABLE);
    PatBlt(m, 5, 6, 7, 8, WHITENESS);
    MoveToEx(m, 20, 20, NULL);
    LineTo(m, 30, 25);
    b = GetBoundsRect(m, &r, 0);
    printf(" on=%x get=%x:%ld,%ld,%ld,%ld", a, b, r.left, r.top, r.right, r.bottom);
    SetRect(&r, 0, 0, 3, 3);
    a = SetBoundsRect(m, &r, DCB_ACCUMULATE);
    b = GetBoundsRect(m, &r, DCB_RESET);
    printf(" acc=%x get=%x:%ld,%ld,%ld,%ld", a, b, r.left, r.top, r.right, r.bottom);
    b = GetBoundsRect(m, &r, 0);
    a = SetBoundsRect(m, NULL, DCB_DISABLE);
    printf(" reset=%x off=%x,%x\n", b, a, SetBoundsRect(m, NULL, 0));

    /* 各种映射模式 */
    for (i = 1; i <= 8; i++) {
        SetWindowExtEx(m, 1, 1, NULL);
        SetViewportExtEx(m, 1, 1, NULL);
        a = SetMapMode(m, i);
        printf("Window/dc_map_%d\twas=%d", i, a);
        dc_map(m, "fresh");
        a = SetWindowExtEx(m, 300, 200, &z);
        printf(" wext=%d:", a);
        dc_ext(m, &z, 0);
        a = SetViewportExtEx(m, 100, -150, &z);
        /* MM_ISOTROPIC 的跟着屏幕的长宽比走，不打 */
        printf(" vext=%d:", a);
        if (i != MM_ISOTROPIC) dc_ext(m, &z, 1);
        SetWindowOrgEx(m, 10, 20, NULL);
        SetViewportOrgEx(m, 5, -7, NULL);
        dc_map(m, "set");
        a = ScaleWindowExtEx(m, 3, 2, 5, 4, &z);
        printf(" sw=%d:", a);
        dc_ext(m, &z, 0);
        a = ScaleViewportExtEx(m, 2, 3, 7, 2, &z);
        printf(" sv=%d:", a);
        dc_ext(m, &z, 1);
        a = DC_ERR(ScaleWindowExtEx(m, 1, 0, 1, 1, &z));
        printf(" s0=%d,%s", a, dc_err());
        a = DC_ERR(SetWindowExtEx(m, 0, 5, &z));
        printf(" w0=%d,%s", a, dc_err());
        dc_map(m, "scaled");
        OffsetWindowOrgEx(m, 3, 4, &p);
        OffsetViewportOrgEx(m, 3, 4, &p);
        dc_map(m, "off");
        printf("\n");
        SetMapMode(m, MM_TEXT);
        SetWindowOrgEx(m, 0, 0, NULL);
        SetViewportOrgEx(m, 0, 0, NULL);
    }
    a = DC_ERR(SetMapMode(m, 9));
    b = DC_ERR(SetMapMode(m, 0));
    printf("Window/dc_map_bad\t%d,%d,%s %d\n", a, b, dc_err(), GetMapMode(m));

    /* 世界变换 */
    memset(&x, 0, sizeof x);
    x.eM11 = 1.5f;
    x.eM12 = 0.25f;
    x.eM21 = -0.5f;
    x.eM22 = 2;
    x.eDx = 3.25f;
    x.eDy = -4.5f;
    a = DC_ERR(SetWorldTransform(m, &x));
    printf("Window/dc_world\tplain=%d,%s", a, dc_err());
    printf(" gm=%d,%d", SetGraphicsMode(m, GM_ADVANCED), SetGraphicsMode(m, GM_ADVANCED));
    a = DC_ERR(SetGraphicsMode(m, 7));
    printf(",%d,%s", a, dc_err());
    a = SetWorldTransform(m, &x);
    dc_map(m, "set");
    a = DC_ERR(SetGraphicsMode(m, GM_COMPATIBLE));
    printf(" compat=%d,%s,%d", a, dc_err(), GetGraphicsMode(m));
    a = DC_ERR(ModifyWorldTransform(m, &x, MWT_LEFTMULTIPLY));
    printf(",%d,%s", a, dc_err());
    dc_map(m, "still");
    SetGraphicsMode(m, GM_ADVANCED);
    a = ModifyWorldTransform(m, &x, MWT_LEFTMULTIPLY);
    GetWorldTransform(m, &x);
    printf(" left=%d:%g,%g,%g,%g,%g,%g", a, x.eM11, x.eM12, x.eM21, x.eM22, x.eDx, x.eDy);
    x.eM11 = 0.5f;
    x.eM12 = 0;
    x.eM21 = 0;
    x.eM22 = 0.25f;
    x.eDx = 1;
    x.eDy = 2;
    a = ModifyWorldTransform(m, &x, MWT_RIGHTMULTIPLY);
    GetWorldTransform(m, &x);
    printf(" right=%d:%g,%g,%g,%g,%g,%g", a, x.eM11, x.eM12, x.eM21, x.eM22, x.eDx, x.eDy);
    SetMapMode(m, MM_ANISOTROPIC);
    SetWindowExtEx(m, 3, 7, NULL);
    SetViewportExtEx(m, 5, 2, NULL);
    SetViewportOrgEx(m, 9, 1, NULL);
    dc_map(m, "both");
    a = ModifyWorldTransform(m, NULL, MWT_IDENTITY);
    b = DC_ERR(ModifyWorldTransform(m, &x, 9));
    printf(" id=%d bad=%d,%s", a, b, dc_err());
    memset(&x, 0, sizeof x);
    a = DC_ERR(SetWorldTransform(m, &x));
    printf(" singular=%d,%s", a, dc_err());
    SetGraphicsMode(m, GM_ADVANCED);
    printf(" reset=%d\n", ModifyWorldTransform(m, NULL, MWT_IDENTITY));
    SetMapMode(m, MM_TEXT);
    SetViewportOrgEx(m, 0, 0, NULL);
    SetGraphicsMode(m, GM_COMPATIBLE);

    /* 存一遍、改、取回来：都跟着回来 */
    a = SaveDC(m);
    SetBkColor(m, RGB(9, 9, 9));
    SetROP2(m, R2_NOT);
    SetMiterLimit(m, 2, NULL);
    SetArcDirection(m, AD_CLOCKWISE);
    SetMapMode(m, MM_LOMETRIC);
    SetBrushOrgEx(m, 1, 1, NULL);
    MoveToEx(m, 7, 7, NULL);
    SetDCPenColor(m, RGB(7, 7, 7));
    b = RestoreDC(m, -1);
    GetMiterLimit(m, &f);
    GetBrushOrgEx(m, &p);
    printf("Window/dc_save\tid=%d ok=%d bk=%06lx rop=%d miter=%g arc=%d map=%d brushorg=%ld,%ld pen=%06lx", a, b, (unsigned long)GetBkColor(m), GetROP2(m), f, GetArcDirection(m), GetMapMode(m), p.x, p.y, (unsigned long)GetDCPenColor(m));
    GetCurrentPositionEx(m, &p);
    printf(" cur=%ld,%ld", p.x, p.y);
    a = DC_ERR(RestoreDC(m, 5));
    printf(" bad=%d,%s\n", a, dc_err());

    /* 设备的本事：和屏幕多大没关系的 */
    {
        static const int caps[] = {TECHNOLOGY, DRIVERVERSION, BITSPIXEL, PLANES, NUMBRUSHES, NUMPENS, NUMMARKERS, NUMFONTS, NUMCOLORS, PDEVICESIZE, CURVECAPS, LINECAPS, POLYGONALCAPS, TEXTCAPS, CLIPCAPS, RASTERCAPS, ASPECTX, ASPECTY, ASPECTXY,
                                   LOGPIXELSX, LOGPIXELSY, SIZEPALETTE, NUMRESERVED, COLORRES, PHYSICALWIDTH, PHYSICALHEIGHT, PHYSICALOFFSETX, PHYSICALOFFSETY, SCALINGFACTORX, SCALINGFACTORY, BLTALIGNMENT, SHADEBLENDCAPS, COLORMGMTCAPS, 122, 124, 5, 200};
        printf("Window/dc_caps\t");
        for (i = 0; i < (int)(sizeof caps / sizeof caps[0]); i++) printf("%s%d=%x", i ? " " : "", caps[i], GetDeviceCaps(s, caps[i]));
        printf(" mem=");
        for (i = 0; i < (int)(sizeof caps / sizeof caps[0]); i++) printf("%s%x", i ? "," : "", GetDeviceCaps(m, caps[i]));
        n = CreateICW(L"DISPLAY", NULL, NULL, NULL);
        printf(" ic=%d,%lu,%x", n != NULL, (unsigned long)GetObjectType(n), GetDeviceCaps(n, TECHNOLOGY));
        DeleteDC(n);
        a = DC_ERR(GetDeviceCaps((HDC)0x1234, TECHNOLOGY));
        printf(" bad=%d,%s refresh=%d same=%d\n", a, dc_err(), GetDeviceCaps(s, VREFRESH) > 1, GetDeviceCaps(s, HORZRES) == GetDeviceCaps(s, DESKTOPHORZRES));
    }

    /* 路径：没开、开了没关、压平、加宽、变区域、裁、画 */
    a = DC_ERR(EndPath(m));
    printf("Window/dc_path_state\tend=%d,%s", a, dc_err());
    a = DC_ERR(GetPath(m, NULL, NULL, 0));
    printf(" get=%d,%s", a, dc_err());
    a = DC_ERR(FillPath(m));
    printf(" fill=%d,%s", a, dc_err());
    a = DC_ERR(StrokePath(m));
    printf(" stroke=%d,%s", a, dc_err());
    a = DC_ERR(CloseFigure(m));
    printf(" close=%d,%s", a, dc_err());
    a = DC_ERR(FlattenPath(m));
    printf(" flatten=%d,%s", a, dc_err());
    a = DC_ERR(WidenPath(m));
    printf(" widen=%d,%s", a, dc_err());
    a = DC_ERR(PathToRegion(m) != NULL);
    printf(" region=%d,%s", a, dc_err());
    a = DC_ERR(SelectClipPath(m, RGN_COPY));
    printf(" clip=%d,%s", a, dc_err());
    a = BeginPath(m);
    b = BeginPath(m);
    printf(" begin=%d,%d", a, b);
    a = DC_ERR(GetPath(m, NULL, NULL, 0));
    printf(" open=%d,%s", a, dc_err());
    a = DC_ERR(FillPath(m));
    printf(",%d,%s", a, dc_err());
    a = AbortPath(m);
    b = AbortPath(m);
    printf(" abort=%d,%d", a, b);
    BeginPath(m);
    EndPath(m);
    a = DC_ERR(GetPath(m, NULL, NULL, 0));
    printf(" empty=%d,%s", a, dc_err());
    a = DC_ERR(FillPath(m));
    printf(",%d,%s\n", a, dc_err());
    /* 路径里记下各种画 */
    BeginPath(m);
    MoveToEx(m, 5, 5, NULL);
    LineTo(m, 25, 5);
    LineTo(m, 25, 20);
    CloseFigure(m);
    LineTo(m, 40, 30);
    Rectangle(m, 30, 2, 40, 9);
    {
        POINT q[] = {{1, 30}, {10, 38}, {20, 22}}, t[] = {{45, 5}, {60, 5}, {50, 18}};
        INT cnt[] = {3};
        PolyBezierTo(m, q, 3);
        PolyPolygon(m, t, cnt, 1);
        Polyline(m, t, 3);
        PolylineTo(m, q, 2);
    }
    EndPath(m);
    printf("Window/dc_path_record\t");
    dc_path(m, "p");
    GetCurrentPositionEx(m, &p);
    printf(" cur=%ld,%ld", p.x, p.y);
    a = GetPath(m, &p, (BYTE *)&d, 0);
    b = DC_ERR(GetPath(m, &p, (BYTE *)&d, 1));
    printf(" ask=%d small=%d,%s\n", a, b, dc_err());
    printf("Window/dc_path_flatten\tok=%d", FlattenPath(m));
    dc_path(m, "p");
    printf("\n");
    PatBlt(m, 0, 0, 64, 40, WHITENESS);
    a = StrokePath(m);
    b = GetPath(m, NULL, NULL, 0);
    printf("Window/dc_path_stroke\tok=%d after=%d", a, b);
    dc_shot(m, 64, 40);
    printf("\n");
    for (i = 0; i < 2; i++) {
        HRGN g;
        SetPolyFillMode(m, i ? WINDING : ALTERNATE);
        SelectObject(m, GetStockObject(BLACK_BRUSH));
        PatBlt(m, 0, 0, 64, 40, WHITENESS);
        BeginPath(m);
        Ellipse(m, 3, 3, 40, 30);
        Ellipse(m, 20, 10, 60, 38);
        EndPath(m);
        a = i ? StrokeAndFillPath(m) : FillPath(m);
        printf("Window/dc_path_fill_%d\tok=%d", i, a);
        dc_shot(m, 64, 40);
        BeginPath(m);
        Ellipse(m, 3, 3, 40, 30);
        Ellipse(m, 20, 10, 60, 38);
        EndPath(m);
        g = PathToRegion(m);
        a = GetRgnBox(g, &r);
        printf(" rgn=%d:%ld,%ld,%ld,%ld,%lu\n", a, r.left, r.top, r.right, r.bottom, (unsigned long)GetRegionData(g, 0, NULL));
        DeleteObject(g);
    }
    SetPolyFillMode(m, ALTERNATE);
    {
        static const int modes[] = {RGN_COPY, RGN_AND, RGN_OR, RGN_DIFF, RGN_XOR, 9};
        printf("Window/dc_path_clip\t");
        for (i = 0; i < 6; i++) {
            HRGN g = CreateRectRgn(10, 10, 30, 20);
            SelectClipRgn(m, g);
            BeginPath(m);
            Rectangle(m, 20, 5, 50, 30);
            EndPath(m);
            a = DC_ERR(SelectClipPath(m, modes[i]));
            GetClipBox(m, &r);
            printf("%s%d,%s:%ld,%ld,%ld,%ld", i ? " " : "", a, dc_err(), r.left, r.top, r.right, r.bottom);
            SelectClipRgn(m, NULL);
            DeleteObject(g);
        }
        printf("\n");
    }
    /* 加宽 */
    for (i = 0; i < 6; i++) {
        static const DWORD styles[] = {PS_GEOMETRIC | PS_ENDCAP_FLAT | PS_JOIN_MITER, PS_GEOMETRIC | PS_ENDCAP_SQUARE | PS_JOIN_BEVEL, PS_GEOMETRIC | PS_ENDCAP_ROUND | PS_JOIN_ROUND, PS_GEOMETRIC | PS_DASH | PS_ENDCAP_FLAT | PS_JOIN_MITER, PS_COSMETIC, PS_GEOMETRIC | PS_ENDCAP_FLAT | PS_JOIN_MITER};
        LOGBRUSH lb = {BS_SOLID, 0, 0};
        HPEN pen = ExtCreatePen(styles[i], i == 4 ? 1 : 6, &lb, 0, NULL);
        HGDIOBJ old = SelectObject(m, pen);
        BeginPath(m);
        MoveToEx(m, 10, 10, NULL);
        LineTo(m, 50, 10);
        LineTo(m, 50, 30);
        if (i == 5) CloseFigure(m);
        EndPath(m);
        a = DC_ERR(WidenPath(m));
        printf("Window/dc_path_widen_%d\tok=%d,%s", i, a, dc_err());
        dc_path(m, "p");
        PatBlt(m, 0, 0, 64, 40, WHITENESS);
        FillPath(m);
        dc_shot(m, 64, 40);
        printf("\n");
        SelectObject(m, old);
        DeleteObject(pen);
    }
    /* 路径里的字 */
    {
        HFONT ft = CreateFontW(-24, 0, 0, 0, 400, 0, 0, 0, 0, OUT_TT_ONLY_PRECIS, 0, 0, 0, L"Arial");
        HGDIOBJ old = SelectObject(m, ft);
        BeginPath(m);
        SetBkMode(m, TRANSPARENT);
        TextOutW(m, 2, 2, L"I", 1);
        EndPath(m);
        printf("Window/dc_path_text\t");
        dc_path(m, "p");
        printf("\n");
        SetBkMode(m, OPAQUE);
        SelectObject(m, old);
        DeleteObject(ft);
    }

    /* 调色板 */
    {
        struct { WORD v, n; PALETTEENTRY e[8]; } lp = {0x300, 4, {{255, 0, 0, 0}, {0, 255, 0, PC_RESERVED}, {0, 0, 255, 0}, {200, 200, 200, 0}, {0}, {0}, {0}, {0}}};
        PALETTEENTRY e[256], one[2] = {{1, 2, 3, 4}, {5, 6, 7, 8}};
        HPALETTE pal = CreatePalette((LOGPALETTE *)&lp), old, half;
        WORD count = 0;
        a = GetObjectW(pal, sizeof count, &count);
        printf("Window/dc_palette\tok=%d obj=%d,%d type=%lu", pal != NULL, a, count, (unsigned long)GetObjectType(pal));
        a = GetPaletteEntries(pal, 0, 8, e);
        printf(" get=%d:%02x%02x%02x%02x", a, e[1].peRed, e[1].peGreen, e[1].peBlue, e[1].peFlags);
        printf(",%u,%u", GetPaletteEntries(pal, 2, 8, e), GetPaletteEntries(pal, 9, 8, e));
        printf(",%u", GetPaletteEntries(pal, 0, 0, NULL));
        a = SetPaletteEntries(pal, 3, 2, one);
        GetPaletteEntries(pal, 3, 1, e);
        printf(" set=%d:%02x%02x%02x%02x", a, e[0].peRed, e[0].peGreen, e[0].peBlue, e[0].peFlags);
        printf(" near=%u,%u,%u,%u", GetNearestPaletteIndex(pal, RGB(250, 10, 10)), GetNearestPaletteIndex(pal, RGB(0, 0, 0)), GetNearestPaletteIndex(pal, PALETTEINDEX(2)), GetNearestPaletteIndex(pal, RGB(128, 128, 128)));
        a = AnimatePalette(pal, 0, 2, one);
        GetPaletteEntries(pal, 0, 2, e);
        printf(" anim=%d:%02x,%02x", a, e[0].peRed, e[1].peRed);
        a = ResizePalette(pal, 6);
        printf(" resize=%d,%u", a, GetPaletteEntries(pal, 0, 0, NULL));
        GetPaletteEntries(pal, 4, 2, e);
        printf(":%02x%02x", e[0].peRed, e[1].peFlags);
        a = DC_ERR(ResizePalette(pal, 0));
        printf(",%d,%s", a, dc_err());
        old = SelectPalette(m, pal, FALSE);
        printf(" select=%d,%d", old == GetStockObject(DEFAULT_PALETTE), GetCurrentObject(m, OBJ_PAL) == pal);
        d = DC_ERR(RealizePalette(m));
        printf(" realize=%lx,%s", (unsigned long)d, dc_err());
        printf(" nearcolor=%06lx,%06lx", (unsigned long)GetNearestColor(m, PALETTEINDEX(1)), (unsigned long)GetNearestColor(m, PALETTERGB(3, 4, 5)));
        SetPixel(m, 1, 1, PALETTEINDEX(2));
        SetPixel(m, 2, 1, PALETTERGB(9, 8, 7));
        SetPixel(m, 3, 1, DIBINDEX(2));
        printf(" px=%06lx,%06lx,%06lx", (unsigned long)GetPixel(m, 1, 1), (unsigned long)GetPixel(m, 2, 1), (unsigned long)GetPixel(m, 3, 1));
        a = DC_ERR(DeleteObject(pal));
        printf(" del_in=%d,%s", a, dc_err());
        SelectPalette(m, old, FALSE);
        printf(" del=%d unreal=%d update=%d\n", DeleteObject(pal), UnrealizeObject(GetStockObject(DEFAULT_PALETTE)), UpdateColors(m));
        half = CreateHalftonePalette(m);
        memset(e, 0, sizeof e);
        a = GetPaletteEntries(half, 0, 256, e);
        printf("Window/dc_halftone\tn=%d hash=%08lx", a, dc_hash(e, sizeof e));
        for (i = 0; i < 256; i++) printf("%c%02x%02x%02x%x", i ? ',' : ' ', e[i].peRed, e[i].peGreen, e[i].peBlue, e[i].peFlags);
        printf("\n");
        DeleteObject(half);
        a = GetPaletteEntries(GetStockObject(DEFAULT_PALETTE), 0, 256, e);
        printf("Window/dc_default_pal\tn=%d", a);
        for (i = 0; i < a; i++) printf("%c%02x%02x%02x%x", i ? ',' : ' ', e[i].peRed, e[i].peGreen, e[i].peBlue, e[i].peFlags);
        a = DC_ERR(GetSystemPaletteEntries(s, 0, 256, e));
        printf(" sys=%d,%s", a, dc_err());
        lp.n = 0;
        pal = DC_ERR(CreatePalette((LOGPALETTE *)&lp));
        printf(" zero=%d,%s", pal != NULL, dc_err());
        lp.n = 2;
        lp.v = 0x200;
        pal = DC_ERR(CreatePalette((LOGPALETTE *)&lp));
        printf(" version=%d,%s\n", pal != NULL, dc_err());
        if (pal) DeleteObject(pal);
    }
    /* 老的反复问的几样 */
    {
        COLORADJUSTMENT ca;
        RASTERIZER_STATUS rs;
        WORD ramp[3][256];
        static const DWORD esc[] = {QUERYESCSUPPORT, 9, 24, 29, 4097, 3075};
        memset(&ca, 0, sizeof ca);
        a = GetColorAdjustment(m, &ca);
        printf("Window/dc_misc\tca=%d:%u,%u,%u,%u,%u,%u,%u,%u,%d,%d,%d,%d", a, ca.caSize, ca.caFlags, ca.caIlluminantIndex, ca.caRedGamma, ca.caGreenGamma, ca.caBlueGamma, ca.caReferenceBlack, ca.caReferenceWhite, ca.caContrast, ca.caBrightness, ca.caColorfulness, ca.caRedGreenTint);
        ca.caContrast = 10;
        a = SetColorAdjustment(m, &ca);
        ca.caContrast = 0;
        GetColorAdjustment(m, &ca);
        printf(" set=%d,%d", a, ca.caContrast);
        a = GetRasterizerCaps(&rs, sizeof rs);
        printf(" rc=%d:%d,%x,%x", a, rs.nSize, rs.wFlags, rs.nLanguageID);
        a = DC_ERR(GetDeviceGammaRamp(s, ramp));
        printf(" ramp=%d,%s,%x,%x", a, dc_err(), ramp[0][1], ramp[2][255]);
        printf(" flush=%d cancel=%d", GdiFlush(), CancelDC(m));
        for (i = 0; i < 6; i++) printf(" esc%lu=%d", (unsigned long)esc[i], ExtEscape(s, QUERYESCSUPPORT, 4, (LPCSTR)&esc[i], 0, NULL));
        printf(" pf=%d,%d\n", GetPixelFormat(m), DescribePixelFormat(s, 1, 0, NULL) > 0);
    }
    SelectObject(m, was);
    DeleteObject(bm);
    DeleteDC(m);
    ReleaseDC(NULL, s);
}
