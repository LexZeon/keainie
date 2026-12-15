/* SPDX-License-Identifier: MIT
 * 区域、裁剪、画笔、鼠标捕获（ADR 0289）：出错框、按钮、对话框画的时候要的几样——区域对象怎么合、DC 只画在哪块里、
 * 存起来再恢复、视口原点挪了以后画在哪、ExtCreatePen 的点线、按钮按下时抓住鼠标。依据：文档「Regions」「CreateRectRgn」
 * 「CombineRgn」「GetRegionData」「RGNDATAHEADER」「OffsetRgn」「SetRectRgn」「EqualRgn」「PtInRegion」「RectInRegion」
 * 「CreateEllipticRgn」「CreateRoundRectRgn」「CreatePolygonRgn」「ExtCreateRegion」「FillRgn」「PaintRgn」「FrameRgn」「InvertRgn」
 * 「SelectClipRgn」「ExtSelectClipRgn」「IntersectClipRect」「ExcludeClipRect」「OffsetClipRgn」「GetClipRgn」「GetClipBox」
 * 「GetRandomRgn」「GetMetaRgn」「SetMetaRgn」「PtVisible」「RectVisible」「SaveDC」「RestoreDC」「SetViewportOrgEx」「SetWindowOrgEx」
 * 「LPtoDP」「DPtoLP」「SetMapMode」「ExtCreatePen」「EXTLOGPEN」「DrawFocusRect」「DrawEdge」「DrawFrameControl」「GetUpdateRgn」
 * 「InvalidateRgn」「ValidateRgn」「SetCapture」「ReleaseCapture」「GetCapture」「WM_CAPTURECHANGED」「GetGUIThreadInfo」。
 * - Window/rgn_*：区域对象。打 GetRgnBox 答的种类和外框、GetRegionData 里的每个矩形（左,上,右,下，分号隔开）。
 * - Window/rgn_draw_*、clip_*、extpen_draw_*、edge_*：在 16×8 的 32 位 DIB 上画（白底），一行行打出来，行之间 /：
 *   . 白、# 黑、r 红，别的颜色按先后用 a、b、c……，最后方括号里打它们的十六进制（RGB）。
 * - Window/clip_window_*：真窗口的 DC。系统区域（GetRandomRgn 的 SYSRGN，屏幕坐标）减去客户区左上角再打，和窗口摆在哪无关。
 * - Window/capture_*：抓鼠标的窗口换来换去，谁收到 WM_CAPTURECHANGED、lParam 是谁。
 * 不打句柄的值。window.c 在 main 前包含这个文件，probe_cursor() 以后调 probe_region()。 */

static void rg_text(char *at, size_t n, HRGN r)
{
    RECT box;
    int type, i, count;
    DWORD size;
    size_t used;
    union { RGNDATA d; char room[4096]; } u;
    SetRectEmpty(&box);
    type = GetRgnBox(r, &box);
    size = GetRegionData(r, 0, NULL);
    used = (size_t)snprintf(at, n, "type=%d box=%ld,%ld,%ld,%ld", type, (long)box.left, (long)box.top, (long)box.right, (long)box.bottom);
    if (!size || size > sizeof u || GetRegionData(r, size, &u.d) != size) {
        snprintf(at + used, n - used, " data=%lu", (unsigned long)size);
        return;
    }
    count = (int)u.d.rdh.nCount;
    used += (size_t)snprintf(at + used, n - used, " n=%d", count);
    for (i = 0; i < count && used + 48 < n; i++) {
        const RECT *e = (const RECT *)u.d.Buffer + i;
        used += (size_t)snprintf(at + used, n - used, "%s%ld,%ld,%ld,%ld", i ? ";" : " ", (long)e->left, (long)e->top, (long)e->right,
                                 (long)e->bottom);
    }
}

static void rg_say(const char *key, const char *head, HRGN r)
{
    char text[1200];
    rg_text(text, sizeof text, r);
    printf("Window/%s\t%s%s%s\n", key, head, *head ? " " : "", text);
}

static HRGN rg_rect(int l, int t, int r, int b)
{
    return CreateRectRgn(l, t, r, b);
}

/* 16×8 的 32 位 DIB（从上往下），白底 */
#define RG_W 16
#define RG_H 8
static HDC rg_dc;
static HBITMAP rg_bitmap, rg_old_bitmap;
static DWORD *rg_bits;

static void rg_clear(void)
{
    int i;
    for (i = 0; i < RG_W * RG_H; i++) rg_bits[i] = 0xFFFFFF;
}

static void rg_rows(char *at, size_t n)
{
    DWORD seen[16];
    int kinds = 0, x, y, i;
    size_t used = 0;
    GdiFlush();
    for (y = 0; y < RG_H; y++) {
        if (y && used + 1 < n) at[used++] = '/';
        for (x = 0; x < RG_W && used + 1 < n; x++) {
            DWORD p = rg_bits[y * RG_W + x] & 0xFFFFFF;
            char c;
            if (p == 0xFFFFFF) c = '.';
            else if (p == 0) c = '#';
            else if (p == 0xFF0000) c = 'r';
            else {
                for (i = 0; i < kinds && seen[i] != p; i++) {}
                if (i == kinds && kinds < 16) seen[kinds++] = p;
                c = (char)('a' + i);
            }
            at[used++] = c;
        }
    }
    at[used] = 0;
    if (kinds) {
        used += (size_t)snprintf(at + used, n - used, " [");
        for (i = 0; i < kinds && used + 10 < n; i++) used += (size_t)snprintf(at + used, n - used, "%s%06lX", i ? "," : "", (unsigned long)seen[i]);
        snprintf(at + used, n - used, "]");
    }
}

static void rg_say_rows(const char *key, const char *head)
{
    char text[400];
    rg_rows(text, sizeof text);
    printf("Window/%s\t%s%s%s\n", key, head, *head ? " " : "", text);
}

/* 清掉 DC 的裁剪、原点、选着的画笔画刷，白底 */
static void rg_reset(void)
{
    SelectClipRgn(rg_dc, NULL);
    SetViewportOrgEx(rg_dc, 0, 0, NULL);
    SetWindowOrgEx(rg_dc, 0, 0, NULL);
    SetMapMode(rg_dc, MM_TEXT);
    SelectObject(rg_dc, GetStockObject(BLACK_PEN));
    SelectObject(rg_dc, GetStockObject(BLACK_BRUSH));
    rg_clear();
}

/* 9×6 的框挖掉中间 3,2 到 6,4 */
static HRGN rg_hole(void)
{
    HRGN a = rg_rect(0, 0, 9, 6), b = rg_rect(3, 2, 6, 4);
    CombineRgn(a, a, b, RGN_DIFF);
    DeleteObject(b);
    return a;
}

static void rg_objects(void)
{
    char head[200];
    HRGN a, b, d, e;
    static const struct { const char *name; int mode; } modes[] = {
        {"and", RGN_AND}, {"or", RGN_OR}, {"xor", RGN_XOR}, {"diff", RGN_DIFF}, {"copy", RGN_COPY},
    };
    int i, got;
    DWORD size, error, full;
    union { RGNDATA d; char room[256]; } u;

    a = rg_rect(1, 2, 5, 7);
    snprintf(head, sizeof head, "object=%lu", (unsigned long)GetObjectType(a));
    rg_say("rgn_rect", head, a);
    DeleteObject(a);
    a = rg_rect(5, 7, 1, 2);
    rg_say("rgn_rect_reversed", "", a);
    DeleteObject(a);
    a = rg_rect(3, 3, 3, 9);
    rg_say("rgn_rect_empty", "", a);
    DeleteObject(a);
    a = rg_rect(-0x10000000, -5, 0x10000000, 5);
    SetLastError(0);
    snprintf(head, sizeof head, "made=%d error=%lu", a != NULL, (unsigned long)GetLastError());
    if (a) rg_say("rgn_rect_huge", head, a);
    else printf("Window/rgn_rect_huge\t%s\n", head);
    if (a) DeleteObject(a);
    a = rg_rect(-0x7000000, -5, 0x7000000, 5);
    SetLastError(0);
    snprintf(head, sizeof head, "made=%d error=%lu", a != NULL, (unsigned long)GetLastError());
    if (a) rg_say("rgn_rect_big", head, a);
    else printf("Window/rgn_rect_big\t%s\n", head);
    if (a) DeleteObject(a);
    {
        /* 坐标上限：一边一边试 */
        static const int lim[][4] = {{0, 0, 0x7FFFFFF, 1}, {0, 0, 0x8000000, 1}, {-0x8000000, 0, 0, 1}, {-0x8000001, 0, 0, 1}, {0, 0, 1, 0x7FFFFFF}, {0, 0, 1, 0x8000000}};
        char text[80];
        size_t used = 0;
        for (i = 0; i < 6; i++) {
            a = rg_rect(lim[i][0], lim[i][1], lim[i][2], lim[i][3]);
            used += (size_t)snprintf(text + used, sizeof text - used, "%d", a != NULL);
            if (a) DeleteObject(a);
        }
        printf("Window/rgn_rect_limit\t%s\n", text);
    }

    /* RGNDATAHEADER：问多大、给小了、给够了 */
    a = rg_hole();
    size = GetRegionData(a, 0, NULL);
    SetLastError(0);
    got = (int)GetRegionData(a, 32, &u.d);
    error = GetLastError();
    memset(&u, 0x5a, sizeof u);
    full = GetRegionData(a, size, &u.d);
    printf("Window/rgn_data_header\tneed=%lu small=%d error=%lu full=%lu size=%lu type=%lu count=%lu rgnsize=%lu bound=%ld,%ld,%ld,%ld\n",
           (unsigned long)size, got, (unsigned long)error, (unsigned long)full, (unsigned long)u.d.rdh.dwSize,
           (unsigned long)u.d.rdh.iType, (unsigned long)u.d.rdh.nCount, (unsigned long)u.d.rdh.nRgnSize, (long)u.d.rdh.rcBound.left,
           (long)u.d.rdh.rcBound.top, (long)u.d.rdh.rcBound.right, (long)u.d.rdh.rcBound.bottom);
    DeleteObject(a);
    a = rg_rect(0, 0, 0, 0);
    printf("Window/rgn_data_empty\tneed=%lu\n", (unsigned long)GetRegionData(a, 0, NULL));
    DeleteObject(a);

    /* 五种合法 */
    for (i = 0; i < 5; i++) {
        char key[40];
        a = rg_rect(0, 0, 6, 6);
        b = rg_rect(3, 3, 9, 9);
        d = rg_rect(0, 0, 0, 0);
        got = CombineRgn(d, a, b, modes[i].mode);
        snprintf(key, sizeof key, "rgn_combine_%s", modes[i].name);
        snprintf(head, sizeof head, "answer=%d", got);
        rg_say(key, head, d);
        DeleteObject(a); DeleteObject(b); DeleteObject(d);
    }
    a = rg_rect(0, 0, 6, 6);
    b = rg_rect(3, 3, 9, 9);
    d = rg_rect(1, 1, 2, 2);
    SetLastError(0);
    got = CombineRgn(d, a, b, 0);
    snprintf(head, sizeof head, "zero=%d error=%lu six=%d", got, (unsigned long)GetLastError(), CombineRgn(d, a, b, 6));
    rg_say("rgn_combine_bad_mode", head, d);
    snprintf(head, sizeof head, "answer=%d", CombineRgn(a, a, b, RGN_OR));
    rg_say("rgn_combine_into_source", head, a);
    SetLastError(0);
    got = CombineRgn(d, b, NULL, RGN_COPY);
    snprintf(head, sizeof head, "copy=%d error=%lu", got, (unsigned long)GetLastError());
    rg_say("rgn_combine_copy_null", head, d);
    SetLastError(0);
    got = CombineRgn(d, b, NULL, RGN_OR);
    snprintf(head, sizeof head, "or=%d error=%lu", got, (unsigned long)GetLastError());
    rg_say("rgn_combine_or_null", head, d);
    SetLastError(0);
    got = CombineRgn(d, (HRGN)GetStockObject(BLACK_PEN), b, RGN_OR);
    printf("Window/rgn_combine_not_region\tanswer=%d error=%lu\n", got, (unsigned long)GetLastError());
    DeleteObject(a); DeleteObject(b); DeleteObject(d);

    /* 合起来的样子：上下一样宽的并一条、左右挨着的并一块、一行里两段、挖洞 */
    a = rg_rect(0, 0, 4, 2); b = rg_rect(0, 2, 4, 4);
    CombineRgn(a, a, b, RGN_OR);
    rg_say("rgn_stack_same", "", a);
    DeleteObject(a); DeleteObject(b);
    a = rg_rect(0, 0, 4, 2); b = rg_rect(0, 2, 6, 4);
    CombineRgn(a, a, b, RGN_OR);
    rg_say("rgn_stack_wider", "", a);
    DeleteObject(a); DeleteObject(b);
    a = rg_rect(0, 0, 3, 3); b = rg_rect(3, 0, 6, 3);
    CombineRgn(a, a, b, RGN_OR);
    rg_say("rgn_touching", "", a);
    DeleteObject(a); DeleteObject(b);
    a = rg_rect(0, 0, 2, 6); b = rg_rect(4, 0, 6, 6); e = rg_rect(2, 2, 4, 4);
    CombineRgn(a, a, b, RGN_OR);
    CombineRgn(a, a, e, RGN_OR);
    rg_say("rgn_h_shape", "", a);
    DeleteObject(a); DeleteObject(b); DeleteObject(e);
    a = rg_hole();
    rg_say("rgn_hole", "", a);
    b = rg_rect(1, 1, 8, 5);
    snprintf(head, sizeof head, "answer=%d", CombineRgn(b, b, a, RGN_XOR));
    rg_say("rgn_hole_xor", head, b);
    DeleteObject(b);
    b = rg_rect(0, 0, 9, 6);
    e = rg_rect(0, 0, 0, 0);
    snprintf(head, sizeof head, "answer=%d", CombineRgn(e, b, b, RGN_DIFF));
    rg_say("rgn_diff_self", head, e);
    DeleteObject(b); DeleteObject(e);

    /* 挪、改、比、点在不在、矩形碰不碰 */
    b = rg_hole();
    snprintf(head, sizeof head, "answer=%d", OffsetRgn(b, 2, -1));
    rg_say("rgn_offset", head, b);
    e = rg_rect(0, 0, 0, 0);
    snprintf(head, sizeof head, "answer=%d", OffsetRgn(e, 5, 5));
    rg_say("rgn_offset_empty", head, e);
    snprintf(head, sizeof head, "answer=%d", SetRectRgn(b, 1, 1, 2, 2));
    rg_say("rgn_setrect", head, b);
    snprintf(head, sizeof head, "answer=%d", SetRectRgn(b, 4, 4, 1, 1));
    rg_say("rgn_setrect_reversed", head, b);
    snprintf(head, sizeof head, "answer=%d", SetRectRgn(b, 2, 2, 2, 5));
    rg_say("rgn_setrect_empty", head, b);
    DeleteObject(b); DeleteObject(e);
    b = rg_hole(); d = rg_hole(); e = rg_rect(0, 0, 9, 6);
    {
        HRGN z1 = rg_rect(0, 0, 0, 0), z2 = rg_rect(5, 5, 5, 9);
        int same = EqualRgn(a, d), other = EqualRgn(a, e), empties = EqualRgn(z1, z2), bad;
        SetLastError(0);
        bad = EqualRgn(a, (HRGN)GetStockObject(BLACK_PEN));
        printf("Window/rgn_equal\tsame=%d other=%d empties=%d bad=%d error=%lu\n", same, other, empties, bad, (unsigned long)GetLastError());
        DeleteObject(z1); DeleteObject(z2);
    }
    {
        static const POINT pts[] = {{0, 0}, {8, 5}, {9, 0}, {0, 6}, {-1, 0}, {3, 2}, {2, 2}, {5, 3}, {6, 3}, {4, 4}};
        char text[200];
        size_t used = 0;
        for (i = 0; i < (int)(sizeof pts / sizeof pts[0]); i++)
            used += (size_t)snprintf(text + used, sizeof text - used, "%d", PtInRegion(a, pts[i].x, pts[i].y) != 0);
        printf("Window/rgn_pt\t%s\n", text);
    }
    {
        static const RECT rs[] = {{3, 2, 6, 4}, {2, 2, 4, 3}, {9, 0, 12, 3}, {8, 5, 9, 6}, {4, 3, 3, 2}, {0, 6, 9, 9}, {5, 3, 7, 4}};
        char text[200];
        size_t used = 0;
        for (i = 0; i < (int)(sizeof rs / sizeof rs[0]); i++)
            used += (size_t)snprintf(text + used, sizeof text - used, "%d", RectInRegion(a, &rs[i]) != 0);
        printf("Window/rgn_rectin_readonly\t%s\n", text);
    }
    {
        /* 同上，矩形放在能写的地方；反的那个问完再看还反不反 */
        RECT rs[] = {{3, 2, 6, 4}, {2, 2, 4, 3}, {9, 0, 12, 3}, {8, 5, 9, 6}, {4, 3, 3, 2}, {0, 6, 9, 9}, {5, 3, 7, 4}, {4, 4, 2, 1}};
        char text[200];
        size_t used = 0;
        for (i = 0; i < (int)(sizeof rs / sizeof rs[0]); i++)
            used += (size_t)snprintf(text + used, sizeof text - used, "%d", RectInRegion(a, &rs[i]) != 0);
        printf("Window/rgn_rectin\t%s after=%ld,%ld,%ld,%ld\n", text, (long)rs[7].left, (long)rs[7].top, (long)rs[7].right, (long)rs[7].bottom);
    }
    DeleteObject(a); DeleteObject(b); DeleteObject(d); DeleteObject(e);
    SetLastError(0);
    {
        RECT box = {7, 7, 7, 7};
        got = GetRgnBox(NULL, &box);
        printf("Window/rgn_bad_handle\tnull=%d error=%lu pen=%d box=%ld\n", got, (unsigned long)GetLastError(),
               GetRgnBox((HRGN)GetStockObject(BLACK_PEN), &box), (long)box.left);
    }

    /* 椭圆、圆角矩形、多边形、从矩形清单建 */
    {
        static const int el[][4] = {{0, 0, 10, 8}, {0, 0, 7, 7}, {0, 0, 1, 1}, {0, 0, 2, 3}, {0, 0, 16, 16}, {2, 1, 5, 9}, {0, 0, 3, 3},
                                    {0, 0, 10, 10}, {0, 0, 9, 9}, {0, 0, 4, 4}, {0, 0, 5, 5}, {0, 0, 6, 6}, {0, 0, 8, 8}, {0, 0, 2, 2},
                                    {0, 0, 4, 6}, {0, 0, 20, 10}, {1, 1, 12, 9}, {0, 0, 3, 4}, {0, 0, 6, 5}, {0, 0, 12, 12}, {0, 0, 11, 11},
                                    {0, 0, 13, 7}, {0, 0, 24, 18}, {10, 8, 0, 0}, {0, 0, 7, 12}, {-3, -2, 5, 6}};
        for (i = 0; i < (int)(sizeof el / sizeof el[0]); i++) {
            char key[40];
            a = CreateEllipticRgn(el[i][0], el[i][1], el[i][2], el[i][3]);
            snprintf(key, sizeof key, "rgn_ellipse_%d", i);
            if (a) rg_say(key, "", a);
            else printf("Window/%s\tnone\n", key);
            if (a) DeleteObject(a);
        }
    }
    {
        static const int rr[][6] = {{0, 0, 20, 12, 6, 6}, {0, 0, 10, 10, 0, 0}, {0, 0, 10, 10, 20, 20}, {0, 0, 12, 8, 4, 2}, {0, 0, 9, 9, 3, 3},
                                    {0, 0, 10, 10, 10, 10}, {0, 0, 10, 10, 9, 9}, {0, 0, 10, 10, 4, 4}, {0, 0, 10, 10, 5, 5}, {0, 0, 12, 8, 3, 3},
                                    {0, 0, 20, 12, 7, 5}, {0, 0, 16, 10, 8, 2}, {0, 0, 10, 10, 1, 1}, {0, 0, 10, 10, 2, 2}, {0, 0, 10, 10, -4, -4},
                                    {12, 8, 0, 0, 4, 4}, {0, 0, 30, 20, 12, 8}};
        for (i = 0; i < (int)(sizeof rr / sizeof rr[0]); i++) {
            char key[40];
            a = CreateRoundRectRgn(rr[i][0], rr[i][1], rr[i][2], rr[i][3], rr[i][4], rr[i][5]);
            snprintf(key, sizeof key, "rgn_roundrect_%d", i);
            if (a) rg_say(key, "", a);
            else printf("Window/%s\tnone\n", key);
            if (a) DeleteObject(a);
        }
    }
    {
        static const POINT tri[] = {{0, 0}, {8, 0}, {0, 6}};
        static const POINT star[] = {{5, 0}, {8, 10}, {0, 4}, {10, 4}, {2, 10}};
        a = CreatePolygonRgn(tri, 3, ALTERNATE);
        rg_say("rgn_polygon_triangle", "", a);
        DeleteObject(a);
        a = CreatePolygonRgn(star, 5, ALTERNATE);
        rg_say("rgn_polygon_star_alternate", "", a);
        DeleteObject(a);
        a = CreatePolygonRgn(star, 5, WINDING);
        rg_say("rgn_polygon_star_winding", "", a);
        DeleteObject(a);
    }
    {
        union { RGNDATA d; char room[sizeof(RGNDATAHEADER) + 4 * sizeof(RECT)]; } in;
        RECT *rs = (RECT *)in.d.Buffer;
        memset(&in, 0, sizeof in);
        in.d.rdh.dwSize = sizeof(RGNDATAHEADER);
        in.d.rdh.iType = RDH_RECTANGLES;
        in.d.rdh.nCount = 3;
        SetRect(&rs[0], 8, 0, 9, 1);
        SetRect(&rs[1], 0, 0, 4, 4);
        SetRect(&rs[2], 2, 2, 6, 6);
        SetRect(&in.d.rdh.rcBound, 0, 0, 1, 1);
        a = ExtCreateRegion(NULL, sizeof in, &in.d);
        if (a) rg_say("rgn_ext_create", "", a);
        else printf("Window/rgn_ext_create\tnone error=%lu\n", (unsigned long)GetLastError());
        if (a) DeleteObject(a);
        in.d.rdh.nCount = 0;
        a = ExtCreateRegion(NULL, sizeof in, &in.d);
        if (a) rg_say("rgn_ext_create_none", "", a);
        else printf("Window/rgn_ext_create_none\tnone\n");
        if (a) DeleteObject(a);
        in.d.rdh.nCount = 1;
        in.d.rdh.dwSize = 8;
        SetLastError(0);
        a = ExtCreateRegion(NULL, sizeof in, &in.d);
        printf("Window/rgn_ext_create_bad\tmade=%d error=%lu\n", a != NULL, (unsigned long)GetLastError());
        if (a) DeleteObject(a);
        {
            /* 头不对的几种：dwSize 8、40，iType 0，个数比给的字节多，字节数只够头 */
            static const struct { const char *name; DWORD size, type, count, bytes; } bad[] = {
                {"size8", 8, RDH_RECTANGLES, 2, sizeof in}, {"size40", 40, RDH_RECTANGLES, 2, sizeof in},
                {"type0", sizeof(RGNDATAHEADER), 0, 2, sizeof in}, {"count_over", sizeof(RGNDATAHEADER), RDH_RECTANGLES, 9, sizeof in},
                {"bytes_head", sizeof(RGNDATAHEADER), RDH_RECTANGLES, 2, sizeof(RGNDATAHEADER)},
                {"bytes_short", sizeof(RGNDATAHEADER), RDH_RECTANGLES, 2, sizeof(RGNDATAHEADER) + sizeof(RECT)},
            };
            for (i = 0; i < (int)(sizeof bad / sizeof bad[0]); i++) {
                char key[48];
                in.d.rdh.dwSize = bad[i].size;
                in.d.rdh.iType = bad[i].type;
                in.d.rdh.nCount = bad[i].count;
                SetLastError(0);
                a = ExtCreateRegion(NULL, bad[i].bytes, &in.d);
                snprintf(key, sizeof key, "rgn_ext_bad_%s", bad[i].name);
                if (a) {
                    char head2[40];
                    snprintf(head2, sizeof head2, "error=%lu", (unsigned long)GetLastError());
                    rg_say(key, head2, a);
                    DeleteObject(a);
                } else {
                    printf("Window/%s\tnone error=%lu\n", key, (unsigned long)GetLastError());
                }
            }
        }
    }
}

static void rg_draw(void)
{
    char head[80];
    HRGN a = rg_hole(), e;
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0));
    int got;

    rg_reset();
    got = FillRgn(rg_dc, a, red);
    snprintf(head, sizeof head, "answer=%d", got);
    rg_say_rows("rgn_draw_fill", head);
    rg_reset();
    SelectObject(rg_dc, red);
    got = PaintRgn(rg_dc, a);
    snprintf(head, sizeof head, "answer=%d", got);
    rg_say_rows("rgn_draw_paint", head);
    rg_reset();
    got = FrameRgn(rg_dc, a, (HBRUSH)GetStockObject(BLACK_BRUSH), 1, 1);
    snprintf(head, sizeof head, "answer=%d", got);
    rg_say_rows("rgn_draw_frame", head);
    rg_reset();
    got = FrameRgn(rg_dc, a, (HBRUSH)GetStockObject(BLACK_BRUSH), 2, 1);
    snprintf(head, sizeof head, "answer=%d", got);
    rg_say_rows("rgn_draw_frame_wide", head);
    rg_reset();
    e = rg_rect(1, 1, 5, 3);
    got = InvertRgn(rg_dc, e);
    snprintf(head, sizeof head, "answer=%d", got);
    rg_say_rows("rgn_draw_invert", head);
    DeleteObject(e);
    rg_reset();
    e = CreateEllipticRgn(0, 0, 10, 8);
    FillRgn(rg_dc, e, (HBRUSH)GetStockObject(BLACK_BRUSH));
    rg_say_rows("rgn_draw_ellipse", "");
    DeleteObject(e);
    rg_reset();
    SetViewportOrgEx(rg_dc, 3, 1, NULL);
    FillRgn(rg_dc, a, (HBRUSH)GetStockObject(BLACK_BRUSH));
    rg_say_rows("rgn_draw_viewport", "");
    rg_reset();
    DeleteObject(a);
    DeleteObject(red);
}

static void rg_clip_head(char *at, size_t n, int answer)
{
    RECT box;
    int got;
    HRGN r = rg_rect(0, 0, 0, 0);
    char text[600];
    SetRectEmpty(&box);
    got = GetClipBox(rg_dc, &box);
    if (GetClipRgn(rg_dc, r) == 1) rg_text(text, sizeof text, r);
    else snprintf(text, sizeof text, "none");
    snprintf(at, n, "answer=%d box=%d:%ld,%ld,%ld,%ld clip=%s", answer, got, (long)box.left, (long)box.top, (long)box.right, (long)box.bottom, text);
    DeleteObject(r);
}

static void rg_clip_case(const char *key, int answer)
{
    char head[700];
    rg_clip_head(head, sizeof head, answer);
    rg_clear();
    PatBlt(rg_dc, -50, -50, 200, 200, BLACKNESS);
    rg_say_rows(key, head);
    rg_reset();
}

static void rg_clip(void)
{
    char head[700];
    HRGN a, b, r = rg_rect(0, 0, 0, 0);
    int got, i, kind;
    static const struct { const char *name; int mode; } modes[] = {
        {"and", RGN_AND}, {"or", RGN_OR}, {"xor", RGN_XOR}, {"diff", RGN_DIFF}, {"copy", RGN_COPY},
    };

    rg_reset();
    {
        RECT box;
        SetRectEmpty(&box);
        got = GetClipBox(rg_dc, &box);
        printf("Window/clip_fresh\tclip=%d box=%d:%ld,%ld,%ld,%ld meta=%d api=%d", GetClipRgn(rg_dc, r), got, (long)box.left, (long)box.top,
               (long)box.right, (long)box.bottom, GetMetaRgn(rg_dc, r), GetRandomRgn(rg_dc, r, 3));
        kind = GetRandomRgn(rg_dc, r, SYSRGN);
        rg_text(head, sizeof head, r);
        printf(" sys=%d %s\n", kind, head);
    }

    a = rg_hole();
    got = SelectClipRgn(rg_dc, a);
    SetRectRgn(a, 0, 0, 1, 1);
    DeleteObject(a);
    rg_clip_case("clip_select", got);
    rg_clip_case("clip_after_reset", SelectClipRgn(rg_dc, NULL));

    rg_clip_case("clip_intersect", IntersectClipRect(rg_dc, 2, 1, 10, 7));
    got = IntersectClipRect(rg_dc, 2, 1, 10, 7);
    got = got * 10 + IntersectClipRect(rg_dc, 5, 0, 16, 8);
    rg_clip_case("clip_intersect_twice", got);
    rg_clip_case("clip_intersect_reversed", IntersectClipRect(rg_dc, 10, 7, 2, 1));
    rg_clip_case("clip_intersect_beyond", IntersectClipRect(rg_dc, -5, -5, 100, 100));
    rg_clip_case("clip_exclude", ExcludeClipRect(rg_dc, 4, 2, 8, 5));
    rg_clip_case("clip_exclude_all", ExcludeClipRect(rg_dc, -1, -1, 20, 20));
    got = IntersectClipRect(rg_dc, 0, 0, 8, 8);
    got = got * 10 + ExcludeClipRect(rg_dc, 2, 2, 4, 4);
    rg_clip_case("clip_intersect_exclude", got);
    /* IntersectClipRect 答几：交成空的、交在挖了洞的里面、交完还挖着洞；ExcludeClipRect 去掉一条剩一个矩形 */
    rg_clip_case("clip_intersect_empty", IntersectClipRect(rg_dc, 20, 20, 30, 30));
    got = ExcludeClipRect(rg_dc, 2, 2, 4, 4);
    got = got * 10 + IntersectClipRect(rg_dc, 0, 0, 2, 8);
    rg_clip_case("clip_intersect_simple_after_hole", got);
    got = ExcludeClipRect(rg_dc, 2, 2, 4, 4);
    got = got * 10 + IntersectClipRect(rg_dc, 0, 0, 8, 8);
    rg_clip_case("clip_intersect_keeps_hole", got);
    rg_clip_case("clip_exclude_band", ExcludeClipRect(rg_dc, 0, 4, 16, 8));
    got = IntersectClipRect(rg_dc, 0, 0, 8, 8);
    got = got * 10 + IntersectClipRect(rg_dc, 8, 0, 9, 8);
    rg_clip_case("clip_intersect_to_empty", got);

    for (i = 0; i < 5; i++) {
        char key[40];
        b = rg_rect(4, 4, 12, 12);
        IntersectClipRect(rg_dc, 0, 0, 8, 8);
        snprintf(key, sizeof key, "clip_ext_%s", modes[i].name);
        rg_clip_case(key, ExtSelectClipRgn(rg_dc, b, modes[i].mode));
        snprintf(key, sizeof key, "clip_ext_fresh_%s", modes[i].name);
        rg_clip_case(key, ExtSelectClipRgn(rg_dc, b, modes[i].mode));
        DeleteObject(b);
    }
    IntersectClipRect(rg_dc, 0, 0, 8, 8);
    SetLastError(0);
    got = ExtSelectClipRgn(rg_dc, NULL, RGN_AND);
    snprintf(head, sizeof head, "and=%d error=%lu", got, (unsigned long)GetLastError());
    printf("Window/clip_ext_null_and\t%s\n", head);
    rg_clip_case("clip_ext_null_copy", ExtSelectClipRgn(rg_dc, NULL, RGN_COPY));
    SetLastError(0);
    b = rg_rect(1, 1, 2, 2);
    got = ExtSelectClipRgn(rg_dc, b, 0);
    printf("Window/clip_ext_bad_mode\tanswer=%d error=%lu\n", got, (unsigned long)GetLastError());
    DeleteObject(b);
    rg_reset();

    got = OffsetClipRgn(rg_dc, 3, 1);
    rg_clip_case("clip_offset_none", got);
    IntersectClipRect(rg_dc, 0, 0, 4, 4);
    rg_clip_case("clip_offset", OffsetClipRgn(rg_dc, 3, 1));

    a = rg_hole();
    SelectClipRgn(rg_dc, a);
    {
        static const POINT pts[] = {{0, 0}, {3, 2}, {8, 5}, {9, 0}, {2, 3}};
        static const RECT rs[] = {{3, 2, 6, 4}, {2, 2, 4, 3}, {9, 0, 12, 3}, {12, 0, 9, 3}};
        char text[40];
        size_t used = 0;
        for (i = 0; i < 5; i++) used += (size_t)snprintf(text + used, sizeof text - used, "%d", PtVisible(rg_dc, pts[i].x, pts[i].y));
        used += (size_t)snprintf(text + used, sizeof text - used, " ");
        for (i = 0; i < 4; i++) used += (size_t)snprintf(text + used, sizeof text - used, "%d", RectVisible(rg_dc, &rs[i]));
        printf("Window/clip_visible\t%s\n", text);
    }
    rg_reset();
    {
        static const POINT pts[] = {{0, 0}, {15, 7}, {16, 0}, {-1, 3}};
        static const RECT rs[] = {{0, 0, 1, 1}, {16, 0, 20, 3}, {-5, -5, 0, 0}, {15, 7, 30, 30}};
        char text[40];
        size_t used = 0;
        for (i = 0; i < 4; i++) used += (size_t)snprintf(text + used, sizeof text - used, "%d", PtVisible(rg_dc, pts[i].x, pts[i].y));
        used += (size_t)snprintf(text + used, sizeof text - used, " ");
        for (i = 0; i < 4; i++) used += (size_t)snprintf(text + used, sizeof text - used, "%d", RectVisible(rg_dc, &rs[i]));
        printf("Window/clip_visible_none\t%s\n", text);
    }

    /* 存起来、恢复 */
    {
        int s1, s2, s3, r1, r2, r3, again;
        IntersectClipRect(rg_dc, 0, 0, 8, 8);
        s1 = SaveDC(rg_dc);
        IntersectClipRect(rg_dc, 4, 0, 16, 8);
        s2 = SaveDC(rg_dc);
        ExcludeClipRect(rg_dc, 5, 2, 7, 4);
        s3 = SaveDC(rg_dc);
        SetViewportOrgEx(rg_dc, 1, 1, NULL);
        r1 = RestoreDC(rg_dc, -1);
        rg_clip_head(head, sizeof head, r1);
        printf("Window/clip_restore_last\tsaved=%d,%d,%d %s\n", s1, s2, s3, head);
        r2 = RestoreDC(rg_dc, s2);
        rg_clip_head(head, sizeof head, r2);
        printf("Window/clip_restore_level\t%s\n", head);
        SetLastError(0);
        r3 = RestoreDC(rg_dc, 5);
        {
            unsigned long e5 = GetLastError();
            int zero;
            SetLastError(0);
            zero = RestoreDC(rg_dc, 0);
            printf("Window/clip_restore_bad\tanswer=%d error=%lu zero=%d error0=%lu\n", r3, e5, zero, (unsigned long)GetLastError());
        }
        r3 = RestoreDC(rg_dc, s1);
        again = SaveDC(rg_dc);
        rg_clip_head(head, sizeof head, r3);
        printf("Window/clip_restore_first\tagain=%d %s\n", again, head);
        RestoreDC(rg_dc, -1);
        SetLastError(0);
        r3 = RestoreDC(rg_dc, -1);
        printf("Window/clip_restore_empty\tanswer=%d error=%lu\n", r3, (unsigned long)GetLastError());
        rg_reset();
        s1 = SaveDC(rg_dc);
        SelectObject(rg_dc, GetStockObject(WHITE_BRUSH));
        SetViewportOrgEx(rg_dc, 2, 2, NULL);
        RestoreDC(rg_dc, s1);
        {
            POINT org = {9, 9};
            GetViewportOrgEx(rg_dc, &org);
            printf("Window/clip_restore_state\tbrush_black=%d org=%ld,%ld\n", GetCurrentObject(rg_dc, OBJ_BRUSH) == GetStockObject(BLACK_BRUSH),
                   (long)org.x, (long)org.y);
        }
        rg_reset();
    }

    /* 视口原点、窗口原点：裁剪记在设备坐标里，GetClipBox 答逻辑坐标 */
    SetViewportOrgEx(rg_dc, 3, 2, NULL);
    rg_clip_head(head, sizeof head, IntersectClipRect(rg_dc, 0, 0, 4, 4));
    rg_clear();
    PatBlt(rg_dc, -50, -50, 200, 200, BLACKNESS);
    {
        POINT p[2] = {{0, 0}, {5, 5}};
        char text[400];
        LPtoDP(rg_dc, p, 2);
        rg_rows(text, sizeof text);
        printf("Window/clip_viewport\tlp2dp=%ld,%ld,%ld,%ld %s %s\n", (long)p[0].x, (long)p[0].y, (long)p[1].x, (long)p[1].y, head, text);
    }
    rg_reset();
    SetWindowOrgEx(rg_dc, 1, 1, NULL);
    SetViewportOrgEx(rg_dc, 4, 0, NULL);
    rg_clip_head(head, sizeof head, ExcludeClipRect(rg_dc, 0, 0, 2, 2));
    rg_clear();
    PatBlt(rg_dc, 0, 0, 6, 4, BLACKNESS);
    {
        POINT p[2] = {{0, 0}, {5, 5}};
        char text[400];
        DPtoLP(rg_dc, p, 2);
        rg_rows(text, sizeof text);
        printf("Window/clip_window_org\tdp2lp=%ld,%ld,%ld,%ld %s %s\n", (long)p[0].x, (long)p[0].y, (long)p[1].x, (long)p[1].y, head, text);
    }
    rg_reset();
    a = rg_rect(0, 0, 4, 4);
    SetViewportOrgEx(rg_dc, 3, 2, NULL);
    got = SelectClipRgn(rg_dc, a);
    DeleteObject(a);
    rg_clip_case("clip_select_viewport", got);
    SetMapMode(rg_dc, MM_ANISOTROPIC);
    SetWindowExtEx(rg_dc, 2, 2, NULL);
    SetViewportExtEx(rg_dc, 1, 1, NULL);
    {
        POINT p[1] = {{4, 6}};
        char text[400];
        LPtoDP(rg_dc, p, 1);
        rg_clear();
        PatBlt(rg_dc, 2, 2, 8, 6, BLACKNESS);
        rg_rows(text, sizeof text);
        printf("Window/clip_scaled\tlp2dp=%ld,%ld %s\n", (long)p[0].x, (long)p[0].y, text);
    }
    rg_reset();

    /* 裁剪下画线、拷位图、换位图 */
    a = rg_hole();
    SelectClipRgn(rg_dc, a);
    DeleteObject(a);
    MoveToEx(rg_dc, 0, 3, NULL);
    LineTo(rg_dc, 16, 3);
    MoveToEx(rg_dc, 4, 0, NULL);
    LineTo(rg_dc, 4, 8);
    rg_say_rows("clip_line", "");
    rg_clear();
    {
        HDC src = CreateCompatibleDC(rg_dc);
        HBITMAP sb = CreateCompatibleBitmap(rg_dc, 16, 8), so = (HBITMAP)SelectObject(src, sb);
        PatBlt(src, 0, 0, 16, 8, BLACKNESS);
        BitBlt(rg_dc, 0, 0, 16, 8, src, 0, 0, SRCCOPY);
        rg_say_rows("clip_bitblt", "");
        rg_clear();
        StretchBlt(rg_dc, 0, 0, 16, 8, src, 0, 0, 8, 4, SRCCOPY);
        rg_say_rows("clip_stretch", "");
        SelectObject(src, so);
        DeleteObject(sb);
        DeleteDC(src);
    }
    rg_clear();
    {
        void *bits2;
        HBITMAP other = memdc_dib(rg_dc, 4, 4, &bits2), back;
        back = (HBITMAP)SelectObject(rg_dc, other);
        rg_clip_head(head, sizeof head, 0);
        SelectObject(rg_dc, back);
        DeleteObject(other);
        printf("Window/clip_bitmap_change\t%s\n", head);
    }
    {
        /* 元区域只有 RestoreDC 清得掉：先存 */
        HRGN meta = rg_rect(0, 0, 0, 0);
        int saved = SaveDC(rg_dc);
        got = SetMetaRgn(rg_dc);
        kind = GetMetaRgn(rg_dc, meta);
        rg_text(head, sizeof head, meta);
        printf("Window/clip_meta\tanswer=%d meta=%d %s clip=%d\n", got, kind, head, GetClipRgn(rg_dc, r));
        rg_clip_case("clip_meta_more", IntersectClipRect(rg_dc, 0, 0, 3, 8));
        RestoreDC(rg_dc, saved);
        rg_reset();
        DeleteObject(meta);
    }
    DeleteObject(r);
}

/* 真窗口的 DC：系统区域减去客户区（或者窗口）左上角 */
static HWND rg_parent, rg_child;

static void rg_window_text(char *at, size_t n, HDC dc, POINT origin)
{
    HRGN r = rg_rect(0, 0, 0, 0);
    RECT box;
    int kind, clip, got;
    char text[600];
    SetRectEmpty(&box);
    got = GetClipBox(dc, &box);
    kind = GetRandomRgn(dc, r, SYSRGN);
    OffsetRgn(r, -origin.x, -origin.y);
    rg_text(text, sizeof text, r);
    clip = GetClipRgn(dc, r);
    snprintf(at, n, "box=%d:%ld,%ld,%ld,%ld clip=%d sys=%d %s", got, (long)box.left, (long)box.top, (long)box.right, (long)box.bottom, clip,
             kind, text);
    DeleteObject(r);
}

static void rg_pump(void)
{
    MSG m;
    DWORD start = GetTickCount();
    while (GetTickCount() - start < 60) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
        Sleep(5);
    }
}

static void rg_windows(void)
{
    WNDCLASSEXW wc;
    char text[900];
    int variant;
    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = DefWindowProcW; wc.hInstance = GetModuleHandleW(NULL);
    wc.hbrBackground = (HBRUSH)GetStockObject(WHITE_BRUSH); wc.lpszClassName = L"KeainieRegionProbe";
    RegisterClassExW(&wc);
    for (variant = 0; variant < 2; variant++) {
        HDC dc;
        POINT origin = {0, 0};
        RECT wr;
        const char *name = variant ? "clipchildren" : "plain";
        rg_parent = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, wc.lpszClassName, L"region", WS_POPUP | WS_VISIBLE | (variant ? WS_CLIPCHILDREN : 0),
                                    60, 60, 120, 80, NULL, NULL, wc.hInstance, NULL);
        rg_child = CreateWindowExW(0, wc.lpszClassName, L"child", WS_CHILD | WS_VISIBLE, 10, 10, 30, 20, rg_parent, NULL, wc.hInstance, NULL);
        if (!rg_parent || !rg_child) { printf("Window/clip_window_%s\tfailed\n", name); return; }
        rg_pump();
        ClientToScreen(rg_parent, &origin);
        dc = GetDC(rg_parent);
        rg_window_text(text, sizeof text, dc, origin);
        ReleaseDC(rg_parent, dc);
        printf("Window/clip_window_%s\t%s\n", name, text);
        if (!variant) {
            HRGN up = rg_rect(0, 0, 0, 0), hole = rg_hole();
            PAINTSTRUCT ps;
            RECT r1 = {5, 5, 15, 15}, r2 = {40, 30, 50, 40}, part = {0, 0, 5, 5};
            int kind;
            dc = GetWindowDC(rg_parent);
            GetWindowRect(rg_parent, &wr);
            origin.x = wr.left; origin.y = wr.top;
            rg_window_text(text, sizeof text, dc, origin);
            ReleaseDC(rg_parent, dc);
            printf("Window/clip_window_whole\t%s\n", text);
            origin.x = origin.y = 0;
            ClientToScreen(rg_child, &origin);
            dc = GetDC(rg_child);
            rg_window_text(text, sizeof text, dc, origin);
            ReleaseDC(rg_child, dc);
            printf("Window/clip_window_child\t%s\n", text);

            ValidateRect(rg_parent, NULL);
            InvalidateRect(rg_parent, &r1, FALSE);
            InvalidateRect(rg_parent, &r2, FALSE);
            kind = GetUpdateRgn(rg_parent, up, FALSE);
            rg_text(text, sizeof text, up);
            printf("Window/update_rgn_two\tanswer=%d %s\n", kind, text);
            origin.x = origin.y = 0;
            ClientToScreen(rg_parent, &origin);
            dc = BeginPaint(rg_parent, &ps);
            rg_window_text(text, sizeof text, dc, origin);
            printf("Window/clip_beginpaint\tpaint=%ld,%ld,%ld,%ld %s\n", (long)ps.rcPaint.left, (long)ps.rcPaint.top, (long)ps.rcPaint.right,
                   (long)ps.rcPaint.bottom, text);
            EndPaint(rg_parent, &ps);
            kind = GetUpdateRgn(rg_parent, up, FALSE);
            printf("Window/update_rgn_after_paint\tanswer=%d\n", kind);
            printf("Window/update_rgn_invalidate\tanswer=%d", InvalidateRgn(rg_parent, hole, FALSE));
            kind = GetUpdateRgn(rg_parent, up, FALSE);
            rg_text(text, sizeof text, up);
            printf(" kind=%d %s", kind, text);
            ValidateRect(rg_parent, &part);
            kind = GetUpdateRgn(rg_parent, up, FALSE);
            rg_text(text, sizeof text, up);
            printf(" validated=%d %s\n", kind, text);
            {
                HRGN keep = rg_rect(2, 1, 6, 3);
                printf("Window/update_rgn_validate\tanswer=%d", ValidateRgn(rg_parent, keep));
                kind = GetUpdateRgn(rg_parent, up, FALSE);
                rg_text(text, sizeof text, up);
                printf(" kind=%d %s\n", kind, text);
                DeleteObject(keep);
            }
            ValidateRect(rg_parent, NULL);
            DeleteObject(up);
            DeleteObject(hole);
        }
        DestroyWindow(rg_parent);
    }
}

/* 鼠标捕获：谁收到 WM_CAPTURECHANGED、lParam 是谁 */
static HWND cap_a, cap_b, cap_c;
static char cap_log[400];
static size_t cap_used;
static int cap_moves, cap_x, cap_y;

static const char *cap_name(HWND h)
{
    if (!h) return "0";
    if (h == cap_a) return "a";
    if (h == cap_b) return "b";
    if (h == cap_c) return "c";
    return "?";
}

static LRESULT CALLBACK cap_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_CAPTURECHANGED && cap_used + 16 < sizeof cap_log)
        cap_used += (size_t)snprintf(cap_log + cap_used, sizeof cap_log - cap_used, "%s%s<%s", cap_used ? "," : "", cap_name(w), cap_name((HWND)lp));
    if (m == WM_MOUSEMOVE && w == cap_a) {
        cap_moves++;
        cap_x = (short)LOWORD(lp);
        cap_y = (short)HIWORD(lp);
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void cap_take(char *at, size_t n)
{
    snprintf(at, n, "%s", cap_used ? cap_log : "-");
    cap_used = 0;
    cap_log[0] = 0;
}

static char cap_other_text[80];

static DWORD WINAPI cap_other(void *p)
{
    GUITHREADINFO gi;
    DWORD main_thread = (DWORD)(ULONG_PTR)p;
    memset(&gi, 0, sizeof gi);
    gi.cbSize = sizeof gi;
    GetGUIThreadInfo(main_thread, &gi);
    snprintf(cap_other_text, sizeof cap_other_text, "here=%s main=%s", cap_name(GetCapture()), cap_name(gi.hwndCapture));
    return 1;
}

static void rg_capture(void)
{
    WNDCLASSEXW wc;
    char log[400];
    HWND before, r1, r2;
    BOOL rel;
    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = cap_proc; wc.hInstance = GetModuleHandleW(NULL);
    wc.hbrBackground = (HBRUSH)GetStockObject(WHITE_BRUSH); wc.lpszClassName = L"KeainieCaptureProbe";
    RegisterClassExW(&wc);
    cap_a = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, wc.lpszClassName, L"a", WS_POPUP | WS_VISIBLE, 60, 60, 120, 80, NULL, NULL, wc.hInstance, NULL);
    cap_b = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, wc.lpszClassName, L"b", WS_POPUP | WS_VISIBLE, 300, 60, 60, 40, NULL, NULL,
                            wc.hInstance, NULL);
    cap_c = CreateWindowExW(0, wc.lpszClassName, L"c", WS_CHILD | WS_VISIBLE, 5, 5, 20, 20, cap_a, NULL, wc.hInstance, NULL);
    if (!cap_a || !cap_b || !cap_c) { printf("Window/capture\tfailed\n"); return; }
    SetForegroundWindow(cap_a);
    rg_pump();
    cap_take(log, sizeof log);

    before = GetCapture();
    r1 = SetCapture(cap_a);
    printf("Window/capture_set\tbefore=%s answer=%s now=%s", cap_name(before), cap_name(r1), cap_name(GetCapture()));
    cap_take(log, sizeof log);
    printf(" changed=%s\n", log);
    {
        HANDLE t = CreateThread(NULL, 0, cap_other, (void *)(ULONG_PTR)GetCurrentThreadId(), 0, NULL);
        DWORD code = 0;
        WaitForSingleObject(t, 5000);
        GetExitCodeThread(t, &code);
        CloseHandle(t);
        printf("Window/capture_other_thread\t%s\n", code ? cap_other_text : "none");
    }
    r1 = SetCapture(cap_a);
    cap_take(log, sizeof log);
    printf("Window/capture_same\tanswer=%s changed=%s\n", cap_name(r1), log);
    r2 = SetCapture(cap_b);
    cap_take(log, sizeof log);
    printf("Window/capture_switch\tanswer=%s now=%s changed=%s\n", cap_name(r2), cap_name(GetCapture()), log);
    r2 = SetCapture(cap_c);
    cap_take(log, sizeof log);
    printf("Window/capture_child\tanswer=%s now=%s changed=%s\n", cap_name(r2), cap_name(GetCapture()), log);
    rel = ReleaseCapture();
    cap_take(log, sizeof log);
    printf("Window/capture_release\tanswer=%d now=%s changed=%s", rel, cap_name(GetCapture()), log);
    rel = ReleaseCapture();
    cap_take(log, sizeof log);
    printf(" again=%d changed=%s\n", rel, log);
    SetCapture(cap_a);
    cap_take(log, sizeof log);
    r1 = SetCapture(NULL);
    cap_take(log, sizeof log);
    printf("Window/capture_set_null\tanswer=%s now=%s changed=%s\n", cap_name(r1), cap_name(GetCapture()), log);
    ReleaseCapture();
    cap_take(log, sizeof log);

    /* 抓着时把光标挪到同一条线程的另一扇窗口 b 上：消息还给抓着的 a，坐标是 a 的客户区坐标（别的线程的窗口上要按着键才给，文档「SetCapture」） */
    SetCapture(cap_a);
    cap_take(log, sizeof log);
    cap_moves = 0;
    SetCursorPos(330, 80);
    rg_pump();
    printf("Window/capture_mouse\tmoves=%d at=%d,%d", cap_moves > 0, cap_x, cap_y);
    ReleaseCapture();
    cap_take(log, sizeof log);
    cap_moves = 0;
    SetCursorPos(335, 85);
    rg_pump();
    printf(" released_moves=%d\n", cap_moves);

    SetCapture(cap_a);
    ShowWindow(cap_a, SW_HIDE);
    cap_take(log, sizeof log);
    printf("Window/capture_hide\tnow=%s changed=%s\n", cap_name(GetCapture()), log);
    ShowWindow(cap_a, SW_SHOWNA);
    SetCapture(cap_c);
    cap_take(log, sizeof log);
    DestroyWindow(cap_c);
    {
        HWND now = GetCapture();
        cap_take(log, sizeof log);
        printf("Window/capture_destroy\tnow=%s changed=%s\n", now ? "something" : "0", log);
    }
    cap_c = NULL;
    ReleaseCapture();
    DestroyWindow(cap_a);
    DestroyWindow(cap_b);
    cap_take(log, sizeof log);
}

/* ExtCreatePen：建得出建不出、GetObject 读回来、画出来 */
static void ep_say(const char *key, HPEN p)
{
    union { EXTLOGPEN e; char room[256]; } u;
    LOGPEN lp;
    int need, got, small;
    DWORD error = GetLastError();
    if (!p) {
        printf("Window/%s\tnone error=%lu\n", key, (unsigned long)error);
        return;
    }
    memset(&u, 0x5a, sizeof u);
    need = GetObjectW(p, 0, NULL);
    got = GetObjectW(p, sizeof u, &u);
    small = GetObjectW(p, sizeof lp, &lp);
    printf("Window/%s\ttype=%lu need=%d got=%d logpen=%d style=%lX width=%lu brush=%u color=%06lX hatch=%lu entries=%lu", key,
           (unsigned long)GetObjectType(p), need, got, small, (unsigned long)u.e.elpPenStyle, (unsigned long)u.e.elpWidth,
           (unsigned)u.e.elpBrushStyle, (unsigned long)u.e.elpColor, (unsigned long)u.e.elpHatch, (unsigned long)u.e.elpNumEntries);
    if (u.e.elpNumEntries && u.e.elpNumEntries < 16) {
        DWORD i;
        for (i = 0; i < u.e.elpNumEntries; i++) printf("%s%lu", i ? "," : " =", (unsigned long)u.e.elpStyleEntry[i]);
    }
    printf("\n");
}

static void rg_pens(void)
{
    LOGBRUSH red = {BS_SOLID, RGB(255, 0, 0), 0}, black = {BS_SOLID, 0, 0}, hatch = {BS_HATCHED, RGB(0, 0, 255), HS_CROSS};
    static const DWORD dash[] = {3, 1};
    static const DWORD seventeen[17] = {1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
    HPEN p, old;
    char head[80];
#define EP(key, style, width, brush, n, entries)          \
    do {                                                  \
        SetLastError(0);                                  \
        p = ExtCreatePen(style, width, brush, n, entries); \
        ep_say(key, p);                                   \
        if (p) DeleteObject(p);                           \
    } while (0)
    EP("extpen_cosmetic", PS_COSMETIC | PS_SOLID, 1, &red, 0, NULL);
    EP("extpen_cosmetic_wide", PS_COSMETIC | PS_SOLID, 2, &red, 0, NULL);
    EP("extpen_cosmetic_zero", PS_COSMETIC | PS_SOLID, 0, &red, 0, NULL);
    EP("extpen_alternate", PS_COSMETIC | PS_ALTERNATE, 1, &black, 0, NULL);
    EP("extpen_alternate_geometric", PS_GEOMETRIC | PS_ALTERNATE, 1, &black, 0, NULL);
    EP("extpen_geometric", PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_FLAT | PS_JOIN_MITER, 3, &red, 0, NULL);
    EP("extpen_geometric_hatch", PS_GEOMETRIC | PS_SOLID, 3, &hatch, 0, NULL);
    EP("extpen_cosmetic_hatch", PS_COSMETIC | PS_SOLID, 1, &hatch, 0, NULL);
    EP("extpen_user", PS_COSMETIC | PS_USERSTYLE, 1, &black, 2, dash);
    EP("extpen_user_none", PS_COSMETIC | PS_USERSTYLE, 1, &black, 0, NULL);
    EP("extpen_user_seventeen", PS_COSMETIC | PS_USERSTYLE, 1, &black, 17, seventeen);
    EP("extpen_entries_not_user", PS_COSMETIC | PS_SOLID, 1, &black, 2, dash);
    EP("extpen_dot", PS_COSMETIC | PS_DOT, 1, &black, 0, NULL);
    EP("extpen_null", PS_COSMETIC | PS_NULL, 1, &black, 0, NULL);
    EP("extpen_bad_type", 0x00020000 | PS_SOLID, 1, &black, 0, NULL);
#undef EP

    rg_reset();
    p = ExtCreatePen(PS_COSMETIC | PS_ALTERNATE, 1, &black, 0, NULL);
    old = (HPEN)SelectObject(rg_dc, p);
    snprintf(head, sizeof head, "old_black=%d current=%d", old == GetStockObject(BLACK_PEN), GetCurrentObject(rg_dc, OBJ_PEN) == p);
    MoveToEx(rg_dc, 0, 1, NULL);
    LineTo(rg_dc, 16, 1);
    MoveToEx(rg_dc, 1, 3, NULL);
    LineTo(rg_dc, 1, 8);
    MoveToEx(rg_dc, 2, 3, NULL);
    LineTo(rg_dc, 7, 8);
    rg_say_rows("extpen_draw_alternate", head);
    rg_reset();
    SelectObject(rg_dc, p);
    SelectObject(rg_dc, GetStockObject(NULL_BRUSH));
    Rectangle(rg_dc, 1, 1, 11, 7);
    rg_say_rows("extpen_draw_alternate_rect", "");
    rg_reset();
    DeleteObject(p);
    p = ExtCreatePen(PS_COSMETIC | PS_USERSTYLE, 1, &black, 2, dash);
    SelectObject(rg_dc, p);
    MoveToEx(rg_dc, 0, 1, NULL);
    LineTo(rg_dc, 16, 1);
    LineTo(rg_dc, 16, 8);
    rg_say_rows("extpen_draw_user", "");
    rg_reset();
    DeleteObject(p);
    p = ExtCreatePen(PS_COSMETIC | PS_SOLID, 1, &red, 0, NULL);
    SelectObject(rg_dc, p);
    MoveToEx(rg_dc, 0, 2, NULL);
    LineTo(rg_dc, 10, 2);
    rg_say_rows("extpen_draw_cosmetic", "");
    rg_reset();
    DeleteObject(p);
    {
        static const struct { const char *name; DWORD cap; } caps[] = {
            {"flat", PS_ENDCAP_FLAT}, {"square", PS_ENDCAP_SQUARE}, {"round", PS_ENDCAP_ROUND},
        };
        int i;
        for (i = 0; i < 3; i++) {
            char key[40];
            p = ExtCreatePen(PS_GEOMETRIC | PS_SOLID | caps[i].cap, 3, &black, 0, NULL);
            SelectObject(rg_dc, p);
            MoveToEx(rg_dc, 3, 3, NULL);
            LineTo(rg_dc, 12, 3);
            snprintf(key, sizeof key, "extpen_draw_%s", caps[i].name);
            rg_say_rows(key, "");
            rg_reset();
            DeleteObject(p);
        }
    }
    p = ExtCreatePen(PS_GEOMETRIC | PS_DASH | PS_ENDCAP_FLAT, 2, &black, 0, NULL);
    SelectObject(rg_dc, p);
    MoveToEx(rg_dc, 0, 3, NULL);
    LineTo(rg_dc, 16, 3);
    rg_say_rows("extpen_draw_geometric_dash", "");
    rg_reset();
    DeleteObject(p);
}

/* 按钮、对话框画框用的：DrawFocusRect、DrawEdge、DrawFrameControl */
static void rg_edges(void)
{
    RECT r;
    char head[40];
    int got;
    static const struct { const char *name; UINT edge, flags; } edges[] = {
        {"raised", EDGE_RAISED, BF_RECT}, {"sunken", EDGE_SUNKEN, BF_RECT}, {"etched", EDGE_ETCHED, BF_RECT},
        {"bump", EDGE_BUMP, BF_RECT}, {"raised_soft", EDGE_RAISED, BF_RECT | BF_SOFT}, {"raised_middle", EDGE_RAISED, BF_RECT | BF_MIDDLE},
        {"raised_flat", EDGE_RAISED, BF_RECT | BF_FLAT}, {"sunken_mono", EDGE_SUNKEN, BF_RECT | BF_MONO}, {"diagonal", EDGE_RAISED, BF_DIAGONAL_ENDBOTTOMRIGHT},
    };
    int i;
    rg_reset();
    SetRect(&r, 1, 1, 11, 7);
    got = DrawFocusRect(rg_dc, &r);
    snprintf(head, sizeof head, "answer=%d", got);
    rg_say_rows("edge_focus", head);
    DrawFocusRect(rg_dc, &r);
    rg_say_rows("edge_focus_twice", "");
    rg_reset();
    for (i = 0; i < (int)(sizeof edges / sizeof edges[0]); i++) {
        char key[40];
        SetRect(&r, 1, 0, 13, 8);
        got = DrawEdge(rg_dc, &r, edges[i].edge, edges[i].flags);
        snprintf(key, sizeof key, "edge_%s", edges[i].name);
        snprintf(head, sizeof head, "answer=%d left=%ld,%ld,%ld,%ld", got, (long)r.left, (long)r.top, (long)r.right, (long)r.bottom);
        rg_say_rows(key, head);
        rg_reset();
    }
    {
        static const struct { const char *name; UINT type, state; } frames[] = {
            {"push", DFC_BUTTON, DFCS_BUTTONPUSH}, {"pushed", DFC_BUTTON, DFCS_BUTTONPUSH | DFCS_PUSHED},
            {"check", DFC_BUTTON, DFCS_BUTTONCHECK | DFCS_CHECKED}, {"close", DFC_CAPTION, DFCS_CAPTIONCLOSE},
        };
        for (i = 0; i < (int)(sizeof frames / sizeof frames[0]); i++) {
            char key[40];
            SetRect(&r, 0, 0, 13, 8);
            got = DrawFrameControl(rg_dc, &r, frames[i].type, frames[i].state);
            snprintf(key, sizeof key, "edge_frame_%s", frames[i].name);
            snprintf(head, sizeof head, "answer=%d", got);
            rg_say_rows(key, head);
            rg_reset();
        }
    }
}

static void probe_region(void)
{
    void *bits;
    rg_objects();
    rg_dc = CreateCompatibleDC(NULL);
    {
        BITMAPINFO bi;
        memset(&bi, 0, sizeof bi);
        bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        bi.bmiHeader.biWidth = RG_W;
        bi.bmiHeader.biHeight = -RG_H;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        bits = NULL;
        rg_bitmap = CreateDIBSection(rg_dc, &bi, DIB_RGB_COLORS, &bits, NULL, 0);
    }
    if (!rg_dc || !rg_bitmap || !bits) { printf("Window/rgn_dib\tfailed\n"); return; }
    rg_bits = (DWORD *)bits;
    rg_old_bitmap = (HBITMAP)SelectObject(rg_dc, rg_bitmap);
    rg_draw();
    rg_clip();
    rg_pens();
    rg_edges();
    SelectObject(rg_dc, rg_old_bitmap);
    DeleteObject(rg_bitmap);
    DeleteDC(rg_dc);
    rg_windows();
    rg_capture();
}
