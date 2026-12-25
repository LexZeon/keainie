/* SPDX-License-Identifier: MIT
 * 程序画图标、表情用的几个字体（文档「Segoe Fluent Icons font」「Segoe MDL2 Assets icons」「Segoe UI Symbol」「Segoe UI Emoji」）：
 * 列不列得出来、度量多少、几个常用的码点有没有字形、多宽、墨框在哪（每 em 1000 像素），DirectWrite 认不认得、是不是彩色的、
 * 别的字体里没有的字去哪个字体找（IDWriteFontFallback::MapCharacters）。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dwrite_3.h>
#include <stdio.h>
#include <string.h>

static const WCHAR *const names[] = {L"Segoe UI Emoji", L"Segoe UI Symbol", L"Segoe MDL2 Assets", L"Segoe Fluent Icons", L"Segoe UI Historic",
                                     L"Segoe Icons", L"Marlett", L"Webdings", L"Wingdings", L"Wingdings 2", L"Wingdings 3", L"Symbol", L"HoloLens MDL2 Assets"};
static int rows;
static char first[200];

static void narrow(char *to, const WCHAR *from)
{
    while (*from) *to++ = *from == ' ' ? '_' : *from < 0x80 ? (char)*from : '?', from++;
    *to = 0;
}

static int CALLBACK each(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM p)
{
    const ENUMLOGFONTEXW *e = (const ENUMLOGFONTEXW *)lf;
    (void)p;
    if (!rows++) {
        char a[64], b[64], c[64], d[64];
        narrow(a, lf->lfFaceName), narrow(b, e->elfFullName), narrow(c, e->elfStyle), narrow(d, e->elfScript);
        sprintf(first, "%s/%s/%s/%s cs=%d w=%ld type=%lu pf=%x h=%ld", a, b, c, d, lf->lfCharSet, lf->lfWeight, type, tm->tmPitchAndFamily, tm->tmHeight);
    }
    return 1;
}

static void gdi(HDC dc, const WCHAR *name)
{
    static const int sets[] = {DEFAULT_CHARSET, ANSI_CHARSET, SYMBOL_CHARSET, GB2312_CHARSET};
    static BYTE room[1 << 16];
    LOGFONTW lf;
    TEXTMETRICW t;
    OUTLINETEXTMETRICW o;
    GLYPHSET *set = (GLYPHSET *)room;
    char n[64];
    WCHAR got[64];
    HFONT font, old;
    int i;
    narrow(n, name);
    memset(&lf, 0, sizeof lf);
    lf.lfCharSet = DEFAULT_CHARSET;
    lstrcpyW(lf.lfFaceName, name);
    rows = 0, first[0] = 0;
    EnumFontFamiliesExW(dc, &lf, each, 0, 0);
    printf("icons_list_%s\t%d %s\n", n, rows, first);
    printf("icons_face_%s\t", n);
    for (i = 0; i < 4; i++) {
        font = CreateFontW(-100, 0, 0, 0, 400, 0, 0, 0, sets[i], 0, 0, 0, 0, name), old = SelectObject(dc, font);
        GetTextFaceW(dc, 64, got), narrow(first, got);
        printf("%s%d=%s/%d", i ? " " : "", sets[i], first, GetTextCharset(dc));
        DeleteObject(SelectObject(dc, old));
    }
    printf("\n");
    font = CreateFontW(-1000, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, name), old = SelectObject(dc, font);
    GetTextMetricsW(dc, &t);
    printf("icons_metrics_%s\th=%ld a=%ld d=%ld in=%ld out=%ld ave=%ld max=%ld w=%ld first=%x last=%x default=%x break=%x pf=%x cs=%d\n", n, t.tmHeight,
           t.tmAscent, t.tmDescent, t.tmInternalLeading, t.tmExternalLeading, t.tmAveCharWidth, t.tmMaxCharWidth, t.tmWeight, t.tmFirstChar,
           t.tmLastChar, t.tmDefaultChar, t.tmBreakChar, t.tmPitchAndFamily, t.tmCharSet);
    memset(&o, 0, sizeof o);
    if (GetOutlineTextMetricsW(dc, sizeof o, &o))
        printf("icons_outline_%s\tem=%u a=%d d=%d gap=%u panose=%d,%d,%d box=%ld,%ld,%ld,%ld x=%u cap=%u\n", n, o.otmEMSquare, o.otmAscent, o.otmDescent,
               o.otmLineGap, o.otmPanoseNumber.bFamilyType, o.otmPanoseNumber.bSerifStyle, o.otmPanoseNumber.bWeight, o.otmrcFontBox.left,
               o.otmrcFontBox.top, o.otmrcFontBox.right, o.otmrcFontBox.bottom, o.otmsXHeight, o.otmsCapEmHeight);
    if (GetFontUnicodeRanges(dc, 0) <= sizeof room && GetFontUnicodeRanges(dc, set)) {
        int own = 0, low = 0;
        DWORD k;
        for (k = 0; k < set->cRanges; k++)
            if (set->ranges[k].wcLow >= 0xe000 && set->ranges[k].wcLow < 0xf900) own += set->ranges[k].cGlyphs;
            else if (set->ranges[k].wcLow < 0x80) low += set->ranges[k].cGlyphs;
        printf("info_icons_ranges_%s\tglyphs=%lu ranges=%lu own=%d low=%d\n", n, set->cGlyphsSupported, set->cRanges, own, low);
    }
    DeleteObject(SelectObject(dc, old));
}

/* 码点有没有字形、多宽、墨框（左、上、宽、高；上是离基线多高） */
static void boxes(HDC dc, const WCHAR *name, const DWORD *cps, int count)
{
    HFONT font = CreateFontW(-1000, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, name), old = SelectObject(dc, font);
    static const MAT2 same = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};
    char n[64];
    int i;
    narrow(n, name);
    for (i = 0; i < count; i++) {
        WCHAR c = (WCHAR)cps[i];
        WORD g = 0;
        GLYPHMETRICS m;
        INT wide = -1;
        GetGlyphIndicesW(dc, &c, 1, &g, GGI_MARK_NONEXISTING_GLYPHS);
        printf("icons_box_%s_%04lx\t", n, cps[i]);
        if (g == 0xffff) { printf("none\n"); continue; }
        GetCharWidthI(dc, 0, 1, &g, &wide);
        memset(&m, 0, sizeof m);
        GetGlyphOutlineW(dc, g, GGO_METRICS | GGO_GLYPH_INDEX, &m, 0, 0, &same);
        printf("wide=%d box=%ld,%ld,%u,%u\n", wide, m.gmptGlyphOrigin.x, m.gmptGlyphOrigin.y, m.gmBlackBoxX, m.gmBlackBoxY);
    }
    DeleteObject(SelectObject(dc, old));
}

/* MapCharacters 要的一段字 */
typedef struct { IDWriteTextAnalysisSource iface; const WCHAR *text; UINT32 length; const WCHAR *locale; } Source;
static HRESULT STDMETHODCALLTYPE source_query(IDWriteTextAnalysisSource *s, REFIID id, void **o) 
{
    (void)s;
    if (IsEqualIID(id, &IID_IUnknown) || IsEqualIID(id, &IID_IDWriteTextAnalysisSource)) return *o = s, S_OK;
    return *o = 0, E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE source_count(IDWriteTextAnalysisSource *s) { (void)s; return 2; }
static HRESULT STDMETHODCALLTYPE source_at(IDWriteTextAnalysisSource *s, UINT32 at, const WCHAR **text, UINT32 *n)
{
    Source *o = (Source *)s;
    *text = at < o->length ? o->text + at : 0, *n = at < o->length ? o->length - at : 0;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE source_before(IDWriteTextAnalysisSource *s, UINT32 at, const WCHAR **text, UINT32 *n)
{
    Source *o = (Source *)s;
    *text = at && at <= o->length ? o->text : 0, *n = at && at <= o->length ? at : 0;
    return S_OK;
}
static DWRITE_READING_DIRECTION STDMETHODCALLTYPE source_way(IDWriteTextAnalysisSource *s) { (void)s; return DWRITE_READING_DIRECTION_LEFT_TO_RIGHT; }
static HRESULT STDMETHODCALLTYPE source_locale(IDWriteTextAnalysisSource *s, UINT32 at, UINT32 *n, const WCHAR **locale)
{
    Source *o = (Source *)s;
    *n = o->length - at, *locale = o->locale;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE source_numbers(IDWriteTextAnalysisSource *s, UINT32 at, UINT32 *n, IDWriteNumberSubstitution **sub)
{
    *n = ((Source *)s)->length - at, *sub = 0;
    return S_OK;
}
static IDWriteTextAnalysisSourceVtbl source_table = {source_query, source_count, source_count, source_at, source_before, source_way, source_locale, source_numbers};

static void family_name(IDWriteFont *font, char *to)
{
    IDWriteFontFamily *family;
    IDWriteLocalizedStrings *strings;
    WCHAR name[80] = {0};
    IDWriteFont_GetFontFamily(font, &family);
    IDWriteFontFamily_GetFamilyNames(family, &strings);
    IDWriteLocalizedStrings_GetString(strings, 0, name, 80);
    narrow(to, name);
}

/* 没说原来是什么字体时，每个字去哪个家族找：表情的、符号的各有哪些 */
static void falls(IDWriteFontFallback *fallback, IDWriteFontCollection *all, const WCHAR *locale, const char *wanted, const char *shown)
{
    static const UINT32 spans[][2] = {{0xa0, 0xff}, {0x2000, 0x2bff}, {0x3000, 0x303f}, {0x3200, 0x33ff}, {0x1f000, 0x1fbff}};
    unsigned k;
    for (k = 0; k < sizeof spans / sizeof *spans; k++) {
        UINT32 c, start = 0, last = 0;
        printf("icons_fall_%s_%S_%x\t", shown, locale, spans[k][0]);
        for (c = spans[k][0]; c <= spans[k][1] + 1; c++) {
            int is = 0;
            if (c <= spans[k][1]) {
                WCHAR text[3] = {0};
                Source source = {{&source_table}, text, 1, locale};
                IDWriteFont *font = 0;
                char name[80] = "none";
                float scale;
                UINT32 n = 0;
                if (c < 0x10000) text[0] = (WCHAR)c;
                else text[0] = (WCHAR)(0xd7c0 + (c >> 10)), text[1] = (WCHAR)(0xdc00 | (c & 0x3ff)), source.length = 2;
                IDWriteFontFallback_MapCharacters(fallback, &source.iface, 0, source.length, all, 0, 400, 0, 5, &n, &font, &scale);
                if (font) family_name(font, name), IDWriteFont_Release(font);
                is = !strcmp(name, wanted);
            }
            if (is && !start) start = c;
            if (is) last = c;
            if (!is && start) {
                if (last == start) printf("%x ", start);
                else printf("%x-%x ", start, last);
                start = 0;
            }
        }
        printf("\n");
    }
}

int main(void)
{
    static const DWORD windows[] = {0xe921, 0xe922, 0xe923, 0xe8bb, 0xef2c, 0xef2d, 0xef2e, 0xef2f, 0xe700, 0xe70d, 0xe70e, 0xe76b, 0xe76c, 0xe710, 0xe711,
                                    0xe712, 0xe713, 0xe721, 0xe72a, 0xe72b, 0xe73e, 0xe8fb, 0xe739, 0xe73a, 0xe768, 0xe80f, 0xe971, 0xe96d, 0xedd6, 0xeddc,
                                    0xeccb, 0xf78a, 0x20, 0x41, 0xe000, 0xe100, 0xe10a, 0xe001, 0xe0a2, 0xe1a3, 0x2713};
    static const DWORD symbols[] = {0x20, 0x41, 0x2190, 0x2713, 0x2714, 0x2715, 0x2716, 0x2605, 0x2606, 0x260e, 0x2699, 0x25b6, 0x25bc, 0x23f8, 0x2611, 0x2665, 0xe001,
                                    0xe0a2, 0xe100, 0xe102, 0xe10a, 0xe10b, 0xe115, 0xe11a, 0xe1a3, 0xe700, 0xe8bb};
    static const DWORD letters[] = {0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x61, 0x62, 0x67, 0x68, 0x69, 0x6e, 0x6f, 0x72, 0x73, 0x75, 0x76, 0x77, 0x78, 0x79};
    static const WCHAR *const texts[] = {L"\xd83d\xde00", L"\x2764", L"\x2764\xfe0f", L"\x2764\xfe0e", L"\x2714", L"\x2713", L"\x2699", L"\x25b6", L"\x25b6\xfe0f",
                                         L"\x260e", L"\xe700", L"\xe8bb", L"\xe100", L"\xe001", L"\x23f8", L"\xd83d\xdc68\x200d\xd83d\xdc69\x200d\xd83d\xdc67",
                                         L"\xd83d\xdc4d\xd83c\xdffd", L"\xd83c\xdde8\xd83c\xddf3", L"1\xfe0f\x20e3", L"A\xd83d\xde00" L"B", L"\x2190", L"\x2500", L"\x25a0", L"\x2605",
                                         L"\x2600", L"\x263a", L"\x3297", L"\xd83c\xdf0f"};
    HDC dc = CreateCompatibleDC(0);
    IDWriteFactory3 *factory = 0;
    IDWriteFontCollection *all = 0;
    IDWriteFontFallback *fallback = 0;
    HKEY key;
    unsigned i;
    HRESULT hr;
    setvbuf(stdout, 0, _IONBF, 0);
    for (i = 0; i < sizeof names / sizeof *names; i++) gdi(dc, names[i]);
    boxes(dc, L"Segoe MDL2 Assets", windows, sizeof windows / sizeof *windows);
    boxes(dc, L"Segoe Fluent Icons", windows, sizeof windows / sizeof *windows);
    boxes(dc, L"Segoe UI Symbol", symbols, sizeof symbols / sizeof *symbols);
    boxes(dc, L"Segoe UI Emoji", symbols, sizeof symbols / sizeof *symbols);
    boxes(dc, L"Marlett", letters, sizeof letters / sizeof *letters);
    if (!RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts", 0, KEY_READ, &key)) {
        for (i = 0;; i++) {
            char value[256], data[256];
            DWORD n = 256, m = 256;
            if (RegEnumValueA(key, i, value, &n, 0, 0, (BYTE *)data, &m)) break;
            if (strstr(value, "Segoe") || strstr(value, "ings") || strstr(value, "Marlett") || strstr(value, "Holo") || strstr(value, "Symbol"))
                printf("icons_file_%s\t%s\n", value, data);
        }
    }
    hr = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory3, (IUnknown **)&factory);
    if (FAILED(hr)) return printf("icons_factory\thr=%08lx\n", hr), 0;
    IDWriteFactory_GetSystemFontCollection((IDWriteFactory *)factory, &all, FALSE);
    for (i = 0; i < sizeof names / sizeof *names; i++) {
        IDWriteFontFamily *family;
        IDWriteFont *font;
        IDWriteFontFace *face;
        IDWriteFontFace2 *two = 0;
        IDWriteFontFace4 *four = 0;
        DWRITE_FONT_METRICS m;
        UINT32 at = 0;
        BOOL exists = 0;
        char n[64];
        narrow(n, names[i]);
        IDWriteFontCollection_FindFamilyName(all, names[i], &at, &exists);
        printf("icons_write_%s\texists=%d", n, exists);
        if (exists) {
            IDWriteFontCollection_GetFontFamily(all, at, &family);
            IDWriteFontFamily_GetFirstMatchingFont(family, 400, 5, 0, &font);
            IDWriteFont_GetMetrics(font, &m);
            IDWriteFont_CreateFontFace(font, &face);
            IDWriteFontFace_QueryInterface(face, &IID_IDWriteFontFace2, (void **)&two);
            IDWriteFontFace_QueryInterface(face, &IID_IDWriteFontFace4, (void **)&four);
            printf(" fonts=%u symbol=%d color=%d em=%u a=%u d=%u gap=%d cap=%u x=%u", IDWriteFontFamily_GetFontCount(family), IDWriteFont_IsSymbolFont(font),
                   two ? IDWriteFontFace2_IsColorFont(two) : -1, m.designUnitsPerEm, m.ascent, m.descent, m.lineGap, m.capHeight, m.xHeight);
            if (four) printf(" formats=%x", IDWriteFontFace4_GetGlyphImageFormats(four));
        }
        printf("\n");
    }
    IDWriteFactory3_GetSystemFontFallback(factory, &fallback);
    for (i = 0; i < sizeof texts / sizeof *texts; i++) {
        static const WCHAR *const locales[] = {L"en-US", L"zh-CN"};
        int k;
        for (k = 0; k < 2; k++) {
            Source source = {{&source_table}, texts[i], (UINT32)lstrlenW(texts[i]), locales[k]};
            UINT32 at = 0, n, j;
            printf("icons_map_%s", k ? "zh" : "en");
            for (j = 0; j < source.length; j++) printf("_%04x", texts[i][j]);
            printf("\t");
            while (at < source.length) {
                IDWriteFont *font = 0;
                float scale = 0;
                char name[80] = "none";
                n = 0;
                hr = IDWriteFontFallback_MapCharacters(fallback, &source.iface, at, source.length - at, all, L"Segoe UI", 400, 0, 5, &n, &font, &scale);
                if (font) family_name(font, name);
                printf("%s%08lx/%u/%s/%g", at ? " " : "", hr, n, name, scale);
                if (!n) break;
                at += n;
            }
            printf("\n");
        }
    }
    falls(fallback, all, L"en-US", "Segoe_UI_Emoji", "emoji");
    falls(fallback, all, L"zh-CN", "Segoe_UI_Emoji", "emoji");
    falls(fallback, all, L"en-US", "Segoe_UI_Symbol", "symbol");
    falls(fallback, all, L"zh-CN", "Segoe_UI_Symbol", "symbol");
    falls(fallback, all, L"en-US", "none", "none");
    {
        /* 一个表情是哪几样图、换成一串彩色的是什么格式；「A表情」连着的 */
        static const WCHAR family[] = L"Segoe UI Emoji";
        static const UINT32 cps[] = {'A', 0x1f600};
        IDWriteFontFamily *emoji;
        IDWriteFont *font;
        IDWriteFontFace *face;
        IDWriteFontFace4 *four = 0;
        IDWriteFactory4 *factory4 = 0;
        DWRITE_GLYPH_RUN run;
        UINT16 glyphs[2];
        UINT32 at = 0;
        BOOL exists = 0;
        IDWriteFontCollection_FindFamilyName(all, family, &at, &exists);
        IDWriteFontCollection_GetFontFamily(all, exists ? at : 0, &emoji);
        IDWriteFontFamily_GetFirstMatchingFont(emoji, 400, 5, 0, &font);
        IDWriteFont_CreateFontFace(font, &face);
        IDWriteFontFace_GetGlyphIndices(face, cps, 2, glyphs);
        IDWriteFontFace_QueryInterface(face, &IID_IDWriteFontFace4, (void **)&four);
        IDWriteFactory3_QueryInterface(factory, &IID_IDWriteFactory4, (void **)&factory4);
        for (i = 0; i < 2 && four; i++) {
            DWRITE_GLYPH_IMAGE_FORMATS f = 0x55, g = 0x55;
            IDWriteFontFace4_GetGlyphImageFormats_(four, glyphs[i], 0, ~0u, &f);
            IDWriteFontFace4_GetGlyphImageFormats_(four, glyphs[i], 20, 20, &g);
            printf("info_icons_emoji_formats_%u\t%x %x\n", i, f, g);
        }
        memset(&run, 0, sizeof run);
        run.fontFace = face, run.fontEmSize = 20, run.glyphCount = 2, run.glyphIndices = glyphs;
        for (i = 0; i < 3 && factory4; i++) {
            static const DWRITE_GLYPH_IMAGE_FORMATS formats[] = {0x7, 0x17, 0x13};
            IDWriteColorGlyphRunEnumerator1 *each = 0;
            D2D1_POINT_2F origin = {0, 0};
            BOOL more = 0;
            int n = 0;
            hr = IDWriteFactory4_TranslateColorGlyphRun(factory4, origin, &run, 0, formats[i], DWRITE_MEASURING_MODE_NATURAL, 0, 0, &each);
            printf("info_icons_emoji_run_%x\thr=%08lx", formats[i], hr);
            while (SUCCEEDED(hr) && SUCCEEDED(IDWriteColorGlyphRunEnumerator1_MoveNext(each, &more)) && more && n++ < 5) {
                const DWRITE_COLOR_GLYPH_RUN1 *one = 0;
                IDWriteColorGlyphRunEnumerator1_GetCurrentRun(each, &one);
                printf(" | format=%x glyphs=%u at=%g", one->glyphImageFormat, one->glyphRun.glyphCount, one->baselineOriginX);
            }
            printf("\n");
        }
    }
    return 0;
}
