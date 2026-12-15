/* SPDX-License-Identifier: MIT
 * 画线（ADR 0283；文档「LineTo」「MoveToEx」「Polyline」「PolylineTo」「Rectangle」「CreatePen」「SetROP2」「SetBkMode」
 * 「GetCurrentPositionEx」）：钢笔画的每一点在哪。老程序、启动器、设置窗口的框线、分隔线、表格线都是这样画的。
 * 在 64×24 的兼容位图上画（内存 DC，白底），读回来：细线打画到的点（两位十六进制，先 x 后 y，一行行从上往下），
 * 粗线、虚线打一行行的样子（# 黑、. 白、r 红、g 灰、b 蓝，认不得的 ? 再在方括号里打十六进制）。
 * 有先后的调用先存进变量再打；改了 DC 状态的（ROP2、背景模式、钢笔、画刷）问完马上改回来。
 * window.c 在 main 前包含这个文件，probe_stretch() 以后调 probe_line()。 */

static char ln_id(COLORREF c)
{
    switch (c) {
    case RGB(0, 0, 0): return '#';
    case RGB(255, 255, 255): return '.';
    case RGB(255, 0, 0): return 'r';
    case RGB(128, 128, 128): return 'g';
    case RGB(0, 0, 255): return 'b';
    default: return '?';
    }
}

/* 一行行的样子，行之间用 /；认不得的颜色在最后的方括号里 */
static void ln_rows(char *at, size_t n, HDC d, int x0, int y0, int w, int h)
{
    char odd[200] = "";
    size_t used = 0, o = 0;
    int x, y;
    for (y = y0; y < y0 + h; y++) {
        if (y > y0 && used + 1 < n) at[used++] = '/';
        for (x = x0; x < x0 + w && used + 1 < n; x++) {
            COLORREF c = GetPixel(d, x, y);
            char id = ln_id(c);
            at[used++] = id;
            if (id == '?' && o + 8 < sizeof odd) o += (size_t)snprintf(odd + o, sizeof odd - o, "%s%06lX", o ? "," : "", (unsigned long)c);
        }
    }
    at[used] = 0;
    if (o) snprintf(at + used, n - used, "[%s]", odd);
}

/* 左上 16×16 里不是白的点：每点两位十六进制（x、y），一行行从上往下 */
static void ln_points(char *at, size_t n, HDC d)
{
    static const char hex[] = "0123456789abcdef";
    size_t used = 0;
    int x, y;
    for (y = 0; y < 16; y++)
        for (x = 0; x < 16 && used + 2 < n; x++)
            if (GetPixel(d, x, y) != RGB(255, 255, 255)) {
                at[used++] = hex[x];
                at[used++] = hex[y];
            }
    at[used] = 0;
    if (!used) snprintf(at, n, "-");
}

static void ln_clear(HDC d)
{
    PatBlt(d, 0, 0, 64, 24, WHITENESS);
}

static void probe_line(void)
{
    HDC scr = GetDC(NULL);
    HDC d;
    HBITMAP bm;
    HGDIOBJ old_pen, old_brush;
    char a[1200], b[1200], c[1200];
    POINT p, q;
    BOOL ok[8];
    int i;

    if (!scr) {
        printf("Window/line_octants_a\tscreen=0\n");
        return;
    }
    d = CreateCompatibleDC(scr);
    bm = CreateCompatibleBitmap(scr, 64, 24);
    SelectObject(d, bm);
    old_pen = GetCurrentObject(d, OBJ_PEN);
    old_brush = GetCurrentObject(d, OBJ_BRUSH);

    /* 从 (8, 8) 往各个方向画：横竖斜、一步刚好落在两点中间的（6 比 1、3 比 6）、7 比 3 的；终点画不画 */
    {
        static const int ends[][2] = {
            {15, 8}, {8, 15}, {1, 8}, {8, 1}, {15, 15}, {1, 1}, {15, 1}, {1, 15},
            {14, 9}, {14, 7}, {2, 9}, {2, 7}, {9, 14}, {7, 14}, {9, 2}, {7, 2},
            {15, 11}, {15, 5}, {1, 11}, {1, 5}, {11, 15}, {5, 15}, {11, 1}, {5, 1},
            {14, 11}, {2, 5}, {11, 14}, {5, 2},
        };
        for (i = 0; i < (int)(sizeof ends / sizeof ends[0]); i++) {
            if (i % 14 == 0) printf("%sWindow/line_octants_%c\t", i ? "\n" : "", i ? 'b' : 'a');
            ln_clear(d);
            MoveToEx(d, 8, 8, NULL);
            ok[0] = LineTo(d, ends[i][0], ends[i][1]);
            ln_points(a, sizeof a, d);
            printf("%s%x%x=%d:%s", i % 14 ? " " : "", ends[i][0], ends[i][1], ok[0], a);
        }
        printf("\n");
    }

    /* 当前位置：MoveToEx 答以前的，LineTo 以后在终点；一点长的线；接着画两段时拐角（R2_NOT：画两次的会变回白） */
    {
        int r_old, r_back;
        ln_clear(d);
        MoveToEx(d, 2, 3, NULL);
        LineTo(d, 10, 11);
        ok[0] = GetCurrentPositionEx(d, &p);
        ok[1] = MoveToEx(d, 5, 5, &q);
        ok[2] = LineTo(d, 5, 5);
        ln_clear(d);
        MoveToEx(d, 5, 5, NULL);
        LineTo(d, 5, 5);
        ln_points(a, sizeof a, d);
        r_old = SetROP2(d, R2_NOT);
        ln_clear(d);
        MoveToEx(d, 2, 2, NULL);
        LineTo(d, 10, 2);
        LineTo(d, 10, 10);
        LineTo(d, 2, 2);
        ln_points(b, sizeof b, d);
        r_back = SetROP2(d, r_old);
        printf("Window/line_position\tpos=%d:%ld,%ld moveto=%d:%ld,%ld zero=%d:%s rop=%d,%d corners=%s\n", ok[0], p.x, p.y, ok[1], q.x,
               q.y, ok[2], a, r_old, r_back, b);
    }

    /* Polyline、PolylineTo：拐角画几次（R2_NOT）、当前位置动不动、一点、零点 */
    {
        POINT square[5] = {{2, 2}, {10, 2}, {10, 10}, {2, 10}, {2, 2}};
        POINT two[2] = {{3, 12}, {12, 12}};
        int r_old = SetROP2(d, R2_NOT);
        ln_clear(d);
        MoveToEx(d, 0, 0, NULL);
        ok[0] = Polyline(d, square, 5);
        GetCurrentPositionEx(d, &p);
        ln_points(a, sizeof a, d);
        ln_clear(d);
        MoveToEx(d, 1, 14, NULL);
        ok[1] = PolylineTo(d, two, 2);
        GetCurrentPositionEx(d, &q);
        ln_points(b, sizeof b, d);
        SetROP2(d, r_old);
        ok[2] = Polyline(d, square, 1);
        ok[3] = Polyline(d, square, 0);
        ok[4] = PolylineTo(d, two, 0);
        printf("Window/line_polyline\tclosed=%d:%s pos=%ld,%ld to=%d:%s pos=%ld,%ld one=%d zero=%d to_zero=%d\n", ok[0], a, p.x, p.y,
               ok[1], b, q.x, q.y, ok[2], ok[3], ok[4]);
    }

    /* 别的 ROP2：红笔在白底上；R2_BLACK、R2_WHITE、R2_NOP、R2_XORPEN、R2_MERGEPEN、R2_MASKPEN 各画一段横线读中间那点 */
    {
        static const int rops[] = {R2_BLACK, R2_WHITE, R2_NOP, R2_XORPEN, R2_MERGEPEN, R2_MASKPEN, R2_NOTCOPYPEN, R2_COPYPEN};
        HPEN red = CreatePen(PS_SOLID, 1, RGB(255, 0, 0));
        int r_old;
        SelectObject(d, red);
        PatBlt(d, 0, 0, 64, 24, BLACKNESS);
        PatBlt(d, 0, 0, 64, 12, WHITENESS);
        r_old = GetROP2(d);
        printf("Window/line_rop2\t");
        for (i = 0; i < (int)(sizeof rops / sizeof rops[0]); i++) {
            SetROP2(d, rops[i]);
            MoveToEx(d, 2 + i * 4, 6, NULL);
            LineTo(d, 2 + i * 4 + 3, 6);
            MoveToEx(d, 2 + i * 4, 18, NULL);
            LineTo(d, 2 + i * 4 + 3, 18);
            printf("%s%d:%06lX,%06lX", i ? " " : "", rops[i], (unsigned long)GetPixel(d, 3 + i * 4, 6),
                   (unsigned long)GetPixel(d, 3 + i * 4, 18));
        }
        SetROP2(d, r_old);
        printf("\n");
        SelectObject(d, old_pen);
        DeleteObject(red);
    }

    /* 粗笔：宽 0 和 1 一样；宽 3、4 横的，宽 3 斜的，宽 5 竖的（端点圆的还是方的、偶数宽偏哪边） */
    {
        HPEN w0 = CreatePen(PS_SOLID, 0, RGB(0, 0, 0));
        HPEN w3 = CreatePen(PS_SOLID, 3, RGB(0, 0, 0));
        HPEN w4 = CreatePen(PS_SOLID, 4, RGB(0, 0, 0));
        HPEN w5 = CreatePen(PS_SOLID, 5, RGB(0, 0, 0));
        ln_clear(d);
        SelectObject(d, w0);
        MoveToEx(d, 2, 3, NULL);
        LineTo(d, 13, 6);
        ln_points(a, sizeof a, d);
        printf("Window/line_wide\tw0=%s", a);
        ln_clear(d);
        SelectObject(d, w3);
        MoveToEx(d, 4, 8, NULL);
        LineTo(d, 11, 8);
        ln_rows(a, sizeof a, d, 1, 5, 14, 7);
        printf(" w3=%s", a);
        ln_clear(d);
        SelectObject(d, w4);
        MoveToEx(d, 4, 8, NULL);
        LineTo(d, 11, 8);
        ln_rows(a, sizeof a, d, 1, 5, 14, 7);
        printf(" w4=%s\n", a);
        ln_clear(d);
        SelectObject(d, w3);
        MoveToEx(d, 4, 4, NULL);
        LineTo(d, 11, 11);
        ln_rows(a, sizeof a, d, 1, 1, 14, 14);
        printf("Window/line_wide_more\tdiag3=%s", a);
        ln_clear(d);
        SelectObject(d, w5);
        MoveToEx(d, 8, 5, NULL);
        LineTo(d, 8, 10);
        ln_rows(a, sizeof a, d, 4, 1, 9, 14);
        printf(" vert5=%s\n", a);
        SelectObject(d, old_pen);
        DeleteObject(w0);
        DeleteObject(w3);
        DeleteObject(w4);
        DeleteObject(w5);
    }

    /* 虚线：四种样子，背景模式 OPAQUE（缝里画背景颜色，换成红的）和 TRANSPARENT；接着画的第二段从哪接；宽 2 的虚线；空笔 */
    {
        static const int styles[] = {PS_DASH, PS_DOT, PS_DASHDOT, PS_DASHDOTDOT};
        COLORREF bk_old = SetBkColor(d, RGB(255, 0, 0));
        int mode_old = GetBkMode(d);
        HPEN pens[4], thick, none;
        for (i = 0; i < 4; i++) pens[i] = CreatePen(styles[i], 1, RGB(0, 0, 0));
        thick = CreatePen(PS_DASH, 2, RGB(0, 0, 0));
        none = CreatePen(PS_NULL, 1, RGB(0, 0, 0));
        printf("Window/line_styles\t");
        for (i = 0; i < 4; i++) {
            ln_clear(d);
            SelectObject(d, pens[i]);
            SetBkMode(d, OPAQUE);
            MoveToEx(d, 0, 2, NULL);
            LineTo(d, 64, 2);
            SetBkMode(d, TRANSPARENT);
            MoveToEx(d, 0, 4, NULL);
            LineTo(d, 64, 4);
            ln_rows(a, sizeof a, d, 0, 2, 64, 1);
            ln_rows(b, sizeof b, d, 0, 4, 64, 1);
            printf("%s%d=%s,%s", i ? " " : "", styles[i], a, b);
        }
        printf("\n");
        ln_clear(d);
        SelectObject(d, pens[0]);
        SetBkMode(d, TRANSPARENT);
        MoveToEx(d, 0, 6, NULL);
        LineTo(d, 20, 6);
        LineTo(d, 50, 6);
        ln_rows(a, sizeof a, d, 0, 6, 64, 1);
        ln_clear(d);
        SelectObject(d, thick);
        MoveToEx(d, 0, 8, NULL);
        LineTo(d, 60, 8);
        ln_rows(b, sizeof b, d, 0, 7, 64, 3);
        ln_clear(d);
        SelectObject(d, none);
        MoveToEx(d, 0, 10, NULL);
        ok[0] = LineTo(d, 60, 10);
        ln_points(c, sizeof c, d);
        printf("Window/line_styles_more\tjoined=%s thick=%s null=%d:%s\n", a, b, ok[0], c);
        SelectObject(d, old_pen);
        SetBkMode(d, mode_old);
        SetBkColor(d, bk_old);
        for (i = 0; i < 4; i++) DeleteObject(pens[i]);
        DeleteObject(thick);
        DeleteObject(none);
    }

    /* 钢笔的颜色：红笔、DC 笔（SetDCPenColor 换成蓝的） */
    {
        HPEN red = CreatePen(PS_SOLID, 1, RGB(255, 0, 0));
        COLORREF was;
        ln_clear(d);
        SelectObject(d, red);
        MoveToEx(d, 1, 1, NULL);
        LineTo(d, 6, 1);
        SelectObject(d, GetStockObject(DC_PEN));
        was = SetDCPenColor(d, RGB(0, 0, 255));
        MoveToEx(d, 1, 3, NULL);
        LineTo(d, 6, 3);
        ln_rows(a, sizeof a, d, 0, 0, 8, 4);
        SetDCPenColor(d, was);
        printf("Window/line_color\t%s was=%06lX\n", a, (unsigned long)was);
        SelectObject(d, old_pen);
        DeleteObject(red);
    }

    /* Rectangle：边框画在哪（右、下边画不画）、里面用画刷；空画刷；左右反着给；1×1、2×2；空笔时填多大；宽 3 的笔、PS_INSIDEFRAME */
    {
        HBRUSH red = CreateSolidBrush(RGB(255, 0, 0));
        HPEN w3 = CreatePen(PS_SOLID, 3, RGB(0, 0, 0));
        HPEN inside = CreatePen(PS_INSIDEFRAME, 3, RGB(0, 0, 0));
        ln_clear(d);
        SelectObject(d, red);
        ok[0] = Rectangle(d, 2, 2, 9, 7);
        ok[1] = Rectangle(d, 21, 7, 14, 2);
        ok[2] = Rectangle(d, 24, 2, 25, 3);
        ok[3] = Rectangle(d, 27, 2, 29, 4);
        SelectObject(d, GetStockObject(NULL_BRUSH));
        ok[4] = Rectangle(d, 32, 2, 39, 7);
        SelectObject(d, red);
        SelectObject(d, GetStockObject(NULL_PEN));
        ok[5] = Rectangle(d, 42, 2, 49, 7);
        SelectObject(d, old_pen);
        ln_rows(a, sizeof a, d, 0, 0, 52, 9);
        printf("Window/line_rectangle\tok=%d%d%d%d%d%d %s\n", ok[0], ok[1], ok[2], ok[3], ok[4], ok[5], a);
        ln_clear(d);
        SelectObject(d, w3);
        ok[0] = Rectangle(d, 3, 3, 12, 10);
        SelectObject(d, inside);
        ok[1] = Rectangle(d, 18, 3, 27, 10);
        ok[2] = Rectangle(d, 32, 3, 32, 10);
        ok[3] = Rectangle(d, 36, 3, 37, 10);
        ln_rows(a, sizeof a, d, 0, 0, 40, 13);
        printf("Window/line_rectangle_wide\tok=%d%d%d%d %s\n", ok[0], ok[1], ok[2], ok[3], a);
        SelectObject(d, old_pen);
        SelectObject(d, old_brush);
        DeleteObject(red);
        DeleteObject(w3);
        DeleteObject(inside);
    }

    /* 线有一截在位图外面：看得见的点和整条画在里面时一样吗（整条往右下挪 20 画一遍对着看） */
    {
        ln_clear(d);
        MoveToEx(d, -5, 3, NULL);
        ok[0] = LineTo(d, 10, 9);
        ln_points(a, sizeof a, d);
        ln_clear(d);
        MoveToEx(d, 15, 4, NULL);
        ok[1] = LineTo(d, 30, 10);
        ln_rows(b, sizeof b, d, 20, 4, 11, 7);
        ln_clear(d);
        MoveToEx(d, -10, -10, NULL);
        ok[2] = LineTo(d, -2, -3);
        GetCurrentPositionEx(d, &p);
        ln_points(c, sizeof c, d);
        printf("Window/line_clip\tin=%d:%s shifted=%d:%s outside=%d:%s pos=%ld,%ld\n", ok[0], a, ok[1], b, ok[2], c, p.x, p.y);
    }

    /* 第二版：虚线的节拍什么时候从头来（MoveToEx 以后、重新选笔以后）；Rectangle 的虚线边框从哪个角起、往哪走 */
    {
        HPEN dot = CreatePen(PS_DASHDOT, 1, RGB(0, 0, 0));
        int mode_old = SetBkMode(d, TRANSPARENT);
        ln_clear(d);
        SelectObject(d, dot);
        MoveToEx(d, 0, 1, NULL);
        LineTo(d, 11, 1);
        MoveToEx(d, 0, 3, NULL);
        LineTo(d, 40, 3);
        SelectObject(d, old_pen);
        SelectObject(d, dot);
        LineTo(d, 63, 3);
        ln_rows(a, sizeof a, d, 0, 1, 64, 3);
        ln_clear(d);
        SelectObject(d, GetStockObject(NULL_BRUSH));
        Rectangle(d, 1, 1, 21, 9);
        SelectObject(d, old_brush);
        ln_rows(b, sizeof b, d, 0, 0, 22, 10);
        printf("Window/line_dash_restart\tlines=%s rect=%s\n", a, b);
        SelectObject(d, old_pen);
        SetBkMode(d, mode_old);
        DeleteObject(dot);
    }

    /* 第二版：粗线长度为零、粗折线拐角（R2_NOT 看画几次）、偶数宽的竖线和斜线、宽 4 的框 */
    {
        HPEN w3 = CreatePen(PS_SOLID, 3, RGB(0, 0, 0));
        HPEN w4 = CreatePen(PS_SOLID, 4, RGB(0, 0, 0));
        HPEN w2 = CreatePen(PS_SOLID, 2, RGB(0, 0, 0));
        POINT bend[3] = {{3, 3}, {12, 3}, {12, 12}};
        int r_old;
        ln_clear(d);
        SelectObject(d, w3);
        MoveToEx(d, 5, 5, NULL);
        ok[0] = LineTo(d, 5, 5);
        ln_points(a, sizeof a, d);
        printf("Window/line_wide_zero\t%d:%s\n", ok[0], a);
        ln_clear(d);
        r_old = SetROP2(d, R2_NOT);
        Polyline(d, bend, 3);
        SetROP2(d, r_old);
        ln_rows(a, sizeof a, d, 0, 0, 16, 16);
        printf("Window/line_wide_bend\t%s\n", a);
        ln_clear(d);
        SelectObject(d, w4);
        MoveToEx(d, 6, 4, NULL);
        LineTo(d, 6, 10);
        MoveToEx(d, 22, 3, NULL);
        LineTo(d, 29, 10);
        SelectObject(d, w2);
        MoveToEx(d, 40, 4, NULL);
        LineTo(d, 40, 10);
        MoveToEx(d, 46, 3, NULL);
        LineTo(d, 53, 10);
        ln_rows(a, sizeof a, d, 0, 0, 60, 14);
        printf("Window/line_wide_even\t%s\n", a);
        ln_clear(d);
        SelectObject(d, w4);
        SelectObject(d, GetStockObject(NULL_BRUSH));
        Rectangle(d, 4, 4, 14, 12);
        SelectObject(d, w2);
        Rectangle(d, 20, 4, 30, 12);
        SelectObject(d, old_brush);
        ln_rows(a, sizeof a, d, 0, 0, 34, 16);
        printf("Window/line_rectangle_even\t%s\n", a);
        SelectObject(d, old_pen);
        DeleteObject(w3);
        DeleteObject(w4);
        DeleteObject(w2);
    }

    DeleteDC(d);
    DeleteObject(bm);
    ReleaseDC(NULL, scr);
}
