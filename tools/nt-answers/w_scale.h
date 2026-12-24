/* SPDX-License-Identifier: MIT
 * 坐标放大、翻过来、转过的 DC 上的文字、图标、DIB、渐变、半透明，从右往左的布局，两端对齐（v5-93；文档「SetMapMode」
 * 「SetWorldTransform」「SetLayout」「SetTextJustification」「GetTextMetrics」「DrawIconEx」「SetDIBitsToDevice」）。
 * window.c 在 main 前、w_shapes.h 后包含这个文件（用 be_d、be_rows、SH）。 */

/* 0 不变，1 两倍，2 一半，3 y 朝上，4 横 1.5 倍，5 高级模式 1.5 倍，6 转过的 */
static void sc_mode(HDC d, int i)
{
    XFORM x = {1, 0, 0, 1, 0, 0};
    SetGraphicsMode(d, GM_ADVANCED);
    SetWorldTransform(d, &x);
    SetGraphicsMode(d, GM_COMPATIBLE);
    SetMapMode(d, MM_TEXT);
    SetViewportOrgEx(d, 0, 0, NULL);
    if (i >= 1 && i <= 4) {
        SetMapMode(d, MM_ANISOTROPIC);
        SetWindowExtEx(d, i == 2 || i == 4 ? 2 : 1, i == 2 ? 2 : 1, NULL);
        SetViewportExtEx(d, i == 1 ? 2 : i == 4 ? 3 : 1, i == 1 ? 2 : i == 3 ? -1 : 1, NULL);
        SetViewportOrgEx(d, 0, i == 3 ? 40 : 0, NULL);
    } else if (i >= 5) {
        SetGraphicsMode(d, GM_ADVANCED);
        if (i == 5) x.eM11 = x.eM22 = 1.5f;
        else x.eM11 = 0.8f, x.eM12 = 0.6f, x.eM21 = -0.6f, x.eM22 = 0.8f, x.eDx = 9.0f;
        SetWorldTransform(d, &x);
    }
}

/* 字画完以后，背景色（黄）和字占的那块 */
static void sc_box(HDC d, DWORD *px, int w, int h)
{
    int x, y, l = w, t = h, r = 0, b = 0;
    GdiFlush();
    (void)d;
    for (y = 0; y < h; y++)
        for (x = 0; x < w; x++)
            if ((px[y * w + x] & 0xffffff) != 0xffffff) {
                if (x < l) l = x;
                if (x >= r) r = x + 1;
                if (y < t) t = y;
                if (y >= b) b = y + 1;
            }
    if (r) printf("%d,%d,%d,%d", l, t, r, b);
    else printf("none");
}

static const char *const sc_names[] = {"plain", "twice", "half", "up", "wide", "advanced", "turned"};

static void probe_scale(void)
{
    enum { W = 240, H = 90 };
    DWORD *px;
    HDC d = CreateCompatibleDC(NULL);
    HBITMAP bm = be_dib(d, W, -H, 32, (void **)&px);
    HGDIOBJ was;
    int i, k;

    if (!bm) return;
    was = SelectObject(d, bm);
    SetBkColor(d, RGB(255, 255, 0));
    /* 文字：度量、多宽，画在哪 */
    for (i = 0; i < 7; i++) {
        static const int heights[] = {-20, 24, 0, -7};
        printf("Window/sc_text_%s\t", sc_names[i]);
        for (k = 0; k < 4; k++) {
            HFONT f = CreateFontW(heights[k], 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
            HGDIOBJ old;
            TEXTMETRICW tm;
            SIZE s;
            INT one[3], fit = 0, dx[12];
            ABC abc;
            RECT r = {0, 0, 0, 0};
            sc_mode(d, i);
            old = SelectObject(d, f);
            GetTextMetricsW(d, &tm);
            printf(" h%d=%ld,%ld,%ld,%ld,%ld,%ld", heights[k], tm.tmHeight, tm.tmAscent, tm.tmDescent, tm.tmInternalLeading, tm.tmExternalLeading, tm.tmAveCharWidth);
            GetTextExtentPoint32W(d, L"Hello, World", 12, &s);
            printf(":%ld,%ld", s.cx, s.cy);
            GetTextExtentExPointW(d, L"Hello, World", 12, 60, &fit, dx, &s);
            printf(":%d,%d,%d,%d", fit, dx[0], dx[4], dx[fit > 0 ? fit - 1 : 0]);
            GetCharWidth32W(d, 'A', 'C', one);
            printf(":%d,%d,%d", one[0], one[1], one[2]);
            GetCharABCWidthsW(d, 'j', 'j', &abc);
            printf(":%d,%u,%d", abc.abcA, abc.abcB, abc.abcC);
            DrawTextW(d, L"Hello\nWorld", -1, &r, DT_CALCRECT);
            printf(":%ld,%ld", r.right, r.bottom);
            SetMapMode(d, MM_TEXT);
            sc_mode(d, 0);
            PatBlt(d, 0, 0, W, H, WHITENESS);
            sc_mode(d, i);
            TextOutW(d, 3, 3, L"Hill", 4);
            printf(">");
            sc_box(d, px, W, H);
            /* 右下对齐、当前位置 */
            sc_mode(d, 0);
            PatBlt(d, 0, 0, W, H, WHITENESS);
            sc_mode(d, i);
            SetTextAlign(d, TA_RIGHT | TA_BASELINE | TA_UPDATECP);
            MoveToEx(d, 30, 24, NULL);
            TextOutW(d, 0, 0, L"Hill", 4);
            {
                POINT p;
                GetCurrentPositionEx(d, &p);
                printf(">");
                sc_box(d, px, W, H);
                printf("@%ld,%ld", p.x, p.y);
            }
            SetTextAlign(d, 0);
            SelectObject(d, old);
            DeleteObject(f);
        }
        printf("\n");
    }
    sc_mode(d, 0);

    /* 两端对齐 */
    {
        HFONT f = CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
        HGDIOBJ old = SelectObject(d, f);
        SIZE s;
        INT dx[7];
        BOOL ok;
        static const int extra[][2] = {{0, 0}, {9, 3}, {10, 3}, {11, 3}, {10, 0}, {-7, 3}, {2, 5}, {100, 1}};
        printf("Window/sc_justify\t");
        for (k = 0; k < 8; k++) {
            ok = SetTextJustification(d, extra[k][0], extra[k][1]);
            GetTextExtentPoint32W(d, L"a b c d", 7, &s);
            printf(" %d/%d=%d:%ld", extra[k][0], extra[k][1], ok, s.cx);
            GetTextExtentPoint32W(d, L"a b", 3, &s);
            printf(",%ld", s.cx);
            GetTextExtentPoint32W(d, L" c d", 4, &s);
            printf(",%ld", s.cx);
            SetTextJustification(d, extra[k][0], extra[k][1]);
            GetTextExtentExPointW(d, L"a b c d", 7, 0, NULL, dx, &s);
            printf(":%d,%d,%d,%d,%d,%d,%d", dx[0], dx[1], dx[2], dx[3], dx[4], dx[5], dx[6]);
            SetTextJustification(d, extra[k][0], extra[k][1]);
            PatBlt(d, 0, 0, W, H, WHITENESS);
            TextOutW(d, 3, 3, L"a b c d", 7);
            printf(">");
            sc_box(d, px, W, H);
            PatBlt(d, 0, 0, W, H, WHITENESS);
            TextOutW(d, 3, 3, L"a b", 3);
            printf(">");
            sc_box(d, px, W, H);
            SetTextJustification(d, 0, 0);
        }
        SetTextCharacterExtra(d, 2);
        SetTextJustification(d, 9, 3);
        GetTextExtentPoint32W(d, L"a b c d", 7, &s);
        printf(" extra=%ld", s.cx);
        SetTextCharacterExtra(d, 0);
        ok = SetTextJustification(d, 9, -1);
        GetTextExtentPoint32W(d, L"a b c d", 7, &s);
        printf(" neg=%d:%ld", ok, s.cx);
        SetTextJustification(d, 0, 0);
        printf("\n");
        SelectObject(d, old);
        DeleteObject(f);
    }
    SelectObject(d, was);
    DeleteObject(bm);
    DeleteDC(d);

    /* 图：图标、DIB、边框、渐变、半透明 */
    be_d = CreateCompatibleDC(NULL);
    be_bm = be_dib(be_d, BE_W, -BE_H, 32, (void **)&be_px);
    if (!be_bm) return;
    was = SelectObject(be_d, be_bm);
    SetBkColor(be_d, RGB(255, 255, 0));
    {
        HBRUSH blue = CreateSolidBrush(RGB(0, 0, 255)), red = CreateSolidBrush(RGB(255, 0, 0));
        HBRUSH hatch = CreateHatchBrush(HS_HORIZONTAL, RGB(0, 0, 0));
        HPEN pen = CreatePen(PS_SOLID, 1, RGB(255, 0, 0));
        HGDIOBJ old_pen = SelectObject(be_d, pen);
        HDC m = CreateCompatibleDC(be_d);
        DWORD bits[12] = {0xff0000, 0, 0, 0xff, 0, 0xff0000, 0xffffff, 0, 0, 0xffff00, 0, 0xff};
        BYTE and_bits[8] = {0x90, 0, 0, 0, 0, 0, 0x90, 0};
        DWORD color[16];
        HICON icon;
        HBITMAP src = CreateBitmap(4, 3, 1, 32, bits), mask = CreateBitmap(4, 3, 1, 1, "\x50\x00\xa0\x00\x50\x00");
        HGDIOBJ was2 = SelectObject(m, src);
        BITMAPINFO bi;
        for (k = 0; k < 16; k++) color[k] = k % 5 == 0 ? 0xff0000 : k == 7 ? 0xff : 0;
        icon = CreateIcon(NULL, 4, 4, 1, 32, and_bits, (BYTE *)color);
        memset(&bi, 0, sizeof bi);
        bi.bmiHeader.biSize = sizeof bi.bmiHeader;
        bi.bmiHeader.biWidth = 4;
        bi.bmiHeader.biHeight = 3;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        SetStretchBltMode(be_d, COLORONCOLOR);
        for (i = 1; i < 7; i++) {
            RECT r = {2, 2, 8, 7};
            HRGN g = CreateRectRgn(2, 2, 9, 8);
            BLENDFUNCTION bf = {AC_SRC_OVER, 0, 255, 0};
            TRIVERTEX v[3] = {{2, 2, 0xff00, 0, 0, 0}, {8, 7, 0xff00, 0, 0, 0}, {2, 9, 0xff00, 0, 0, 0}};
            GRADIENT_RECT gr = {0, 1};
            GRADIENT_TRIANGLE gt = {0, 1, 2};
            POINT plg[3] = {{2, 2}, {8, 3}, {3, 8}};
            HGDIOBJ old;
            printf("Window/sc_draw_%s\t", sc_names[i]);
            /* be_clear 用 PatBlt 涂白：先换回平常的坐标 */
#define SC(name, call) (sc_mode(be_d, 0), be_clear(), sc_mode(be_d, i), MoveToEx(be_d, 2, 2, NULL), SetLastError(57005), sh_pic(name, call, 22, 18))
            SC("frame", FrameRect(be_d, &r, blue) != 0);
            SC("framergn", FrameRgn(be_d, g, blue, 1, 2));
            SC("invert", InvertRect(be_d, &r));
            SC("focus", DrawFocusRect(be_d, &r));
            SC("icon", DrawIconEx(be_d, 2, 2, icon, 0, 0, 0, NULL, DI_NORMAL));
            SC("icon8", DrawIconEx(be_d, 2, 2, icon, 8, 6, 0, NULL, DI_NORMAL));
            SC("todevice", SetDIBitsToDevice(be_d, 2, 2, 4, 3, 0, 0, 0, 3, bits, &bi, DIB_RGB_COLORS));
            SC("dibits", StretchDIBits(be_d, 2, 2, 4, 3, 0, 0, 4, 3, bits, &bi, DIB_RGB_COLORS, SRCCOPY));
            SC("dibits8", StretchDIBits(be_d, 2, 2, 8, 6, 0, 0, 4, 3, bits, &bi, DIB_RGB_COLORS, SRCCOPY));
            SC("alpha", GdiAlphaBlend(be_d, 2, 2, 4, 3, m, 0, 0, 4, 3, bf));
            SC("transparent", GdiTransparentBlt(be_d, 2, 2, 4, 3, m, 0, 0, 4, 3, 0));
            SC("mask", MaskBlt(be_d, 2, 2, 4, 3, m, 0, 0, mask, 0, 0, MAKEROP4(SRCCOPY, PATCOPY)));
            SC("plg", PlgBlt(be_d, plg, m, 0, 0, 4, 3, NULL, 0, 0));
            SC("gradient", GdiGradientFill(be_d, v, 2, &gr, 1, GRADIENT_FILL_RECT_H));
            SC("triangle", GdiGradientFill(be_d, v, 3, &gt, 1, GRADIENT_FILL_TRIANGLE));
            old = SelectObject(be_d, hatch);
            SC("hatch", PatBlt(be_d, 1, 1, 9, 9, PATCOPY));
            SelectObject(be_d, red);
            SC("flood", (Rectangle(be_d, 2, 2, 8, 7), ExtFloodFill(be_d, 4, 4, RGB(255, 0, 0), FLOODFILLBORDER)));
            SelectObject(be_d, old);
            SC("polyline", Polyline(be_d, plg, 3));
            SC("get", GetPixel(be_d, 3, 3) == 0xffffff);
            {
                RECT box = {0, 0, 0, 0};
                IntersectClipRect(be_d, 2, 2, 6, 5);
                ExcludeClipRect(be_d, 3, 3, 4, 4);
                OffsetClipRgn(be_d, 3, 1);
                GetClipBox(be_d, &box);
                printf(" clip=%ld,%ld,%ld,%ld vis=%d,%d,%d", box.left, box.top, box.right, box.bottom, PtVisible(be_d, 5, 3), PtVisible(be_d, 9, 5), RectVisible(be_d, &r));
                SelectClipRgn(be_d, NULL);
            }
            sc_mode(be_d, 0);
            DeleteObject(g);
            printf("\n");
        }

        /* 从右往左 */
        for (i = 0; i < 2; i++) {
            RECT r = {2, 2, 8, 7};
            POINT p[3] = {{2, 2}, {8, 3}, {3, 8}}, q;
            HRGN g = CreateRectRgn(2, 2, 9, 8);
            BLENDFUNCTION bf = {AC_SRC_OVER, 0, 255, 0};
            TRIVERTEX v[2] = {{2, 2, 0xff00, 0, 0, 0}, {8, 7, 0xff00, 0, 0, 0}};
            GRADIENT_RECT gr = {0, 1};
            HBITMAP small = be_dib(be_d, 22, -18, 32, (void **)&be_px);
            HDC keep = be_d;
            DWORD *px22 = be_px;
            RECT box = {0, 0, 0, 0};
            int y;
            /* 22 × 18 的一张，免得图在右边老远 */
            be_d = CreateCompatibleDC(NULL);
            SelectObject(be_d, small);
            SelectObject(be_d, pen);
            SelectObject(be_d, blue);
            SetBkColor(be_d, RGB(255, 255, 0));
            printf("Window/sc_rtl_%d\t", i);
            printf(" layout=%lx,%lx,%d", (unsigned long)SetLayout(be_d, i ? LAYOUT_RTL | LAYOUT_BITMAPORIENTATIONPRESERVED : LAYOUT_RTL), (unsigned long)GetLayout(be_d), GetMapMode(be_d));
#define RT(name, call) do { \
        PatBlt(be_d, 0, 0, 22, 18, WHITENESS); MoveToEx(be_d, 2, 2, NULL); SetLastError(57005); k = (call); GdiFlush(); \
        printf(" %s=%d ", name, k); \
        for (y = 0; y < 18; y++) { int x; if (y) printf("/"); for (x = 0; x < 22; x++) printf("%c", be_id(px22[y * 22 + x])); } \
    } while (0)
            RT("rect", Rectangle(be_d, 2, 2, 9, 7));
            RT("ell", Ellipse(be_d, 2, 2, 9, 7));
            RT("poly", Polygon(be_d, p, 3));
            RT("line", LineTo(be_d, 9, 6));
            RT("fill", FillRect(be_d, &r, blue) != 0);
            RT("frame", FrameRect(be_d, &r, blue) != 0);
            RT("arc", Pie(be_d, 2, 2, 9, 8, 9, 3, 3, 8));
            RT("dot", SetPixel(be_d, 3, 3, RGB(255, 0, 0)) != CLR_INVALID);
            RT("blt", BitBlt(be_d, 2, 2, 4, 3, m, 0, 0, SRCCOPY));
            RT("keep", BitBlt(be_d, 2, 2, 4, 3, m, 0, 0, SRCCOPY | NOMIRRORBITMAP));
            RT("stretch", StretchBlt(be_d, 2, 2, 8, 6, m, 0, 0, 4, 3, SRCCOPY));
            RT("dibits", StretchDIBits(be_d, 2, 2, 4, 3, 0, 0, 4, 3, bits, &bi, DIB_RGB_COLORS, SRCCOPY));
            RT("todevice", SetDIBitsToDevice(be_d, 2, 2, 4, 3, 0, 0, 0, 3, bits, &bi, DIB_RGB_COLORS));
            RT("alpha", GdiAlphaBlend(be_d, 2, 2, 4, 3, m, 0, 0, 4, 3, bf));
            RT("transparent", GdiTransparentBlt(be_d, 2, 2, 4, 3, m, 0, 0, 4, 3, 0));
            RT("gradient", GdiGradientFill(be_d, v, 2, &gr, 1, GRADIENT_FILL_RECT_H));
            RT("icon", DrawIconEx(be_d, 2, 2, icon, 0, 0, 0, NULL, DI_NORMAL));
            RT("noicon", DrawIconEx(be_d, 2, 2, icon, 0, 0, 0, NULL, DI_NORMAL | DI_NOMIRROR));
            RT("rgn", FillRgn(be_d, g, blue));
            RT("self", (SetPixel(be_d, 2, 2, RGB(255, 0, 0)), SetPixel(be_d, 3, 3, RGB(0, 0, 255)), BitBlt(be_d, 8, 8, 4, 3, be_d, 1, 1, SRCCOPY)));
            /* 从右往左的当来源 */
            {
                HDC other = CreateCompatibleDC(NULL);
                DWORD *opx;
                HBITMAP ob = be_dib(other, 22, -18, 32, (void **)&opx);
                HGDIOBJ owas = SelectObject(other, ob);
                PatBlt(be_d, 0, 0, 22, 18, WHITENESS);
                SetPixel(be_d, 2, 2, RGB(255, 0, 0));
                SetPixel(be_d, 3, 3, RGB(0, 0, 255));
                PatBlt(other, 0, 0, 22, 18, WHITENESS);
                BitBlt(other, 8, 8, 5, 4, be_d, 1, 1, SRCCOPY);
                GdiFlush();
                printf(" from=");
                for (y = 0; y < 18; y++) { int x; if (y) printf("/"); for (x = 0; x < 22; x++) printf("%c", be_id(opx[y * 22 + x])); }
                SelectObject(other, owas);
                DeleteObject(ob);
                DeleteDC(other);
            }
            /* 字格：左对齐在从右往左里是右边 */
            {
                HFONT f = CreateFontW(-10, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
                HGDIOBJ old = SelectObject(be_d, f);
                static const UINT aligns[] = {TA_LEFT, TA_RIGHT, TA_CENTER, TA_LEFT | TA_RTLREADING};
                printf(" text=");
                for (k = 0; k < 4; k++) {
                    PatBlt(be_d, 0, 0, 22, 18, WHITENESS);
                    SetTextAlign(be_d, aligns[k]);
                    TextOutW(be_d, 8, 3, L"i", 1);
                    if (k) printf(";");
                    sc_box(be_d, px22, 22, 18);
                }
                SetTextAlign(be_d, 0);
                SelectObject(be_d, old);
                DeleteObject(f);
            }
            q.x = 3;
            q.y = 4;
            LPtoDP(be_d, &q, 1);
            printf(" lp=%ld,%ld", q.x, q.y);
            DPtoLP(be_d, &q, 1);
            printf(",%ld,%ld", q.x, q.y);
            IntersectClipRect(be_d, 2, 2, 6, 5);
            GetClipBox(be_d, &box);
            printf(" clip=%ld,%ld,%ld,%ld", box.left, box.top, box.right, box.bottom);
            GetClipRgn(be_d, g);
            GetRgnBox(g, &box);
            printf(":%ld,%ld,%ld,%ld", box.left, box.top, box.right, box.bottom);
            printf("\n");
            DeleteDC(be_d);
            DeleteObject(small);
            DeleteObject(g);
            be_d = keep;
        }
        SelectObject(be_d, old_pen);
        SelectObject(m, was2);
        DeleteObject(src);
        DeleteObject(mask);
        DeleteDC(m);
        DestroyIcon(icon);
        DeleteObject(blue);
        DeleteObject(red);
        DeleteObject(hatch);
        DeleteObject(pen);
    }
    SelectObject(be_d, was);
    DeleteObject(be_bm);
    DeleteDC(be_d);
    be_bm = NULL;
}
#undef SC
#undef RT
