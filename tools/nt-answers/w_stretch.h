/* SPDX-License-Identifier: MIT
 * 缩放拷贝、程序内存里的像素直接画、读回像素（ADR 0282；文档「StretchBlt」「SetStretchBltMode」「GetStretchBltMode」
 * 「StretchDIBits」「SetDIBitsToDevice」「GetDIBits」「SetDIBits」「GetBitmapBits」「SetBitmapBits」「CreateDIBitmap」
 * 「BITMAPINFOHEADER」）。游戏和播放器把一帧画在自己的内存里再交给 GDI 放大上屏（StretchDIBits 最常见），截图、存图用 GetDIBits。
 * 来源的像素 (x, y) 是第 (x + y) % 8 种颜色，读回来打颜色的编号 0～7（白是 .、黑是 k、认不得的是 ? 再在方括号里打十六进制），
 * 一眼看出每个目标点取的是来源哪一点。只打对错、编号和十六进制，不打句柄；有先后的调用先存进变量再打。
 * 第二版：第一版问完不合法的缩放方式（0、5）没换回来，后面缩小的几道是在方式 5 下跑的；现在问完马上换回 COLORONCOLOR，
 * 不合法的单独一行；加缩小挑哪一点（几种比例、竖着的）、BLACKONWHITE、WHITEONBLACK 怎么合、HALFTONE 用单独一行的图、
 * 目标出界、SetDIBitsToDevice 只要一行时是哪一行。
 * window.c 在 main 前包含这个文件，probe_memdc() 以后调 probe_stretch()。 */

static COLORREF st_color(int i)
{
    return RGB(0x10 + i * 0x18, 0xF0 - i * 0x14, 0x30 + i * 7);
}

/* 同一种颜色在 32 位 DIB 里的写法（0x00RRGGBB） */
static DWORD st_dib(int i)
{
    COLORREF c = st_color(i);
    return ((DWORD)GetRValue(c) << 16) | ((DWORD)GetGValue(c) << 8) | GetBValue(c);
}

static char st_id(COLORREF c)
{
    int i;
    if (c == RGB(255, 255, 255)) return '.';
    if (c == RGB(0, 0, 0)) return 'k';
    for (i = 0; i < 8; i++)
        if (st_color(i) == c) return (char)('0' + i);
    return '?';
}

/* 一串点的编号；认不得的在后面方括号里打十六进制 */
static void st_line(char *at, size_t n, HDC d, int x, int y, int dx, int dy, int count)
{
    char odd[160] = "";
    size_t used = 0, o = 0;
    int i;
    for (i = 0; i < count && used + 1 < n; i++) {
        COLORREF c = GetPixel(d, x + i * dx, y + i * dy);
        char id = st_id(c);
        at[used++] = id;
        if (id == '?' && o + 8 < sizeof odd) o += (size_t)snprintf(odd + o, sizeof odd - o, "%s%06lX", o ? "," : "", (unsigned long)c);
    }
    at[used] = 0;
    if (o) snprintf(at + used, n - used, "[%s]", odd);
}

static void st_row(char *at, size_t n, HDC d, int y, int count)
{
    st_line(at, n, d, 0, y, 1, 0, count);
}

static void st_col(char *at, size_t n, HDC d, int x, int count)
{
    st_line(at, n, d, x, 0, 0, 1, count);
}

static void st_clear(HDC d)
{
    PatBlt(d, 0, 0, 16, 8, WHITENESS);
}

/* 32 位 BI_RGB 的 BITMAPINFO；height 负的是从上往下 */
static void st_info(BITMAPINFO *bi, int w, int h, int bits)
{
    memset(bi, 0, sizeof *bi);
    bi->bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi->bmiHeader.biWidth = w;
    bi->bmiHeader.biHeight = h;
    bi->bmiHeader.biPlanes = 1;
    bi->bmiHeader.biBitCount = (WORD)bits;
    bi->bmiHeader.biCompression = BI_RGB;
}

static void probe_stretch(void)
{
    HDC scr = GetDC(NULL);
    HDC s, d;
    HBITMAP sb, db, s_old;
    BITMAPINFO bi, up;
    DWORD bits[4 * 8];
    char a[200], b[200], c[200], e[200];
    int x, y, r[8];
    BOOL ok[8];
    COLORREF A = RGB(0xF0, 0x0F, 0x55), B = RGB(0x3C, 0xC3, 0xAA), C = RGB(0x80, 0x80, 0x80), D = RGB(0x01, 0x02, 0x03);

    if (!scr) {
        printf("Window/stretch_mode\tscreen=0\n");
        return;
    }
    s = CreateCompatibleDC(scr);
    d = CreateCompatibleDC(scr);
    sb = CreateCompatibleBitmap(scr, 8, 4);
    db = CreateCompatibleBitmap(scr, 16, 8);
    s_old = (HBITMAP)SelectObject(s, sb);
    SelectObject(d, db);
    for (y = 0; y < 4; y++)
        for (x = 0; x < 8; x++) SetPixel(s, x, y, st_color((x + y) % 8));
    for (y = 0; y < 4; y++)
        for (x = 0; x < 8; x++) bits[y * 8 + x] = st_dib((x + y) % 8);

    /* 缩放方式：新 DC 默认的、换的时候答以前的、不合法的 */
    {
        int first = GetStretchBltMode(d);
        int prev = SetStretchBltMode(d, COLORONCOLOR);
        int now = GetStretchBltMode(d);
        int half = SetStretchBltMode(d, HALFTONE);
        int back = SetStretchBltMode(d, COLORONCOLOR);
        int zero, five;
        DWORD e0, e5;
        printf("Window/stretch_mode\tdefault=%d prev=%d now=%d half=%d back=%d after=%d\n", first, prev, now, half, back,
               GetStretchBltMode(d));
        SetLastError(0);
        zero = SetStretchBltMode(d, 0);
        e0 = GetLastError();
        SetLastError(0);
        five = SetStretchBltMode(d, 5);
        e5 = GetLastError();
        printf("Window/stretch_mode_bad\tzero=%d,%lu five=%d,%lu after=%d\n", zero, (unsigned long)e0, five, (unsigned long)e5,
               GetStretchBltMode(d));
        SetStretchBltMode(d, COLORONCOLOR);
    }

    /* 横着放大缩小（COLORONCOLOR）：8 个点变成 16、12、5、3、1 个；3 个变 8 个、从第 1 个起的 5 个变 7 个 */
    {
        static const int widths[] = {16, 12, 5, 3, 1};
        int i;
        printf("Window/stretch_wide\t");
        for (i = 0; i < 5; i++) {
            st_clear(d);
            ok[0] = StretchBlt(d, 0, 0, widths[i], 1, s, 0, 0, 8, 1, SRCCOPY);
            st_row(a, sizeof a, d, 0, widths[i] + 1);
            printf("%s%d=%d:%s", i ? " " : "", widths[i], ok[0], a);
        }
        st_clear(d);
        ok[0] = StretchBlt(d, 0, 0, 8, 1, s, 0, 0, 3, 1, SRCCOPY);
        st_row(a, sizeof a, d, 0, 9);
        st_clear(d);
        ok[1] = StretchBlt(d, 0, 0, 7, 1, s, 1, 0, 5, 1, SRCCOPY);
        st_row(b, sizeof b, d, 0, 8);
        printf(" 3to8=%d:%s 5to7=%d:%s\n", ok[0], a, ok[1], b);
    }

    /* 缩小时 COLORONCOLOR 挑来源哪一点：横着几种比例（来源从第 0 个起）、竖着的（第 0 列） */
    {
        static const int cases[][2] = {{2, 1}, {3, 1}, {4, 1}, {8, 1}, {3, 2}, {4, 2}, {5, 2}, {5, 3},
                                       {6, 4}, {7, 3}, {8, 3}, {8, 5}, {8, 7}, {7, 2}};
        int i;
        printf("Window/stretch_pick\t");
        for (i = 0; i < (int)(sizeof cases / sizeof cases[0]); i++) {
            st_clear(d);
            ok[0] = StretchBlt(d, 0, 0, cases[i][1], 1, s, 0, 0, cases[i][0], 1, SRCCOPY);
            st_row(a, sizeof a, d, 0, cases[i][1]);
            printf("%s%dto%d=%d:%s", i ? " " : "", cases[i][0], cases[i][1], ok[0], a);
        }
        st_clear(d);
        ok[0] = StretchBlt(d, 0, 0, 1, 1, s, 0, 0, 1, 2, SRCCOPY);
        ok[1] = StretchBlt(d, 1, 0, 1, 3, s, 0, 0, 1, 4, SRCCOPY);
        ok[2] = StretchBlt(d, 2, 0, 1, 1, s, 0, 0, 1, 4, SRCCOPY);
        ok[3] = StretchBlt(d, 3, 0, 1, 2, s, 0, 0, 1, 3, SRCCOPY);
        st_col(a, sizeof a, d, 0, 1);
        st_col(b, sizeof b, d, 1, 3);
        st_col(c, sizeof c, d, 2, 1);
        st_col(e, sizeof e, d, 3, 2);
        printf(" tall=%d%d%d%d:%s,%s,%s,%s", ok[0], ok[1], ok[2], ok[3], a, b, c, e);
        /* 目标有一截在左边外面：看得见的那几点取的是哪几点 */
        st_clear(d);
        ok[0] = StretchBlt(d, -2, 0, 8, 1, s, 0, 0, 4, 1, SRCCOPY);
        st_row(a, sizeof a, d, 0, 7);
        st_clear(d);
        ok[1] = StretchBlt(d, -3, 0, 6, 1, s, 0, 0, 8, 1, SRCCOPY);
        st_row(b, sizeof b, d, 0, 4);
        printf(" left=%d:%s left_shrink=%d:%s\n", ok[0], a, ok[1], b);
    }

    /* BLACKONWHITE、WHITEONBLACK 缩小时怎么合（第 0 行，几种比例） */
    {
        static const int cases[][2] = {{2, 1}, {3, 1}, {3, 2}, {5, 2}, {8, 3}, {4, 2}};
        int mode, i, k;
        for (mode = BLACKONWHITE; mode <= WHITEONBLACK; mode++) {
            SetStretchBltMode(d, mode);
            printf("Window/stretch_combine_%d\t", mode);
            for (i = 0; i < (int)(sizeof cases / sizeof cases[0]); i++) {
                st_clear(d);
                ok[0] = StretchBlt(d, 0, 0, cases[i][1], 1, s, 0, 0, cases[i][0], 1, SRCCOPY);
                printf("%s%dto%d=%d:", i ? " " : "", cases[i][0], cases[i][1], ok[0]);
                for (k = 0; k < cases[i][1]; k++) printf("%s%06lX", k ? "," : "", (unsigned long)GetPixel(d, k, 0));
            }
            printf("\n");
        }
        SetStretchBltMode(d, COLORONCOLOR);
    }

    /* HALFTONE：来源是只有一行四个点 A、B、C、D 的位图（旁边没有别的点），缩成 1、2、3 个，再竖着的；同一种颜色的缩小 */
    {
        HBITMAP hb = CreateCompatibleBitmap(scr, 4, 2);
        HDC h = CreateCompatibleDC(scr);
        int i, k;
        static const int widths[] = {1, 2, 3};
        SelectObject(h, hb);
        SetPixel(h, 0, 0, A);
        SetPixel(h, 1, 0, B);
        SetPixel(h, 2, 0, C);
        SetPixel(h, 3, 0, D);
        for (k = 0; k < 4; k++) SetPixel(h, k, 1, RGB(0x40, 0x80, 0xC0));
        SetStretchBltMode(d, HALFTONE);
        printf("Window/stretch_halftone\t");
        for (i = 0; i < 3; i++) {
            st_clear(d);
            ok[0] = StretchBlt(d, 0, 0, widths[i], 1, h, 0, 0, 4, 1, SRCCOPY);
            printf("%s4to%d=%d:", i ? " " : "", widths[i], ok[0]);
            for (k = 0; k < widths[i]; k++) printf("%s%06lX", k ? "," : "", (unsigned long)GetPixel(d, k, 0));
        }
        st_clear(d);
        ok[0] = StretchBlt(d, 0, 0, 1, 1, h, 0, 0, 2, 1, SRCCOPY);
        ok[1] = StretchBlt(d, 1, 0, 1, 1, h, 2, 0, 2, 1, SRCCOPY);
        ok[2] = StretchBlt(d, 2, 0, 1, 1, h, 0, 0, 1, 2, SRCCOPY);
        ok[3] = StretchBlt(d, 3, 0, 2, 1, h, 0, 1, 4, 1, SRCCOPY);
        ok[4] = StretchBlt(d, 5, 0, 2, 2, h, 0, 0, 4, 2, SRCCOPY);
        printf(" pairs=%d%d%d%d%d:%06lX,%06lX,%06lX,%06lX,%06lX,%06lX,%06lX,%06lX,%06lX\n", ok[0], ok[1], ok[2], ok[3], ok[4],
               (unsigned long)GetPixel(d, 0, 0), (unsigned long)GetPixel(d, 1, 0), (unsigned long)GetPixel(d, 2, 0),
               (unsigned long)GetPixel(d, 3, 0), (unsigned long)GetPixel(d, 4, 0), (unsigned long)GetPixel(d, 5, 0),
               (unsigned long)GetPixel(d, 6, 0), (unsigned long)GetPixel(d, 5, 1), (unsigned long)GetPixel(d, 6, 1));
        SetStretchBltMode(d, COLORONCOLOR);
        DeleteDC(h);
        DeleteObject(hb);
    }

    /* 照镜子：目标宽给负的（从 8、从 7 起往左）、来源宽给负的、两边都负的 */
    st_clear(d);
    ok[0] = StretchBlt(d, 8, 0, -8, 1, s, 0, 0, 8, 1, SRCCOPY);
    st_row(a, sizeof a, d, 0, 10);
    st_clear(d);
    ok[1] = StretchBlt(d, 7, 0, -8, 1, s, 0, 0, 8, 1, SRCCOPY);
    st_row(b, sizeof b, d, 0, 10);
    st_clear(d);
    ok[2] = StretchBlt(d, 0, 0, 8, 1, s, 8, 0, -8, 1, SRCCOPY);
    st_row(c, sizeof c, d, 0, 10);
    st_clear(d);
    ok[3] = StretchBlt(d, 8, 0, -8, 1, s, 8, 0, -8, 1, SRCCOPY);
    st_row(e, sizeof e, d, 0, 10);
    printf("Window/stretch_mirror\tdst8=%d:%s dst7=%d:%s src=%d:%s both=%d:%s\n", ok[0], a, ok[1], b, ok[2], c, ok[3], e);

    /* 竖着：4 行变 7 行、变 3 行、倒过来 */
    st_clear(d);
    ok[0] = StretchBlt(d, 0, 0, 1, 7, s, 0, 0, 1, 4, SRCCOPY);
    ok[1] = StretchBlt(d, 1, 0, 1, 3, s, 0, 0, 1, 4, SRCCOPY);
    ok[2] = StretchBlt(d, 2, 4, 1, -4, s, 0, 0, 1, 4, SRCCOPY);
    st_col(a, sizeof a, d, 0, 8);
    st_col(b, sizeof b, d, 1, 4);
    st_col(c, sizeof c, d, 2, 6);
    printf("Window/stretch_tall\tok=%d%d%d 4to7=%s 4to3=%s flip=%s\n", ok[0], ok[1], ok[2], a, b, c);

    /* 缩小时几种方式怎么合：两个点变一个、四个点变两个（来源第 2 行换成 A、B、C、D）；HALFTONE 放大 */
    SetPixel(s, 0, 2, A);
    SetPixel(s, 1, 2, B);
    SetPixel(s, 2, 2, C);
    SetPixel(s, 3, 2, D);
    {
        int mode;
        printf("Window/stretch_shrink\t");
        for (mode = BLACKONWHITE; mode <= HALFTONE; mode++) {
            COLORREF one, two0, two1;
            SetStretchBltMode(d, mode);
            st_clear(d);
            ok[0] = StretchBlt(d, 0, 0, 1, 1, s, 0, 2, 2, 1, SRCCOPY);
            ok[1] = StretchBlt(d, 1, 0, 2, 1, s, 0, 2, 4, 1, SRCCOPY);
            one = GetPixel(d, 0, 0);
            two0 = GetPixel(d, 1, 0);
            two1 = GetPixel(d, 2, 0);
            printf("%s%d=%d%d:%06lX,%06lX,%06lX", mode == BLACKONWHITE ? "" : " ", mode, ok[0], ok[1], (unsigned long)one,
                   (unsigned long)two0, (unsigned long)two1);
        }
        printf("\n");
    }
    {
        int mode;
        printf("Window/stretch_up_modes\t");
        for (mode = BLACKONWHITE; mode <= HALFTONE; mode++) {
            SetStretchBltMode(d, mode);
            st_clear(d);
            ok[0] = StretchBlt(d, 0, 0, 4, 1, s, 0, 2, 2, 1, SRCCOPY);
            printf("%s%d=%d:%06lX,%06lX,%06lX,%06lX", mode == BLACKONWHITE ? "" : " ", mode, ok[0], (unsigned long)GetPixel(d, 0, 0),
                   (unsigned long)GetPixel(d, 1, 0), (unsigned long)GetPixel(d, 2, 0), (unsigned long)GetPixel(d, 3, 0));
        }
        printf("\n");
    }
    for (x = 0; x < 4; x++) SetPixel(s, x, 2, st_color((x + 2) % 8));
    SetStretchBltMode(d, COLORONCOLOR);

    /* 别的光栅操作、宽给 0、来源出界、不要来源的不给来源 */
    st_clear(d);
    ok[0] = StretchBlt(d, 0, 0, 4, 1, s, 0, 0, 2, 1, SRCINVERT);
    ok[1] = StretchBlt(d, 4, 0, 4, 1, s, 0, 0, 2, 1, NOTSRCCOPY);
    ok[2] = StretchBlt(d, 8, 0, 0, 1, s, 0, 0, 2, 1, SRCCOPY);
    ok[3] = StretchBlt(d, 8, 0, 2, 1, s, 0, 0, 0, 1, SRCCOPY);
    ok[4] = StretchBlt(d, 10, 0, 2, 1, NULL, 0, 0, 0, 0, BLACKNESS);
    ok[5] = StretchBlt(d, 12, 0, 2, 1, NULL, 0, 0, 1, 1, SRCCOPY);
    printf("Window/stretch_rop\tok=%d%d%d%d%d%d %06lX,%06lX,%06lX,%06lX", ok[0], ok[1], ok[2], ok[3], ok[4], ok[5],
           (unsigned long)GetPixel(d, 0, 0), (unsigned long)GetPixel(d, 3, 0), (unsigned long)GetPixel(d, 4, 0),
           (unsigned long)GetPixel(d, 7, 0));
    st_row(a, sizeof a, d, 0, 16);
    st_clear(d);
    ok[0] = StretchBlt(d, 0, 0, 8, 1, s, 6, 0, 4, 1, SRCCOPY);
    st_row(b, sizeof b, d, 0, 9);
    st_clear(d);
    ok[1] = StretchBlt(d, 0, 0, 4, 4, s, 4, 2, 4, 4, SRCCOPY);
    st_row(c, sizeof c, d, 1, 5);
    st_row(e, sizeof e, d, 2, 5);
    printf(" row=%s past=%d:%s below=%d:%s/%s\n", a, ok[0], b, ok[1], c, e);

    /* StretchDIBits：程序内存里的像素，从上往下、从下往上，整块、取一部分、放大、目标宽给负的；答几行 */
    st_info(&bi, 8, -4, 32);
    st_info(&up, 8, 4, 32);
    st_clear(d);
    r[0] = StretchDIBits(d, 0, 0, 8, 4, 0, 0, 8, 4, bits, &bi, DIB_RGB_COLORS, SRCCOPY);
    st_row(a, sizeof a, d, 0, 9);
    st_row(b, sizeof b, d, 3, 9);
    st_clear(d);
    r[1] = StretchDIBits(d, 0, 0, 3, 2, 2, 1, 3, 2, bits, &bi, DIB_RGB_COLORS, SRCCOPY);
    st_row(c, sizeof c, d, 0, 4);
    st_row(e, sizeof e, d, 1, 4);
    printf("Window/stretch_dibits\tdown=%d:%s/%s part=%d:%s/%s", r[0], a, b, r[1], c, e);
    st_clear(d);
    r[2] = StretchDIBits(d, 0, 0, 8, 4, 0, 0, 8, 4, bits, &up, DIB_RGB_COLORS, SRCCOPY);
    st_row(a, sizeof a, d, 0, 9);
    st_row(b, sizeof b, d, 3, 9);
    st_clear(d);
    r[3] = StretchDIBits(d, 0, 0, 3, 2, 2, 1, 3, 2, bits, &up, DIB_RGB_COLORS, SRCCOPY);
    st_row(c, sizeof c, d, 0, 4);
    st_row(e, sizeof e, d, 1, 4);
    printf(" up=%d:%s/%s up_part=%d:%s/%s", r[2], a, b, r[3], c, e);
    st_clear(d);
    r[4] = StretchDIBits(d, 0, 0, 16, 2, 0, 0, 8, 1, bits, &bi, DIB_RGB_COLORS, SRCCOPY);
    st_row(a, sizeof a, d, 0, 16);
    st_row(b, sizeof b, d, 1, 16);
    st_clear(d);
    r[5] = StretchDIBits(d, 8, 0, -8, 1, 0, 0, 8, 1, bits, &bi, DIB_RGB_COLORS, SRCCOPY);
    st_row(c, sizeof c, d, 0, 10);
    printf(" wide=%d:%s/%s mirror=%d:%s\n", r[4], a, b, r[5], c);

    /* SetDIBitsToDevice：整块、从下往上只给中间两行（起始行 1、2 行）、从上往下也一样、取一部分 */
    st_clear(d);
    r[0] = SetDIBitsToDevice(d, 0, 0, 8, 4, 0, 0, 0, 4, bits, &bi, DIB_RGB_COLORS);
    st_row(a, sizeof a, d, 0, 9);
    st_row(b, sizeof b, d, 3, 9);
    printf("Window/dib_to_device\tall=%d:%s/%s", r[0], a, b);
    st_clear(d);
    r[1] = SetDIBitsToDevice(d, 0, 0, 8, 4, 0, 0, 1, 2, bits, &up, DIB_RGB_COLORS);
    for (y = 0; y < 4; y++) {
        st_row(a, sizeof a, d, y, 8);
        printf("%s%s", y ? "/" : " up_lines=", a);
    }
    printf(",%d", r[1]);
    st_clear(d);
    r[2] = SetDIBitsToDevice(d, 0, 0, 8, 4, 0, 0, 1, 2, bits, &bi, DIB_RGB_COLORS);
    for (y = 0; y < 4; y++) {
        st_row(a, sizeof a, d, y, 8);
        printf("%s%s", y ? "/" : " down_lines=", a);
    }
    printf(",%d", r[2]);
    st_clear(d);
    r[3] = SetDIBitsToDevice(d, 0, 0, 3, 2, 2, 1, 0, 4, bits, &bi, DIB_RGB_COLORS);
    st_row(a, sizeof a, d, 0, 4);
    st_row(b, sizeof b, d, 1, 4);
    st_clear(d);
    r[4] = SetDIBitsToDevice(d, 0, 0, 3, 2, 2, 1, 0, 4, bits, &up, DIB_RGB_COLORS);
    st_row(c, sizeof c, d, 0, 4);
    st_row(e, sizeof e, d, 1, 4);
    printf(" part=%d:%s/%s up_part=%d:%s/%s", r[3], a, b, r[4], c, e);
    /* 只要一行（来源纵坐标 0、1）：是图的最上面一行还是最下面一行；目标有一截在左边外面 */
    st_clear(d);
    r[0] = SetDIBitsToDevice(d, 0, 0, 8, 1, 0, 0, 0, 4, bits, &bi, DIB_RGB_COLORS);
    r[1] = SetDIBitsToDevice(d, 0, 1, 8, 1, 0, 1, 0, 4, bits, &bi, DIB_RGB_COLORS);
    r[2] = SetDIBitsToDevice(d, 0, 2, 8, 1, 0, 0, 0, 4, bits, &up, DIB_RGB_COLORS);
    r[3] = SetDIBitsToDevice(d, 0, 3, 8, 1, 0, 1, 0, 4, bits, &up, DIB_RGB_COLORS);
    r[4] = SetDIBitsToDevice(d, -2, 4, 8, 1, 0, 0, 0, 4, bits, &bi, DIB_RGB_COLORS);
    printf(" one=%d,%d,%d,%d,%d:", r[0], r[1], r[2], r[3], r[4]);
    for (y = 0; y < 5; y++) {
        st_row(a, sizeof a, d, y, 8);
        printf("%s%s", y ? "/" : "", a);
    }
    printf("\n");

    /* GetDIBits 问格式：位数给 0、像素给 NULL；再给 32 位 BI_RGB、像素给 NULL（位图不能选在 DC 里） */
    SelectObject(s, s_old);
    {
        struct {
            BITMAPINFOHEADER h;
            DWORD colors[256];
        } q;
        memset(&q, 0, sizeof q);
        q.h.biSize = sizeof q.h;
        r[0] = GetDIBits(scr, sb, 0, 0, NULL, (BITMAPINFO *)&q, DIB_RGB_COLORS);
        printf("Window/getdibits_query\tret=%d %ldx%ld planes=%u bits=%u comp=%lu size=%lu used=%lu masks=%08lX,%08lX,%08lX", r[0],
               q.h.biWidth, q.h.biHeight, (unsigned)q.h.biPlanes, (unsigned)q.h.biBitCount, (unsigned long)q.h.biCompression,
               (unsigned long)q.h.biSizeImage, (unsigned long)q.h.biClrUsed, (unsigned long)q.colors[0], (unsigned long)q.colors[1],
               (unsigned long)q.colors[2]);
        memset(&q, 0, sizeof q);
        st_info((BITMAPINFO *)&q, 8, 4, 32);
        r[1] = GetDIBits(scr, sb, 0, 4, NULL, (BITMAPINFO *)&q, DIB_RGB_COLORS);
        printf(" rgb=%d %ldx%ld size=%lu", r[1], q.h.biWidth, q.h.biHeight, (unsigned long)q.h.biSizeImage);
        memset(&q, 0, sizeof q);
        st_info((BITMAPINFO *)&q, 8, 4, 24);
        r[2] = GetDIBits(scr, sb, 0, 4, NULL, (BITMAPINFO *)&q, DIB_RGB_COLORS);
        printf(" rgb24=%d size=%lu\n", r[2], (unsigned long)q.h.biSizeImage);
    }

    /* GetDIBits 读像素：从上往下、从下往上、从下往上只要第 1、2 行；不用的那个字节是什么 */
    {
        DWORD out[4 * 8];
        BITMAPINFO q;
        int i;
        memset(out, 0x55, sizeof out);
        st_info(&q, 8, -4, 32);
        r[0] = GetDIBits(scr, sb, 0, 4, out, &q, DIB_RGB_COLORS);
        printf("Window/getdibits_read\tdown=%d", r[0]);
        for (i = 0; i < 32; i += 7) printf(",%08lX", (unsigned long)out[i]);
        memset(out, 0x55, sizeof out);
        st_info(&q, 8, 4, 32);
        r[1] = GetDIBits(scr, sb, 0, 4, out, &q, DIB_RGB_COLORS);
        printf(" up=%d", r[1]);
        for (i = 0; i < 32; i += 7) printf(",%08lX", (unsigned long)out[i]);
        memset(out, 0x55, sizeof out);
        st_info(&q, 8, 4, 32);
        r[2] = GetDIBits(scr, sb, 1, 2, out, &q, DIB_RGB_COLORS);
        printf(" lines=%d,%08lX,%08lX,%08lX size=%lu", r[2], (unsigned long)out[0], (unsigned long)out[8], (unsigned long)out[16],
               (unsigned long)q.bmiHeader.biSizeImage);
        memset(out, 0x55, sizeof out);
        st_info(&q, 8, -4, 32);
        r[3] = GetDIBits(scr, sb, 1, 2, out, &q, DIB_RGB_COLORS);
        printf(" down_lines=%d,%08lX,%08lX,%08lX\n", r[3], (unsigned long)out[0], (unsigned long)out[8], (unsigned long)out[16]);
    }

    /* GetDIBits 24 位：3 个点宽的位图，每行 9 个字节补到 12 */
    {
        HBITMAP t = CreateCompatibleBitmap(scr, 3, 2);
        HGDIOBJ was = SelectObject(s, t);
        BYTE out[2 * 12];
        BITMAPINFO q;
        int i;
        for (x = 0; x < 3; x++) {
            SetPixel(s, x, 0, st_color(x));
            SetPixel(s, x, 1, st_color(x + 3));
        }
        SelectObject(s, was);
        memset(out, 0x55, sizeof out);
        st_info(&q, 3, -2, 24);
        r[0] = GetDIBits(scr, t, 0, 2, out, &q, DIB_RGB_COLORS);
        printf("Window/getdibits_24\tret=%d size=%lu bytes=", r[0], (unsigned long)q.bmiHeader.biSizeImage);
        for (i = 0; i < 24; i++) printf("%02X", out[i]);
        printf("\n");
        DeleteObject(t);
    }

    /* SetDIBits：写进没选在 DC 里的兼容位图，整块从上往下、从下往上只写第 1、2 行；答几行 */
    {
        HBITMAP t = CreateCompatibleBitmap(scr, 8, 4);
        HGDIOBJ was;
        r[0] = SetDIBits(scr, t, 0, 4, bits, &bi, DIB_RGB_COLORS);
        was = SelectObject(s, t);
        st_row(a, sizeof a, s, 0, 8);
        st_row(b, sizeof b, s, 3, 8);
        PatBlt(s, 0, 0, 8, 4, WHITENESS);
        SelectObject(s, was);
        r[1] = SetDIBits(scr, t, 1, 2, bits, &up, DIB_RGB_COLORS);
        was = SelectObject(s, t);
        printf("Window/setdibits\tdown=%d:%s/%s up_lines=%d:", r[0], a, b, r[1]);
        for (y = 0; y < 4; y++) {
            st_row(a, sizeof a, s, y, 8);
            printf("%s%s", y ? "/" : "", a);
        }
        printf("\n");
        SelectObject(s, was);
        DeleteObject(t);
    }

    /* GetBitmapBits、SetBitmapBits：设备相关位图的像素，从上往下一行接一行 */
    {
        DWORD out[4 * 8];
        DWORD two[2] = {st_dib(5), st_dib(6)};
        LONG need, got, set;
        memset(out, 0x55, sizeof out);
        need = GetBitmapBits(sb, 0, NULL);
        got = GetBitmapBits(sb, 40, out);
        set = SetBitmapBits(sb, 8, two);
        SelectObject(s, sb);
        printf("Window/bitmap_bits\tneed=%ld got=%ld %08lX,%08lX,%08lX,%08lX,%08lX,%08lX set=%ld %c%c%c\n", need, got,
               (unsigned long)out[0], (unsigned long)out[7], (unsigned long)out[8], (unsigned long)out[9], (unsigned long)out[10],
               (unsigned long)out[11], set, st_id(GetPixel(s, 0, 0)), st_id(GetPixel(s, 1, 0)), st_id(GetPixel(s, 2, 0)));
        SelectObject(s, s_old);
    }

    /* CreateDIBitmap：给像素（CBM_INIT）和不给的 */
    {
        HBITMAP t = CreateDIBitmap(scr, &bi.bmiHeader, CBM_INIT, bits, &bi, DIB_RGB_COLORS);
        HBITMAP u = CreateDIBitmap(scr, &up.bmiHeader, 0, NULL, NULL, 0);
        BITMAP bm, bm2;
        HGDIOBJ was;
        memset(&bm, 0, sizeof bm);
        memset(&bm2, 0, sizeof bm2);
        GetObjectW(t, sizeof bm, &bm);
        GetObjectW(u, sizeof bm2, &bm2);
        was = SelectObject(s, t);
        st_row(a, sizeof a, s, 0, 8);
        st_row(b, sizeof b, s, 3, 8);
        SelectObject(s, u);
        st_row(c, sizeof c, s, 0, 2);
        SelectObject(s, was);
        printf("Window/create_dibitmap\tinit=%d %ldx%ld,%u:%s/%s empty=%d %ldx%ld,%u:%s\n", t != NULL, bm.bmWidth, bm.bmHeight,
               (unsigned)bm.bmBitsPixel, a, b, u != NULL, bm2.bmWidth, bm2.bmHeight, (unsigned)bm2.bmBitsPixel, c);
        DeleteObject(t);
        DeleteObject(u);
    }

    DeleteDC(s);
    DeleteDC(d);
    DeleteObject(sb);
    DeleteObject(db);
    ReleaseDC(NULL, scr);
}
