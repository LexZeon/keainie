/* SPDX-License-Identifier: MIT
 * 字的轮廓和点阵（里程碑 M9：VLC 的界面库自己画字，先要每个字的框）。文档「GetGlyphOutlineW」「GLYPHMETRICS」「MAT2」
 * 「TTPOLYGONHEADER」「TTPOLYCURVE」「GetCharABCWidthsW」。形状用 Arial、Webdings 在字号等于每 em 单位数（2048）时问：
 * 那时一个单位一个像素，不受微调影响，Mac 上带的也是同一套轮廓。小字号的微调和字体版本有关，叫 info_，不比。
 * window.c 在 probe_async() 以后调 probe_outline()。 */
#ifndef GGO_UNHINTED
#define GGO_UNHINTED 0x100
#endif
static const MAT2 outl_same = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};

static HFONT outl_font(HDC dc, const WCHAR *face, int height, int width, int weight, int italic)
{
    HFONT f = CreateFontW(height, width, 0, 0, weight, italic, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS, 0, 0, 0, face);
    HFONT old = SelectObject(dc, f);
    if (old != GetStockObject(SYSTEM_FONT)) DeleteObject(old);
    return f;
}

static void outl_metrics(HDC dc, const char *name, UINT ch, UINT format, const MAT2 *mat)
{
    GLYPHMETRICS m;
    DWORD ret;
    memset(&m, 0x55, sizeof(m));
    ret = GetGlyphOutlineW(dc, ch, format, &m, 0, NULL, mat);
    printf(" | %s ret=%lx box=%u,%u origin=%ld,%ld inc=%d,%d", name, ret, m.gmBlackBoxX, m.gmBlackBoxY,
           m.gmptGlyphOrigin.x, m.gmptGlyphOrigin.y, m.gmCellIncX, m.gmCellIncY);
}

/* 每个轮廓：多少字节、哪种、起点；每段：哪种、几个点、头一个点和最后一个点 */
static void outl_shape(HDC dc, const char *row, UINT ch, UINT format, int most, const MAT2 *mat)
{
    static BYTE b[65536];
    GLYPHMETRICS m;
    DWORD n = GetGlyphOutlineW(dc, ch, format, &m, 0, NULL, mat), got, at = 0;
    int shown = 0, contours = 0, curves = 0, points = 0;
    got = n <= sizeof(b) ? GetGlyphOutlineW(dc, ch, format, &m, n, b, mat) : 0;
    printf("Window/outline_%s\tsize=%ld got=%ld box=%u,%u origin=%ld,%ld", row, (long)n, (long)got, m.gmBlackBoxX, m.gmBlackBoxY,
           m.gmptGlyphOrigin.x, m.gmptGlyphOrigin.y);
    while (got != GDI_ERROR && at + sizeof(TTPOLYGONHEADER) <= got) {
        const TTPOLYGONHEADER *h = (const TTPOLYGONHEADER *)(b + at);
        DWORD c = sizeof(*h);
        contours++;
        if (shown < most) printf(" | cb=%lu t%lu %d.%04x,%d.%04x", h->cb, h->dwType, h->pfxStart.x.value, h->pfxStart.x.fract,
                                 h->pfxStart.y.value, h->pfxStart.y.fract);
        while (c + 4 <= h->cb) {
            const TTPOLYCURVE *p = (const TTPOLYCURVE *)(b + at + c);
            const POINTFX *last = &p->apfx[p->cpfx ? p->cpfx - 1 : 0];
            curves++;
            points += p->cpfx;
            if (shown++ < most) printf(" ; t%u n%u %d.%04x,%d.%04x %d.%04x,%d.%04x", p->wType, p->cpfx, p->apfx[0].x.value,
                                       p->apfx[0].x.fract, p->apfx[0].y.value, p->apfx[0].y.fract, last->x.value, last->x.fract,
                                       last->y.value, last->y.fract);
            c += 4 + p->cpfx * sizeof(POINTFX);
        }
        if (!h->cb) break;
        at += h->cb;
    }
    printf(" | contours=%d curves=%d points=%d\n", contours, curves, points);
}

/* 点阵：要多大、照哪种对齐、最大的数、一共多少墨、头一行和末一行各多少墨 */
static void outl_bits(HDC dc, const char *name, UINT ch, UINT format, const MAT2 *mat)
{
    GLYPHMETRICS m;
    DWORD n = GetGlyphOutlineW(dc, ch, format, &m, 0, NULL, mat), got, x, y;
    DWORD pitch = format == GGO_BITMAP ? (m.gmBlackBoxX + 31) / 32 * 4 : (m.gmBlackBoxX + 3) & ~3u;
    unsigned top = 0, end = 0, max = 0;
    unsigned long long all = 0;
    BYTE *b = malloc(n == GDI_ERROR ? 1 : n + 8);
    memset(b, 0xcc, n == GDI_ERROR ? 1 : n + 8);
    got = GetGlyphOutlineW(dc, ch, format, &m, n, b, mat);
    printf(" | %s size=%ld fits=%d got=%d past=%d", name, (long)n, n == pitch * m.gmBlackBoxY, got == n, b[n] == 0xcc);
    for (y = 0; got == n && n == pitch * m.gmBlackBoxY && y < m.gmBlackBoxY; y++)
        for (x = 0; x < m.gmBlackBoxX; x++) {
            unsigned v = format == GGO_BITMAP ? (b[y * pitch + x / 8] >> (7 - x % 8)) & 1 : b[y * pitch + x];
            all += v;
            if (v > max) max = v;
            if (y == 0) top += v;
            if (y == m.gmBlackBoxY - 1) end += v;
        }
    printf(" max=%u all=%llu top=%u end=%u", max, all, top, end);
    free(b);
}

static void probe_outline(void)
{
    static const WCHAR letters[] = L"HIogL. ";
    static const MAT2 twice = {{0, 2}, {0, 0}, {0, 0}, {0, 2}}, turn = {{0, 0}, {0, 1}, {0, -1}, {0, 0}},
                      upside = {{0, 1}, {0, 0}, {0, 0}, {0, -1}}, half = {{0x8000, 0}, {0, 0}, {0, 0}, {0x8000, 0}},
                      lean = {{0, 1}, {0, 0}, {0x4000, 0}, {0, 1}}, zero = {{0, 0}, {0, 0}, {0, 0}, {0, 0}};
    HDC dc = CreateCompatibleDC(NULL);
    GLYPHMETRICS m, m2;
    BYTE small[64];
    WORD index = 0;
    ABC abc;
    DWORD a, b;
    char name[8];
    int i, x, y;

    outl_font(dc, L"Arial", -2048, 0, 400, 0);
    printf("Window/outline_metrics\t");
    for (i = 0; letters[i]; i++) {
        sprintf(name, "%x", letters[i]);
        outl_metrics(dc, name, letters[i], GGO_METRICS, &outl_same);
    }
    printf("\nWindow/outline_metrics_other\t");
    GetGlyphIndicesW(dc, L"g", 1, &index, 0);
    outl_metrics(dc, "index", index, GGO_METRICS | GGO_GLYPH_INDEX, &outl_same);
    outl_metrics(dc, "unhinted", 'g', GGO_METRICS | GGO_UNHINTED, &outl_same);
    outl_metrics(dc, "bitmap", 'g', GGO_BITMAP, &outl_same);
    outl_metrics(dc, "gray8", 'g', GGO_GRAY8_BITMAP, &outl_same);
    outl_metrics(dc, "native", 'g', GGO_NATIVE, &outl_same);
    outl_metrics(dc, "bezier", 'g', GGO_BEZIER, &outl_same);
    printf("\nWindow/outline_matrix\t");
    outl_metrics(dc, "twice", 'g', GGO_METRICS, &twice);
    outl_metrics(dc, "half", 'g', GGO_METRICS, &half);
    outl_metrics(dc, "turn", 'g', GGO_METRICS, &turn);
    outl_metrics(dc, "upside", 'g', GGO_METRICS, &upside);
    outl_metrics(dc, "lean", 'L', GGO_METRICS, &lean);
    printf("\nWindow/outline_abc\t");
    for (i = 0; letters[i]; i++) {
        GetCharABCWidthsW(dc, letters[i], letters[i], &abc);
        GetGlyphOutlineW(dc, letters[i], GGO_METRICS, &m, 0, NULL, &outl_same);
        printf(" %x:%d,%u,%d same=%d", letters[i], abc.abcA, abc.abcB, abc.abcC,
               abc.abcA == m.gmptGlyphOrigin.x && abc.abcB == m.gmBlackBoxX && abc.abcA + (int)abc.abcB + abc.abcC == m.gmCellIncX);
    }
    printf("\n");
    outl_shape(dc, "native_H", 'H', GGO_NATIVE, 20, &outl_same);
    outl_shape(dc, "native_o", 'o', GGO_NATIVE, 12, &outl_same);
    outl_shape(dc, "native_i", 'i', GGO_NATIVE, 12, &outl_same);
    outl_shape(dc, "native_space", ' ', GGO_NATIVE, 12, &outl_same);
    outl_shape(dc, "bezier_o", 'o', GGO_BEZIER, 12, &outl_same);
    outl_shape(dc, "info_native_half", 'o', GGO_NATIVE, 6, &half);
    outl_shape(dc, "native_turn", 'L', GGO_NATIVE, 12, &turn);
    printf("Window/outline_bits\t");
    outl_bits(dc, "bitmap", 'L', GGO_BITMAP, &outl_same);
    outl_bits(dc, "gray2", 'L', GGO_GRAY2_BITMAP, &outl_same);
    outl_bits(dc, "gray4", 'L', GGO_GRAY4_BITMAP, &outl_same);
    outl_bits(dc, "gray8", 'L', GGO_GRAY8_BITMAP, &outl_same);
    printf("\nWindow/outline_bits_space\t");
    outl_bits(dc, "bitmap", ' ', GGO_BITMAP, &outl_same);
    outl_bits(dc, "gray8", ' ', GGO_GRAY8_BITMAP, &outl_same);
    printf("\nWindow/outline_info_round\t");
    outl_bits(dc, "bitmap", 'o', GGO_BITMAP, &outl_same);
    outl_bits(dc, "gray8", 'o', GGO_GRAY8_BITMAP, &outl_same);
    /* 给错了的 */
    printf("\nWindow/outline_wrong\t");
    memset(small, 0xcc, sizeof(small));
#define OUTL_TRY(what, call) (SetLastError(0xbeef), a = (call), b = GetLastError(), printf(" %s=%lx,e%lx", what, a, b))
    OUTL_TRY("small", GetGlyphOutlineW(dc, 'H', GGO_BITMAP, &m, 16, small, &outl_same));
    printf(" kept=%d", small[0] == 0xcc);
    OUTL_TRY("small_native", GetGlyphOutlineW(dc, 'H', GGO_NATIVE, &m, 16, small, &outl_same));
    printf(" kept=%d", small[0] == 0xcc);
    OUTL_TRY("no_size", GetGlyphOutlineW(dc, 'H', GGO_NATIVE, &m, 0, small, &outl_same));
    OUTL_TRY("no_buffer", GetGlyphOutlineW(dc, 'H', GGO_NATIVE, &m, 64, NULL, &outl_same));
    OUTL_TRY("metrics_buffer", GetGlyphOutlineW(dc, 'H', GGO_METRICS, &m, 64, small, &outl_same));
    OUTL_TRY("format7", GetGlyphOutlineW(dc, 'H', 7, &m, 0, NULL, &outl_same));
    OUTL_TRY("format9", GetGlyphOutlineW(dc, 'H', 9, &m, 0, NULL, &outl_same));
    OUTL_TRY("no_matrix", GetGlyphOutlineW(dc, 'H', GGO_METRICS, &m, 0, NULL, NULL));
    OUTL_TRY("no_dc", GetGlyphOutlineW(NULL, 'H', GGO_METRICS, &m, 0, NULL, &outl_same));
    OUTL_TRY("zero", GetGlyphOutlineW(dc, 'H', GGO_METRICS, &m, 0, NULL, &zero));
    printf(" box=%u,%u", m.gmBlackBoxX, m.gmBlackBoxY);
    OUTL_TRY("far_index", GetGlyphOutlineW(dc, 0xfff0, GGO_METRICS | GGO_GLYPH_INDEX, &m, 0, NULL, &outl_same));
    OUTL_TRY("absent", GetGlyphOutlineW(dc, 0xe123, GGO_METRICS, &m, 0, NULL, &outl_same));
    GetGlyphOutlineW(dc, 0, GGO_METRICS | GGO_GLYPH_INDEX, &m2, 0, NULL, &outl_same);
    printf(" like_0=%d", !memcmp(&m, &m2, sizeof(m)));
    OUTL_TRY("ansi", GetGlyphOutlineA(dc, 'H', GGO_METRICS, &m, 0, NULL, &outl_same));
    GetGlyphOutlineW(dc, 'H', GGO_METRICS, &m2, 0, NULL, &outl_same);
    printf(" same=%d\n", !memcmp(&m, &m2, sizeof(m)));
    /* 拉宽的、假的粗和斜（Webdings 只有平常的一种） */
    outl_font(dc, L"Arial", -2048, 1808, 400, 0);
    printf("Window/outline_made\t");
    outl_metrics(dc, "wide", 'H', GGO_METRICS, &outl_same);
    outl_font(dc, L"Webdings", -2048, 0, 400, 0);
    outl_metrics(dc, "plain", 'g', GGO_METRICS, &outl_same);
    outl_font(dc, L"Webdings", -2048, 0, 400, 1);
    outl_metrics(dc, "italic", 'g', GGO_METRICS, &outl_same);
    outl_metrics(dc, "italic_native", 'g', GGO_NATIVE, &outl_same);
    printf("\n");
    outl_shape(dc, "native_italic", 'g', GGO_NATIVE, 6, &outl_same);
    SelectObject(dc, GetStockObject(SYSTEM_FONT));
    printf("Window/outline_raster\t");
    OUTL_TRY("metrics", GetGlyphOutlineW(dc, 'H', GGO_METRICS, &m, 0, NULL, &outl_same));
    OUTL_TRY("bitmap", GetGlyphOutlineW(dc, 'H', GGO_BITMAP, &m, 0, NULL, &outl_same));
    /* 假的粗体：真 Windows 宽多一个像素，高反倒少 8 个，说不清，不比 */
    outl_font(dc, L"Webdings", -2048, 0, 700, 0);
    printf("\nWindow/outline_info_bold\t");
    outl_metrics(dc, "bold", 'g', GGO_METRICS, &outl_same);
    /* 小字号：微调过的，只看个样子 */
    outl_font(dc, L"Arial", -20, 0, 400, 0);
    printf("\nWindow/outline_info_small\t");
    outl_metrics(dc, "hinted", 'g', GGO_METRICS, &outl_same);
    outl_metrics(dc, "unhinted", 'g', GGO_METRICS | GGO_UNHINTED, &outl_same);
    outl_metrics(dc, "gray8", 'g', GGO_GRAY8_BITMAP, &outl_same);
    outl_metrics(dc, "gray8_unhinted", 'g', GGO_GRAY8_BITMAP | GGO_UNHINTED, &outl_same);
    outl_metrics(dc, "native", 'g', GGO_NATIVE, &outl_same);
    {
        static BYTE big[4096];
        a = GetGlyphOutlineW(dc, 'g', GGO_GRAY8_BITMAP | GGO_UNHINTED, &m, sizeof(big), big, &outl_same);
        printf("\nWindow/outline_info_gray\tret=%ld", (long)a);
        for (y = 0; y < (int)m.gmBlackBoxY; y++) {
            printf(" ");
            for (x = 0; x < (int)m.gmBlackBoxX; x++) printf("%02x", big[y * ((m.gmBlackBoxX + 3) & ~3u) + x]);
        }
    }
    printf("\n");
    DeleteObject(SelectObject(dc, GetStockObject(SYSTEM_FONT)));
    DeleteDC(dc);
}
