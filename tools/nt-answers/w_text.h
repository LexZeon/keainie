/* SPDX-License-Identifier: MIT
 * 文字（ADR 0284；文档「CreateFontIndirectW」「LOGFONTW」「GetTextMetricsW」「TEXTMETRICW」「GetTextExtentPoint32W」
 * 「GetTextExtentExPointW」「GetTextFaceW」「ExtTextOutW」「TextOutW」「SetTextAlign」「GetStockObject」「DrawTextW」）：
 * 建字体、选字体、字体的度量、一串字多宽、字画在哪。出错框、启动器、设置窗口离不开这些。
 * 字形每台机器渲染得不一样，不打字的像素：度量打数字；画的位置用背景色（OPAQUE）画空格、只看背景那一块的外接框，
 * 和字形无关。只用 Windows 和 Mac 都有的几种字体问数字（Arial、Tahoma、Courier New、Times New Roman、Verdana、
 * Microsoft Sans Serif），别的名字只问换成了谁。
 * 第二版加 probe_text_more()：更多字号、字高 0、lfWidth、斜体下划线删除线的值、字间多加、没有 VDMX 表的字体（Arial Black）、
 * 几种别的字体、中文在不同字号下多宽、DEFAULT_GUI_FONT 和出错框用的字体（SPI_GETNONCLIENTMETRICS 的 lfMessageFont）。
 * window.c 在 main 前包含这个文件，probe_line() 以后调 probe_text()、probe_text_more()。 */

static HFONT tx_font(const WCHAR *face, LONG height, LONG weight)
{
    LOGFONTW lf;
    memset(&lf, 0, sizeof lf);
    lf.lfHeight = height;
    lf.lfWeight = weight;
    lf.lfCharSet = DEFAULT_CHARSET;
    lf.lfQuality = NONANTIALIASED_QUALITY;
    lstrcpynW(lf.lfFaceName, face, LF_FACESIZE);
    return CreateFontIndirectW(&lf);
}

/* 名字打成 UTF-8 */
static void tx_name(char *at, size_t n, const WCHAR *name)
{
    if (!WideCharToMultiByte(CP_UTF8, 0, name, -1, at, (int)n, NULL, NULL)) snprintf(at, n, "?");
}

/* LOGFONTW 的几样 */
static void tx_logfont(char *at, size_t n, const LOGFONTW *lf)
{
    char face[100];
    tx_name(face, sizeof face, lf->lfFaceName);
    snprintf(at, n, "h=%ld w=%ld esc=%ld weight=%ld italic=%d cs=%d out=%d clip=%d q=%d pf=%d face=%s", lf->lfHeight, lf->lfWidth,
             lf->lfEscapement, lf->lfWeight, lf->lfItalic, lf->lfCharSet, lf->lfOutPrecision, lf->lfClipPrecision, lf->lfQuality,
             lf->lfPitchAndFamily, face);
}

/* TEXTMETRICW 的几样 */
static void tx_metrics(char *at, size_t n, HDC d)
{
    TEXTMETRICW tm;
    WCHAR face[LF_FACESIZE + 8];
    char name[100];
    int got_face;
    BOOL ok;
    memset(&tm, 0xcc, sizeof tm);
    ok = GetTextMetricsW(d, &tm);
    got_face = GetTextFaceW(d, LF_FACESIZE + 8, face);
    tx_name(name, sizeof name, got_face ? face : L"");
    snprintf(at, n,
             "ok=%d h=%ld asc=%ld desc=%ld int=%ld ext=%ld ave=%ld max=%ld weight=%ld over=%ld aspect=%ld,%ld chars=%u-%u def=%u brk=%u "
             "italic=%d under=%d strike=%d pf=%02x cs=%d face=%d:%s",
             ok, tm.tmHeight, tm.tmAscent, tm.tmDescent, tm.tmInternalLeading, tm.tmExternalLeading, tm.tmAveCharWidth,
             tm.tmMaxCharWidth, tm.tmWeight, tm.tmOverhang, tm.tmDigitizedAspectX, tm.tmDigitizedAspectY, tm.tmFirstChar, tm.tmLastChar,
             tm.tmDefaultChar, tm.tmBreakChar, tm.tmItalic, tm.tmUnderlined, tm.tmStruckOut, tm.tmPitchAndFamily, tm.tmCharSet,
             got_face, name);
}

/* 几串字多宽多高 */
static void tx_extents(char *at, size_t n, HDC d)
{
    static const WCHAR *const strs[] = {L"A", L"AB", L"iiii", L"WWWW", L" ", L"Hello, World", L"0123456789", L"\x4e2d\x6587", L"\x4e2d" L"A"};
    size_t used = 0;
    int i;
    for (i = 0; i < (int)(sizeof strs / sizeof strs[0]); i++) {
        SIZE s = {-1, -1};
        BOOL ok = GetTextExtentPoint32W(d, strs[i], lstrlenW(strs[i]), &s);
        used += (size_t)snprintf(at + used, used < n ? n - used : 0, "%s%d:%ld,%ld", i ? " " : "", ok, s.cx, s.cy);
        if (used >= n) break;
    }
}

/* 非白的点的外接框（左、上、右、下，都含）；没有的打 - */
static void tx_box(char *at, size_t n, HDC d, int w, int h)
{
    int x, y, l = w, t = h, r = -1, b = -1;
    for (y = 0; y < h; y++)
        for (x = 0; x < w; x++)
            if (GetPixel(d, x, y) != RGB(255, 255, 255)) {
                if (x < l) l = x;
                if (x > r) r = x;
                if (y < t) t = y;
                if (y > b) b = y;
            }
    if (r < 0) snprintf(at, n, "-");
    else snprintf(at, n, "%d,%d,%d,%d", l, t, r, b);
}

static void probe_text(void)
{
    static const WCHAR *const faces[] = {L"Arial", L"Tahoma", L"Courier New", L"Times New Roman", L"Verdana", L"Microsoft Sans Serif"};
    static const char *const keys[] = {"arial", "tahoma", "courier", "times", "verdana", "mssans"};
    HDC scr = GetDC(NULL);
    HDC d;
    HBITMAP bm;
    HGDIOBJ old_font;
    char a[1600], b[1600];
    int i;

    if (!scr) {
        printf("Window/text_stock\tscreen=0\n");
        return;
    }
    d = CreateCompatibleDC(scr);
    bm = CreateCompatibleBitmap(scr, 64, 40);
    SelectObject(d, bm);
    old_font = GetCurrentObject(d, OBJ_FONT);

    /* 库存字体的 LOGFONTW；新 DC 选着哪个 */
    {
        static const int stocks[] = {OEM_FIXED_FONT, ANSI_FIXED_FONT, ANSI_VAR_FONT, SYSTEM_FONT, DEVICE_DEFAULT_FONT, SYSTEM_FIXED_FONT, DEFAULT_GUI_FONT};
        printf("Window/text_stock\tdc_font_is_system=%d", old_font == GetStockObject(SYSTEM_FONT));
        for (i = 0; i < (int)(sizeof stocks / sizeof stocks[0]); i++) {
            LOGFONTW lf;
            int got;
            memset(&lf, 0, sizeof lf);
            got = GetObjectW(GetStockObject(stocks[i]), sizeof lf, &lf);
            tx_logfont(a, sizeof a, &lf);
            printf(" | %d:%d %s", stocks[i], got, a);
        }
        printf("\n");
    }

    /* 建字体：GetObjectW 拿回来的和给的一样；只问大小；给 NULL；名字太长；GetObjectType */
    {
        LOGFONTW lf, back;
        HFONT f;
        int got, small;
        memset(&lf, 0, sizeof lf);
        lf.lfHeight = -13;
        lf.lfWidth = 5;
        lf.lfEscapement = 900;
        lf.lfOrientation = 450;
        lf.lfWeight = 700;
        lf.lfItalic = 1;
        lf.lfUnderline = 1;
        lf.lfStrikeOut = 1;
        lf.lfCharSet = 134;
        lf.lfOutPrecision = 3;
        lf.lfClipPrecision = 2;
        lf.lfQuality = 5;
        lf.lfPitchAndFamily = 0x22;
        lstrcpyW(lf.lfFaceName, L"Some Face");
        f = CreateFontIndirectW(&lf);
        memset(&back, 0xcc, sizeof back);
        got = GetObjectW(f, sizeof back, &back);
        small = GetObjectW(f, 0, NULL);
        tx_logfont(a, sizeof a, &back);
        printf("Window/text_create\tok=%d type=%lu got=%d size=%d same=%d orient=%ld ul=%d so=%d %s null=%p\n", f != NULL,
               (unsigned long)GetObjectType(f), got, small, !memcmp(&lf, &back, sizeof lf), back.lfOrientation, back.lfUnderline,
               back.lfStrikeOut, a, (void *)CreateFontIndirectW(NULL));
        DeleteObject(f);
    }

    /* 新 DC 的字体（System）的度量 */
    tx_metrics(a, sizeof a, d);
    printf("Window/text_metrics_system\t%s\n", a);

    /* 六种两边都有的字体：字高给负的（字本身多高）、正的（整格多高）、粗体 */
    for (i = 0; i < 6; i++) {
        HFONT f1 = tx_font(faces[i], -16, FW_NORMAL), f2 = tx_font(faces[i], 16, FW_NORMAL), f3 = tx_font(faces[i], -11, FW_BOLD);
        SelectObject(d, f1);
        tx_metrics(a, sizeof a, d);
        tx_extents(b, sizeof b, d);
        printf("Window/text_metrics_%s\tneg16 %s\n", keys[i], a);
        printf("Window/text_extent_%s\tneg16 %s", keys[i], b);
        SelectObject(d, f2);
        tx_metrics(a, sizeof a, d);
        tx_extents(b, sizeof b, d);
        printf(" | pos16 %s\n", b);
        printf("Window/text_metrics_%s_more\tpos16 %s", keys[i], a);
        SelectObject(d, f3);
        tx_metrics(a, sizeof a, d);
        tx_extents(b, sizeof b, d);
        printf(" | bold11 %s | ext %s\n", a, b);
        SelectObject(d, old_font);
        DeleteObject(f1);
        DeleteObject(f2);
        DeleteObject(f3);
    }

    /* 别的名字换成了谁（只问名字和字高） */
    {
        static const WCHAR *const others[] = {L"Segoe UI", L"MS Shell Dlg", L"MS Shell Dlg 2", L"MS Sans Serif", L"System", L"\x5b8b\x4f53",
                                              L"SimSun", L"\x5fae\x8f6f\x96c5\x9ed1", L"Microsoft YaHei", L"No Such Font 123", L""};
        printf("Window/text_faces\t");
        for (i = 0; i < (int)(sizeof others / sizeof others[0]); i++) {
            HFONT f = tx_font(others[i], -12, FW_NORMAL);
            WCHAR face[LF_FACESIZE + 8];
            TEXTMETRICW tm;
            char from[100], to[100];
            SelectObject(d, f);
            memset(&tm, 0, sizeof tm);
            GetTextMetricsW(d, &tm);
            tx_name(from, sizeof from, others[i]);
            tx_name(to, sizeof to, GetTextFaceW(d, LF_FACESIZE + 8, face) ? face : L"");
            printf("%s%s=%s:%ld,%d", i ? " | " : "", from, to, tm.tmHeight, tm.tmCharSet);
            SelectObject(d, old_font);
            DeleteObject(f);
        }
        printf("\n");
    }

    /* GetTextExtentExPointW：放得下几个字、每个字到哪（Arial -16） */
    {
        HFONT f = tx_font(L"Arial", -16, FW_NORMAL);
        INT fit = -1, dx[16];
        SIZE s = {-1, -1};
        BOOL ok;
        memset(dx, 0xff, sizeof dx);
        SelectObject(d, f);
        ok = GetTextExtentExPointW(d, L"Hello World", 11, 40, &fit, dx, &s);
        printf("Window/text_extent_ex\tok=%d fit=%d size=%ld,%ld dx=%d,%d,%d,%d,%d", ok, fit, s.cx, s.cy, dx[0], dx[1], dx[2], dx[3], dx[4]);
        ok = GetTextExtentExPointW(d, L"Hello World", 11, 0, &fit, NULL, &s);
        printf(" zero=%d:%d", ok, fit);
        ok = GetTextExtentPoint32W(d, L"Hello", 0, &s);
        printf(" none=%d:%ld,%ld", ok, s.cx, s.cy);
        ok = GetTextExtentPoint32W(d, L"Hello", -1, &s);
        printf(" minus=%d\n", ok);
        SelectObject(d, old_font);
        DeleteObject(f);
    }

    /* 字画在哪：Arial -16，背景模式 OPAQUE、背景红，画两个空格（只有背景那一块），看红的那块在哪；几种对齐、TA_UPDATECP */
    {
        static const UINT aligns[] = {TA_TOP | TA_LEFT, TA_BASELINE, TA_BOTTOM, TA_CENTER, TA_RIGHT, TA_BOTTOM | TA_RIGHT};
        HFONT f = tx_font(L"Arial", -16, FW_NORMAL);
        COLORREF bk_old = SetBkColor(d, RGB(255, 0, 0));
        int mode_old = SetBkMode(d, OPAQUE);
        UINT align_old = GetTextAlign(d);
        SIZE s;
        POINT p;
        BOOL ok;
        SelectObject(d, f);
        GetTextExtentPoint32W(d, L"  ", 2, &s);
        printf("Window/text_out_align\tcell=%ld,%ld align=%u", s.cx, s.cy, align_old);
        for (i = 0; i < (int)(sizeof aligns / sizeof aligns[0]); i++) {
            PatBlt(d, 0, 0, 64, 40, WHITENESS);
            SetTextAlign(d, aligns[i]);
            ok = TextOutW(d, 30, 20, L"  ", 2);
            tx_box(a, sizeof a, d, 64, 40);
            printf(" %u=%d:%s", aligns[i], ok, a);
        }
        PatBlt(d, 0, 0, 64, 40, WHITENESS);
        SetTextAlign(d, TA_UPDATECP);
        MoveToEx(d, 3, 4, NULL);
        TextOutW(d, 100, 100, L"  ", 2);
        GetCurrentPositionEx(d, &p);
        tx_box(a, sizeof a, d, 64, 40);
        printf(" updatecp=%s pos=%ld,%ld", a, p.x, p.y);
        SetTextAlign(d, TA_UPDATECP | TA_RIGHT);
        MoveToEx(d, 60, 4, NULL);
        TextOutW(d, 0, 0, L"  ", 2);
        GetCurrentPositionEx(d, &p);
        printf(" right_cp=%ld,%ld\n", p.x, p.y);
        SetTextAlign(d, align_old);

        /* ExtTextOutW：ETO_OPAQUE 给矩形、没有字；ETO_CLIPPED 把背景裁到矩形里；两个一起；字串空、矩形空；给每个字的宽度 */
        {
            RECT r = {4, 6, 20, 14}, small = {32, 22, 36, 26};
            INT dx[2] = {10, 3};
            PatBlt(d, 0, 0, 64, 40, WHITENESS);
            ok = ExtTextOutW(d, 0, 0, ETO_OPAQUE, &r, L"", 0, NULL);
            tx_box(a, sizeof a, d, 64, 40);
            printf("Window/text_out_ext\topaque=%d:%s", ok, a);
            PatBlt(d, 0, 0, 64, 40, WHITENESS);
            ok = ExtTextOutW(d, 30, 20, ETO_CLIPPED, &small, L"  ", 2, NULL);
            tx_box(a, sizeof a, d, 64, 40);
            printf(" clipped=%d:%s", ok, a);
            PatBlt(d, 0, 0, 64, 40, WHITENESS);
            SetBkMode(d, TRANSPARENT);
            ok = ExtTextOutW(d, 30, 20, ETO_OPAQUE, &r, L"  ", 2, NULL);
            tx_box(a, sizeof a, d, 64, 40);
            printf(" opaque_transparent=%d:%s", ok, a);
            SetBkMode(d, OPAQUE);
            PatBlt(d, 0, 0, 64, 40, WHITENESS);
            ok = ExtTextOutW(d, 30, 20, 0, NULL, L"  ", 2, dx);
            tx_box(a, sizeof a, d, 64, 40);
            printf(" dx=%d:%s", ok, a);
            PatBlt(d, 0, 0, 64, 40, WHITENESS);
            ok = ExtTextOutW(d, 30, 20, 0, NULL, L"", 0, NULL);
            tx_box(a, sizeof a, d, 64, 40);
            printf(" empty=%d:%s\n", ok, a);
        }

        /* 黑字画在哪个格子里、颜色只有字的颜色（NONANTIALIASED）：「W」画在 (10, 8)，TRANSPARENT */
        {
            int x, y, other = 0, ink = 0;
            SetBkMode(d, TRANSPARENT);
            SetTextColor(d, RGB(0, 0, 255));
            PatBlt(d, 0, 0, 64, 40, WHITENESS);
            ok = TextOutW(d, 10, 8, L"W", 1);
            for (y = 0; y < 40; y++)
                for (x = 0; x < 64; x++) {
                    COLORREF c = GetPixel(d, x, y);
                    if (c == RGB(0, 0, 255)) ink++;
                    else if (c != RGB(255, 255, 255)) other++;
                }
            tx_box(a, sizeof a, d, 64, 40);
            GetTextExtentPoint32W(d, L"W", 1, &s);
            printf("Window/text_out_ink\tok=%d ink=%d other=%d inside=%d\n", ok, ink > 20, other,
                   a[0] != '-' && atoi(a) >= 10 && atoi(strchr(a, ',') + 1) >= 8);
            SetTextColor(d, RGB(0, 0, 0));
        }
        SetBkMode(d, mode_old);
        SetBkColor(d, bk_old);
        SelectObject(d, old_font);
        DeleteObject(f);
    }

    /* DrawTextW 算的矩形（只看度量）：一行、居中、多行折行 */
    {
        HFONT f = tx_font(L"Arial", -16, FW_NORMAL);
        RECT r1 = {0, 0, 0, 0}, r2 = {0, 0, 100, 50}, r3 = {0, 0, 60, 0};
        int h1, h2, h3;
        SelectObject(d, f);
        h1 = DrawTextW(d, L"Hello World", -1, &r1, DT_CALCRECT | DT_SINGLELINE);
        h2 = DrawTextW(d, L"Hi", -1, &r2, DT_CALCRECT | DT_SINGLELINE | DT_CENTER | DT_VCENTER);
        h3 = DrawTextW(d, L"one two three four", -1, &r3, DT_CALCRECT | DT_WORDBREAK);
        printf("Window/text_drawtext\tsingle=%d:%ld,%ld,%ld,%ld center=%d:%ld,%ld,%ld,%ld wrap=%d:%ld,%ld,%ld,%ld\n", h1, r1.left, r1.top,
               r1.right, r1.bottom, h2, r2.left, r2.top, r2.right, r2.bottom, h3, r3.left, r3.top, r3.right, r3.bottom);
        SelectObject(d, old_font);
        DeleteObject(f);
    }

    DeleteDC(d);
    DeleteObject(bm);
    ReleaseDC(NULL, scr);
}

/* 一种字体一个字高：高、上、下、内部行距、平均宽、最宽、「Hello」多宽 */
static void tx_short(char *at, size_t n, HDC d, HFONT f)
{
    TEXTMETRICW tm;
    SIZE s = {-1, -1};
    HGDIOBJ old = SelectObject(d, f);
    memset(&tm, 0, sizeof tm);
    GetTextMetricsW(d, &tm);
    GetTextExtentPoint32W(d, L"Hello", 5, &s);
    snprintf(at, n, "%ld/%ld/%ld/%ld/%ld/%ld/%ld", tm.tmHeight, tm.tmAscent, tm.tmDescent, tm.tmInternalLeading, tm.tmAveCharWidth,
             tm.tmMaxCharWidth, s.cx);
    SelectObject(d, old);
}

static void probe_text_more(void)
{
    static const LONG heights[] = {-8, -12, -24, -32, -72, 8, 12, 14, 20, 24, 32, 72, 0};
    HDC scr = GetDC(NULL);
    HDC d;
    HBITMAP bm;
    char a[1600], b[1600];
    int i;

    if (!scr) return;
    d = CreateCompatibleDC(scr);
    bm = CreateCompatibleBitmap(scr, 64, 40);
    SelectObject(d, bm);

    /* Arial 和没有 VDMX 表的 Arial Black 在各种字高下 */
    {
        static const WCHAR *const faces[] = {L"Arial", L"Arial Black", L"Georgia", L"Trebuchet MS", L"Comic Sans MS", L"Impact"};
        static const char *const keys[] = {"arial", "arialblack", "georgia", "trebuchet", "comic", "impact"};
        int k;
        for (k = 0; k < 6; k++) {
            printf("Window/text_sizes_%s\t", keys[k]);
            for (i = 0; i < (int)(sizeof heights / sizeof heights[0]); i++) {
                HFONT f = tx_font(faces[k], heights[i], FW_NORMAL);
                tx_short(a, sizeof a, d, f);
                printf("%s%ld:%s", i ? " " : "", heights[i], a);
                DeleteObject(f);
            }
            printf("\n");
        }
    }

    /* 斜体、下划线、删除线在 TEXTMETRICW 里写什么；lfWidth 给了以后平均宽、字宽 */
    {
        LOGFONTW lf;
        HFONT f;
        TEXTMETRICW tm;
        SIZE s;
        HGDIOBJ old;
        memset(&lf, 0, sizeof lf);
        lf.lfHeight = -16;
        lf.lfWeight = FW_NORMAL;
        lf.lfItalic = 1;
        lf.lfUnderline = 1;
        lf.lfStrikeOut = 1;
        lf.lfQuality = NONANTIALIASED_QUALITY;
        lstrcpyW(lf.lfFaceName, L"Arial");
        f = CreateFontIndirectW(&lf);
        old = SelectObject(d, f);
        memset(&tm, 0, sizeof tm);
        GetTextMetricsW(d, &tm);
        GetTextExtentPoint32W(d, L"Hello", 5, &s);
        printf("Window/text_flags\titalic=%d under=%d strike=%d ave=%ld max=%ld over=%ld hello=%ld", tm.tmItalic, tm.tmUnderlined,
               tm.tmStruckOut, tm.tmAveCharWidth, tm.tmMaxCharWidth, tm.tmOverhang, s.cx);
        SelectObject(d, old);
        DeleteObject(f);
        for (i = 0; i < 3; i++) {
            static const LONG widths[] = {4, 10, 20};
            memset(&lf, 0, sizeof lf);
            lf.lfHeight = -16;
            lf.lfWidth = widths[i];
            lstrcpyW(lf.lfFaceName, L"Arial");
            f = CreateFontIndirectW(&lf);
            tx_short(a, sizeof a, d, f);
            printf(" w%ld=%s", widths[i], a);
            DeleteObject(f);
        }
        printf("\n");
    }

    /* 字间多加：SetTextCharacterExtra(2) 以后多宽、每个到哪、背景涂多宽；TA_CENTER 一串宽是单数时往哪边 */
    {
        HFONT f = tx_font(L"Arial", -16, FW_NORMAL);
        HGDIOBJ old = SelectObject(d, f);
        SIZE s;
        INT fit = -1, dx[8], odd[2] = {5, 4};
        int extra_old = SetTextCharacterExtra(d, 2);
        COLORREF bk_old = SetBkColor(d, RGB(255, 0, 0));
        int mode_old = SetBkMode(d, OPAQUE);
        GetTextExtentPoint32W(d, L"Hello", 5, &s);
        memset(dx, 0xff, sizeof dx);
        GetTextExtentExPointW(d, L"Hello", 5, 1000, &fit, dx, NULL);
        PatBlt(d, 0, 0, 64, 40, WHITENESS);
        TextOutW(d, 2, 2, L"  ", 2);
        tx_box(a, sizeof a, d, 64, 40);
        printf("Window/text_extra\textra_old=%d hello=%ld,%ld dx=%d,%d,%d,%d,%d spaces=%s get=%d", extra_old, s.cx, s.cy, dx[0], dx[1], dx[2],
               dx[3], dx[4], a, GetTextCharacterExtra(d));
        SetTextCharacterExtra(d, 0);
        SetTextAlign(d, TA_CENTER);
        PatBlt(d, 0, 0, 64, 40, WHITENESS);
        ExtTextOutW(d, 30, 2, 0, NULL, L"  ", 2, odd);
        tx_box(a, sizeof a, d, 64, 40);
        printf(" center_odd=%s", a);
        SetTextAlign(d, TA_RIGHT);
        PatBlt(d, 0, 0, 64, 40, WHITENESS);
        ExtTextOutW(d, 30, 2, 0, NULL, L"  ", 2, odd);
        tx_box(a, sizeof a, d, 64, 40);
        printf(" right_odd=%s", a);
        SetTextAlign(d, TA_LEFT);
        /* ETO_OPAQUE 的矩形和 OPAQUE 的字格都涂，字格比矩形大 */
        {
            RECT r = {32, 4, 36, 8};
            PatBlt(d, 0, 0, 64, 40, WHITENESS);
            ExtTextOutW(d, 30, 2, ETO_OPAQUE, &r, L"  ", 2, NULL);
            tx_box(a, sizeof a, d, 64, 40);
            printf(" opaque_and_cell=%s", a);
            PatBlt(d, 0, 0, 64, 40, WHITENESS);
            ExtTextOutW(d, 30, 2, ETO_OPAQUE | ETO_CLIPPED, &r, L"  ", 2, NULL);
            tx_box(a, sizeof a, d, 64, 40);
            printf(" opaque_clipped=%s", a);
        }
        printf("\n");
        SetBkMode(d, mode_old);
        SetBkColor(d, bk_old);
        SelectObject(d, old);
        DeleteObject(f);
    }

    /* 中文在 Arial、Tahoma、Times New Roman、Segoe UI 不同字高下多宽 */
    {
        static const WCHAR *const faces[] = {L"Arial", L"Tahoma", L"Times New Roman", L"Segoe UI", L"SimSun", L"Microsoft YaHei"};
        static const char *const keys[] = {"arial", "tahoma", "times", "segoe", "simsun", "yahei"};
        static const LONG sizes[] = {-10, -12, -14, -16, -20, -24, 10, 12, 14, 16, 20, 24};
        int k;
        printf("Window/text_cjk\t");
        for (k = 0; k < 6; k++) {
            printf("%s%s", k ? " | " : "", keys[k]);
            for (i = 0; i < (int)(sizeof sizes / sizeof sizes[0]); i++) {
                HFONT f = tx_font(faces[k], sizes[i], FW_NORMAL);
                HGDIOBJ old = SelectObject(d, f);
                SIZE s = {-1, -1}, s2 = {-1, -1};
                GetTextExtentPoint32W(d, L"\x4e2d", 1, &s);
                GetTextExtentPoint32W(d, L"\x4e2d\x6587\x5b57", 3, &s2);
                printf(" %ld:%ld,%ld,%ld", sizes[i], s.cx, s2.cx, s.cy);
                SelectObject(d, old);
                DeleteObject(f);
            }
        }
        printf("\n");
    }

    /* DEFAULT_GUI_FONT、系统字体、出错框的字体 */
    {
        NONCLIENTMETRICSW ncm;
        HFONT f;
        HGDIOBJ old = SelectObject(d, GetStockObject(DEFAULT_GUI_FONT));
        tx_metrics(a, sizeof a, d);
        tx_extents(b, sizeof b, d);
        printf("Window/text_gui\t%s | %s\n", a, b);
        SelectObject(d, GetStockObject(SYSTEM_FONT));
        tx_extents(b, sizeof b, d);
        printf("Window/text_system_ext\t%s\n", b);
        memset(&ncm, 0, sizeof ncm);
        ncm.cbSize = sizeof ncm;
        if (SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof ncm, &ncm, 0)) {
            tx_logfont(a, sizeof a, &ncm.lfMessageFont);
            f = CreateFontIndirectW(&ncm.lfMessageFont);
            SelectObject(d, f);
            tx_metrics(b, sizeof b, d);
            printf("Window/text_message_font\t%s | %s", a, b);
            tx_extents(b, sizeof b, d);
            printf(" | %s", b);
            tx_logfont(a, sizeof a, &ncm.lfCaptionFont);
            printf(" | caption %s\n", a);
            SelectObject(d, old);
            DeleteObject(f);
        } else {
            printf("Window/text_message_font\tspi=0\n");
        }
        SelectObject(d, old);
    }

    DeleteDC(d);
    DeleteObject(bm);
    ReleaseDC(NULL, scr);
}
