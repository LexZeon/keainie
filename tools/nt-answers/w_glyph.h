/* SPDX-License-Identifier: MIT
 * 字形号和每个字的宽（里程碑 M2：输入框、地址栏的字经 Uniscribe 排，要这些；文档「GetGlyphIndicesW」「GetCharABCWidthsW」
 * 「GetCharABCWidthsI」「GetCharWidth32W」「GetCharWidthI」「GetTextCharsetInfo」「GetFontData」「GetOutlineTextMetricsW」
 * 「ScriptStringAnalyse」「ScriptStringOut」「ScriptString_pSize」）。
 * 字形号、宽在每台机器的字体里不一样，多半打「对不对得上」：字形号认不认得、找不到的标成什么；ABC 三段加起来等不等于 GetCharWidth32W、
 * 等不等于 GetTextExtentPoint32W；按字形号问的和按字问的一样不一样；ScriptStringOut 画的和 ExtTextOutW 画的像素一样不一样。
 * 只用 Windows 和 Mac 都有的 Arial。usp10 用 LoadLibrary 取（window.c 只链 user32、gdi32）。
 * window.c 在 main 前包含这个文件，双击几问以后调 probe_glyph()。 */
#include <usp10.h>

typedef HRESULT(WINAPI *gl_analyse_t)(HDC, const void *, int, int, int, DWORD, int, SCRIPT_CONTROL *, SCRIPT_STATE *,
                                      const int *, SCRIPT_TABDEF *, const BYTE *, SCRIPT_STRING_ANALYSIS *);
typedef HRESULT(WINAPI *gl_out_t)(SCRIPT_STRING_ANALYSIS, int, int, UINT, const RECT *, int, int, BOOL);
typedef HRESULT(WINAPI *gl_free_t)(SCRIPT_STRING_ANALYSIS *);
typedef const SIZE *(WINAPI *gl_size_t)(SCRIPT_STRING_ANALYSIS);

static HFONT gl_font(LONG height)
{
    LOGFONTW lf;
    memset(&lf, 0, sizeof lf);
    lf.lfHeight = height;
    lf.lfWeight = FW_NORMAL;
    lf.lfCharSet = ANSI_CHARSET;
    lf.lfQuality = NONANTIALIASED_QUALITY;
    lstrcpynW(lf.lfFaceName, L"Arial", LF_FACESIZE);
    return CreateFontIndirectW(&lf);
}

/* 一块 32 位的白底画布，选上字体、透明背景、黑字 */
static HDC gl_canvas(HFONT font, DWORD **bits, HBITMAP *bitmap)
{
    BITMAPINFO bi;
    HDC dc = CreateCompatibleDC(NULL);
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = 240; bi.bmiHeader.biHeight = -40;
    bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32; bi.bmiHeader.biCompression = BI_RGB;
    *bitmap = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)bits, NULL, 0);
    SelectObject(dc, *bitmap);
    memset(*bits, 0xff, 240 * 40 * 4);
    SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, RGB(0, 0, 0));
    return dc;
}

/* 按字问的宽和按字形号问的宽差在哪：Arial 几个字号下 A、i、W、1、空格的 GetCharWidth32W、GetCharWidthI、两种 ABC 的数，
 * 和 head 表的 unitsPerEm、hmtx 表里的原始宽（设计单位），看按字形号的是不是没经 hdmx 那张按字号取整的表 */
static void probe_glyph_numbers(void)
{
    static const LONG heights[] = {-16, -13, -11, -24};
    static const WCHAR chars[] = L"AiW1 ";
    int h, i;
    for (h = 0; h < 4; h++) {
        HFONT font = gl_font(heights[h]);
        HDC dc = CreateCompatibleDC(NULL);
        TEXTMETRICW tm;
        SelectObject(dc, font);
        GetTextMetricsW(dc, &tm);
        for (i = 0; i < 5; i++) {
            WORD g = 0;
            INT cw = 0, iw = 0;
            ABC by_char, by_index;
            FLOAT fw = 0;
            memset(&by_char, 0, sizeof by_char); memset(&by_index, 0, sizeof by_index);
            GetGlyphIndicesW(dc, &chars[i], 1, &g, 0);
            GetCharWidth32W(dc, chars[i], chars[i], &cw);
            GetCharWidthI(dc, 0, 1, &g, &iw);
            GetCharABCWidthsW(dc, chars[i], chars[i], &by_char);
            GetCharABCWidthsI(dc, 0, 1, &g, &by_index);
            GetCharWidthFloatW(dc, chars[i], chars[i], &fw);
            /* 小数乘一万打整数：C 运行库不同，%.3f 的末位舍入不一样（2022 答 0.563、2025 答 0.562） */
            printf("Window/glyph_n%d_%d\theight=%d ppem=%d char=%d index=%d float_x10000=%d\n", -(int)heights[h], i,
                   (int)tm.tmHeight, (int)(tm.tmHeight - tm.tmInternalLeading), cw, iw, (int)(fw * 10000.0f + 0.5f));
            printf("Window/glyph_abc%d_%d\tabc=%d,%u,%d abc_i=%d,%u,%d\n", -(int)heights[h], i, by_char.abcA, by_char.abcB, by_char.abcC,
                   by_index.abcA, by_index.abcB, by_index.abcC);
        }
        DeleteDC(dc);
        DeleteObject(font);
    }
}

static void probe_glyph(void)
{
    static const WCHAR text[] = L"Z:\\data\\7z AB";
    HFONT font = gl_font(-16);
    HDC dc = CreateCompatibleDC(NULL);
    WORD g[8];
    ABC abc[32], abc_i[2];
    INT width = 0, width_i = 0, widths[26];
    SIZE extent;
    DWORD n;
    int i, sum;

    SelectObject(dc, font);

    /* 字形号：A、B、空格认得，A 和 B 不一样；私用区的 U+E000 Arial 里没有：标了的答 0xFFFF，没标的答什么 */
    n = GetGlyphIndicesW(dc, L"AB \xE000", 4, g, 0);
    printf("Window/glyph_indices\tcount=%lu a=%d b=%d space=%d a_ne_b=%d missing_unmarked=%x\n", (unsigned long)n, g[0] != 0, g[1] != 0,
           g[2] != 0, g[0] != g[1], g[3]);
    n = GetGlyphIndicesW(dc, L"A\xE000", 2, g, GGI_MARK_NONEXISTING_GLYPHS);
    printf("Window/glyph_indices_marked\tcount=%lu a=%d missing=%x\n", (unsigned long)n, g[0] != 0, g[1]);
    SetLastError(0xdead);
    n = GetGlyphIndicesW(dc, L"A", 0, g, 0);
    printf("Window/glyph_indices_none\tcount=%lu error=%lx\n", (unsigned long)n, GetLastError());
    SetLastError(0xdead);
    n = GetGlyphIndicesW((HDC)0x12345, L"A", 1, g, 0);
    printf("Window/glyph_indices_bad_dc\tcount=%lx error=%lx\n", (unsigned long)n, GetLastError());

    /* A 的 ABC 三段、字宽、一串的宽对不对得上；按字形号问的一样不一样 */
    memset(abc, 0, sizeof abc);
    i = GetCharABCWidthsW(dc, 'A', 'A', abc);
    GetCharWidth32W(dc, 'A', 'A', &width);
    GetTextExtentPoint32W(dc, L"A", 1, &extent);
    GetGlyphIndicesW(dc, L"A", 1, g, 0);
    memset(abc_i, 0, sizeof abc_i);
    /* 先问完再打：printf 的参数先算哪个 C 没有规定（mingw 从右往左，ADR 0310） */
    sum = GetCharABCWidthsI(dc, 0, 1, g, abc_i) != 0;
    printf("Window/glyph_abc_a\tok=%d b_positive=%d sum_is_width=%d width_is_extent=%d by_index_ok=%d by_index_same=%d\n", i != 0,
           abc[0].abcB > 0, abc[0].abcA + (int)abc[0].abcB + abc[0].abcC == width, width == extent.cx, sum,
           !memcmp(&abc[0], &abc_i[0], sizeof abc[0]));
    /* 按字形号问宽：一个、连着几个号（g 给 NULL 是从第一个参数起连着的号） */
    sum = GetCharWidthI(dc, 0, 1, g, &width_i) != 0;
    printf("Window/glyph_width_i\tok=%d same=%d\n", sum, width_i == width);
    width_i = 0;
    sum = GetCharWidthI(dc, g[0], 1, NULL, &width_i) != 0;
    printf("Window/glyph_width_i_range\tok=%d same=%d\n", sum, width_i == width);

    /* A 到 Z 一起问：每个的 ABC 加起来、字宽加起来都等于一串的宽（GDI 不自己调字距） */
    i = GetCharABCWidthsW(dc, 'A', 'Z', abc);
    GetCharWidth32W(dc, 'A', 'Z', widths);
    GetTextExtentPoint32W(dc, L"ABCDEFGHIJKLMNOPQRSTUVWXYZ", 26, &extent);
    {
        int same = 1, total = 0;
        for (sum = 0; sum < 26; sum++) {
            same &= abc[sum].abcA + (int)abc[sum].abcB + abc[sum].abcC == widths[sum];
            total += widths[sum];
        }
        printf("Window/glyph_abc_range\tok=%d each_sum_is_width=%d total_is_extent=%d\n", i != 0, same, total == extent.cx);
    }
    /* 倒过来的范围、坏 DC */
    SetLastError(0xdead);
    i = GetCharABCWidthsW(dc, 'Z', 'A', abc);
    printf("Window/glyph_abc_reversed\tok=%d error=%lx\n", i != 0, GetLastError());
    SetLastError(0xdead);
    i = GetCharABCWidthsW((HDC)0x12345, 'A', 'A', abc);
    printf("Window/glyph_abc_bad_dc\tok=%d error=%lx\n", i != 0, GetLastError());
    /* 中文字 Arial 里没有：问得到吗、宽是多少（字体链接的字） */
    memset(abc, 0, sizeof abc);
    i = GetCharABCWidthsW(dc, 0x6570, 0x6570, abc);
    GetCharWidth32W(dc, 0x6570, 0x6570, &width);
    printf("Window/glyph_abc_cjk\tok=%d sum_is_width=%d\n", i != 0, abc[0].abcA + (int)abc[0].abcB + abc[0].abcC == width);

    /* 字符集和字体签名 */
    {
        FONTSIGNATURE fs;
        memset(&fs, 0, sizeof fs);
        i = GetTextCharsetInfo(dc, &fs, 0);
        printf("Window/glyph_charset\tcharset=%d latin1=%d same_as_get=%d null_ok=%d\n", i, (fs.fsCsb[0] & 1) != 0, GetTextCharset(dc) == i,
               GetTextCharsetInfo(dc, NULL, 0) == i);
    }

    /* 字体文件里的表：整个文件多大、head 表的版本、没有的表 */
    {
        BYTE head[4] = {0};
        DWORD whole = GetFontData(dc, 0, 0, NULL, 0);
        DWORD got = GetFontData(dc, 0x64616568 /* 'head' */, 0, head, 4);
        DWORD missing = GetFontData(dc, 0x7a7a7a7a /* 'zzzz' */, 0, NULL, 0);
        DWORD past = GetFontData(dc, 0x64616568, 0x100000, head, 4);
        printf("Window/glyph_font_data\twhole_big=%d head_got=%lu head_version=%02x%02x%02x%02x missing=%lx past_end=%lx\n", whole > 10000 && whole != GDI_ERROR,
               (unsigned long)got, head[0], head[1], head[2], head[3], (unsigned long)missing, (unsigned long)past);
    }

    /* 轮廓字体的度量：要多大、填出来的大小、里面的 TEXTMETRIC 和 GetTextMetricsW 一样、EM 方格 */
    {
        UINT need = GetOutlineTextMetricsW(dc, 0, NULL);
        OUTLINETEXTMETRICW *otm = (OUTLINETEXTMETRICW *)malloc(need ? need : 1);
        TEXTMETRICW tm;
        UINT got = need ? GetOutlineTextMetricsW(dc, need, otm) : 0;
        GetTextMetricsW(dc, &tm);
        printf("Window/glyph_otm\tneed_more=%d got_is_need=%d size_field=%d tm_same=%d em=%u ascent_positive=%d\n",
               need > sizeof(OUTLINETEXTMETRICW), got == need, got && otm->otmSize == need, got && !memcmp(&otm->otmTextMetrics, &tm, sizeof tm),
               got ? otm->otmEMSquare : 0, got && otm->otmAscent > 0);
        SetLastError(0xdead);
        printf("Window/glyph_otm_small\tgot=%u error=%lx\n", GetOutlineTextMetricsW(dc, 8, otm), GetLastError());
        free(otm);
    }
    DeleteDC(dc);

    /* Uniscribe 排一串（输入框的那几个标志）：宽和 GetTextExtentPoint32W 一样；画出来的和 ExtTextOutW 一样 */
    {
        HMODULE usp = LoadLibraryW(L"usp10.dll");
        gl_analyse_t analyse = (gl_analyse_t)(void *)GetProcAddress(usp, "ScriptStringAnalyse");
        gl_out_t out = (gl_out_t)(void *)GetProcAddress(usp, "ScriptStringOut");
        gl_free_t release = (gl_free_t)(void *)GetProcAddress(usp, "ScriptStringFree");
        gl_size_t size = (gl_size_t)(void *)GetProcAddress(usp, "ScriptString_pSize");
        DWORD *a_bits, *b_bits;
        HBITMAP a_map, b_map;
        HDC a = gl_canvas(font, &a_bits, &a_map), b = gl_canvas(font, &b_bits, &b_map);
        SCRIPT_STRING_ANALYSIS ssa = NULL;
        HRESULT hr = E_FAIL, drew = E_FAIL;
        int len = lstrlenW(text), ink = 0, same;
        SIZE want = {0, 0}, got = {0, 0};
        if (analyse && out && release && size) {
            hr = analyse(a, text, len, len * 3 / 2 + 16, -1, SSA_LINK | SSA_FALLBACK | SSA_GLYPHS, -1, NULL, NULL, NULL, NULL, NULL, &ssa);
            if (SUCCEEDED(hr)) {
                got = *size(ssa);
                drew = out(ssa, 4, 4, 0, NULL, 0, 0, FALSE);
                release(&ssa);
            }
        }
        GetTextExtentPoint32W(b, text, len, &want);
        ExtTextOutW(b, 4, 4, 0, NULL, text, len, NULL);
        GdiFlush();
        same = !memcmp(a_bits, b_bits, 240 * 40 * 4);
        for (i = 0; i < 240 * 40; i++) ink += (b_bits[i] & 0xffffff) != 0xffffff;
        printf("Window/glyph_usp_string\tloaded=%d analyse=%lx out=%lx width_same=%d height_same=%d ink=%d same_pixels=%d\n", analyse != NULL,
               (unsigned long)hr, (unsigned long)drew, got.cx == want.cx, got.cy == want.cy, ink > 20, same);
        DeleteDC(a); DeleteDC(b); DeleteObject(a_map); DeleteObject(b_map);
    }
    DeleteObject(font);
    probe_glyph_numbers();
}
