// SPDX-License-Identifier: LGPL-2.1-or-later
// 问不画彩色的程序看到的表情和符号：DirectWrite 的普通画法（自己的 IDWriteTextRenderer 里 IDWriteBitmapRenderTarget::DrawGlyphRun、
// CreateGlyphRunAnalysis），GDI 转过的字、GetGlyphOutlineW、GetCharABCWidthsW、BeginPath；整行字多宽；GetFontData 要整个文件。
// 真 Windows 的字形和别的系统的不会一样，所以只答「有没有」「和 Segoe UI 的差不差一成」。mono_* 比，info_* 给人看。
// 库：-ldwrite -lgdi32 -luser32 -lole32 -luuid
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <initguid.h>
#include <dwrite_1.h>
#include <stdio.h>

enum { WIDE = 160, HIGH = 160 };
static IDWriteFactory *factory;
static IDWriteBitmapRenderTarget *target;
static int analyzed;

// 画布上不是白的有几个点
static int inked(HDC dc)
{
    int x, y, n = 0;
    for (y = 0; y < HIGH; ++y)
        for (x = 0; x < WIDE; ++x) n += GetPixel(dc, x, y) != RGB(255, 255, 255);
    return n;
}
static void clear(HDC dc)
{
    RECT all = {0, 0, WIDE, HIGH};
    FillRect(dc, &all, GetStockObject(WHITE_BRUSH));
}

static HRESULT WINAPI draw(IDWriteTextRenderer *t, void *c, FLOAT x, FLOAT y, DWRITE_MEASURING_MODE mode, const DWRITE_GLYPH_RUN *run,
                           const DWRITE_GLYPH_RUN_DESCRIPTION *d, IUnknown *e)
{
    IDWriteRenderingParams *params;
    IDWriteGlyphRunAnalysis *analysis;
    RECT box = {0};
    int i;

    IDWriteFactory_CreateRenderingParams(factory, &params);
    IDWriteBitmapRenderTarget_DrawGlyphRun(target, x, y, mode, run, params, RGB(0, 0, 0), NULL);
    IDWriteRenderingParams_Release(params);
    if (FAILED(IDWriteFactory_CreateGlyphRunAnalysis(factory, run, 1, NULL, DWRITE_RENDERING_MODE_NATURAL, DWRITE_MEASURING_MODE_NATURAL, x, y, &analysis)))
        return S_OK;
    IDWriteGlyphRunAnalysis_GetAlphaTextureBounds(analysis, DWRITE_TEXTURE_CLEARTYPE_3x1, &box);
    if (box.right > box.left && box.bottom > box.top)
    {
        UINT32 size = (box.right - box.left) * (box.bottom - box.top) * 3;
        BYTE *cover = calloc(1, size);
        IDWriteGlyphRunAnalysis_CreateAlphaTexture(analysis, DWRITE_TEXTURE_CLEARTYPE_3x1, &box, cover, size);
        for (i = 0; i < (int)size; i += 3) analyzed += cover[i] || cover[i + 1] || cover[i + 2];
        free(cover);
    }
    IDWriteGlyphRunAnalysis_Release(analysis);
    return S_OK;
}
static HRESULT WINAPI qi(IDWriteTextRenderer *t, REFIID i, void **o)
{
    if (IsEqualIID(i, &IID_IUnknown) || IsEqualIID(i, &IID_IDWritePixelSnapping) || IsEqualIID(i, &IID_IDWriteTextRenderer)) { *o = t; return S_OK; }
    *o = NULL; return E_NOINTERFACE;
}
static ULONG WINAPI ref(IDWriteTextRenderer *t) { return 1; }
static HRESULT WINAPI snap(IDWriteTextRenderer *t, void *c, BOOL *off) { *off = FALSE; return S_OK; }
static HRESULT WINAPI matrix(IDWriteTextRenderer *t, void *c, DWRITE_MATRIX *m) { DWRITE_MATRIX one = {1, 0, 0, 1, 0, 0}; *m = one; return S_OK; }
static HRESULT WINAPI ppd(IDWriteTextRenderer *t, void *c, FLOAT *p) { *p = 1; return S_OK; }
static HRESULT WINAPI under(IDWriteTextRenderer *t, void *c, FLOAT x, FLOAT y, const DWRITE_UNDERLINE *u, IUnknown *e) { return S_OK; }
static HRESULT WINAPI strike(IDWriteTextRenderer *t, void *c, FLOAT x, FLOAT y, const DWRITE_STRIKETHROUGH *u, IUnknown *e) { return S_OK; }
static HRESULT WINAPI object(IDWriteTextRenderer *t, void *c, FLOAT x, FLOAT y, IDWriteInlineObject *o, BOOL s, BOOL r, IUnknown *e) { return S_OK; }
static const IDWriteTextRendererVtbl vtbl = {qi, ref, ref, snap, matrix, ppd, draw, under, strike, object};
static IDWriteTextRenderer renderer = {&vtbl};

static IDWriteTextLayout *laid(const WCHAR *face, const WCHAR *text)
{
    IDWriteTextFormat *format;
    IDWriteTextLayout *layout = NULL;
    IDWriteFactory_CreateTextFormat(factory, face, NULL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 32, L"en-US", &format);
    IDWriteFactory_CreateTextLayout(factory, text, lstrlenW(text), format, 2000, 200, &layout);
    IDWriteTextFormat_Release(format);
    return layout;
}

static float wide_dwrite(const WCHAR *face, const WCHAR *text)
{
    DWRITE_TEXT_METRICS m = {0};
    IDWriteTextLayout *layout = laid(face, text);
    IDWriteTextLayout_GetMetrics(layout, &m);
    IDWriteTextLayout_Release(layout);
    return m.widthIncludingTrailingWhitespace;
}

static HFONT font_of(const WCHAR *face, int lean)
{
    LOGFONTW lf = {0};
    lf.lfHeight = -32;
    lf.lfCharSet = DEFAULT_CHARSET;
    lf.lfQuality = ANTIALIASED_QUALITY;
    lf.lfEscapement = lf.lfOrientation = lean;
    lstrcpyW(lf.lfFaceName, face);
    return CreateFontIndirectW(&lf);
}

static int wide_gdi(HDC dc, const WCHAR *face, const WCHAR *text, BOOL indices)
{
    HFONT old = SelectObject(dc, font_of(face, 0));
    WORD glyphs[64];
    SIZE size = {0};
    if (indices)
    {
        GetGlyphIndicesW(dc, text, lstrlenW(text), glyphs, 0);
        GetTextExtentPointI(dc, glyphs, lstrlenW(text), &size);
    }
    else GetTextExtentPoint32W(dc, text, lstrlenW(text), &size);
    DeleteObject(SelectObject(dc, old));
    return size.cx;
}

static BOOL near_enough(double a, double b) { return a > b * 0.9 && a < b * 1.1; }

int main(void)
{
    static const WCHAR *const faces[] = {L"Segoe UI", L"Segoe UI Emoji", L"Arial"};
    static const WCHAR *const marks[] = {L"\x2714", L"\x2716", L"\x2764", L"\x2702", L"\x2708", L"\x2709", L"\x27a1", L"\x2600", L"\x260e",
        L"\x2611", L"\x2b50", L"\x26a0", L"\x2705", L"\x274c", L"\xd83d\xde00", L"\xd83d\xde80", L"\xd83d\xdc4d"};
    static const WCHAR *const lines[] = {L"Open the 12 files 345", L"12345", L"a b c d", L"     ", L"#*", L"abcdef"};
    IDWriteGdiInterop *interop;
    BITMAPINFO info = {{sizeof(BITMAPINFOHEADER), WIDE, -HIGH, 1, 32}};
    HBITMAP bitmap;
    DWORD *bits;
    HDC dc, drawn;
    int f, i, k;

    setvbuf(stdout, NULL, _IONBF, 0);
    if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWriteFactory, (IUnknown **)&factory))) return 1;
    IDWriteFactory_GetGdiInterop(factory, &interop);
    IDWriteGdiInterop_CreateBitmapRenderTarget(interop, NULL, WIDE, HIGH, &target);
    IDWriteBitmapRenderTarget_SetPixelsPerDip(target, 1);
    drawn = IDWriteBitmapRenderTarget_GetMemoryDC(target);

    for (f = 0; f < 2; ++f)
        for (i = 0; i < (int)(sizeof marks / sizeof *marks); ++i)
        {
            IDWriteTextLayout *layout = laid(faces[f], marks[i]);
            int ink;
            clear(drawn);
            analyzed = 0;
            IDWriteTextLayout_Draw(layout, NULL, &renderer, 40, 40);
            GdiFlush();
            ink = inked(drawn);
            printf("mono_dwrite_%d_%d\tdrawn=%d analyzed=%d\n", f, i, ink > 60, analyzed > 60);
            printf("info_mono_dwrite_%d_%d\t%d %d\n", f, i, ink, analyzed);
            IDWriteTextLayout_Release(layout);
        }

    dc = CreateCompatibleDC(NULL);
    bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    SelectObject(dc, bitmap);
    for (i = 0; i < (int)(sizeof lines / sizeof *lines); ++i)
    {
        double here = wide_gdi(dc, L"Segoe UI Emoji", lines[i], FALSE), there = wide_gdi(dc, L"Segoe UI", lines[i], FALSE);
        double index = wide_gdi(dc, L"Segoe UI Emoji", lines[i], TRUE);
        double layout = wide_dwrite(L"Segoe UI Emoji", lines[i]), other = wide_dwrite(L"Segoe UI", lines[i]);
        printf("mono_wide_%d\tgdi=%d indices=%d dwrite=%d\n", i, near_enough(here, there), near_enough(index, there), near_enough(layout, other));
        printf("info_mono_wide_%d\tgdi=%.0f,%.0f indices=%.0f dwrite=%.1f,%.1f\n", i, here, there, index, layout, other);
    }

    // DirectWrite：符号字体里没有的字不到别的字体里找，画它自己的「没有这个字」；看不见的字（FE0F、ZWJ）没有字形也不占地方
    for (i = 0; i < 6; ++i)
    {
        static const WCHAR *const odd[] = {L"1\xfe0f\x20e3", L"\x2764\xfe0f", L"\x2764", L"a\xfe0f\x200d" L"b", L"1 2 \x4e2d", L"5 \xd83d\xde00 7"};
        printf("mono_symbol_%d\twingdings=%.1f webdings=%.1f\n", i, wide_dwrite(L"Wingdings", odd[i]), wide_dwrite(L"Webdings", odd[i]));
    }
    for (i = 0; i < 4; ++i)
    {
        static const WCHAR *const hidden[] = {L"a\xfe0f\x200d" L"b", L"a\xfe00" L"b", L"a\x2060" L"b", L"\x200e" L"ab"};
        float seen = wide_dwrite(L"Segoe UI", hidden[i]), letters = wide_dwrite(L"Segoe UI", L"ab");
        printf("mono_hidden_%d\tsame=%d\n", i, near_enough(seen, letters));
        printf("info_mono_hidden_%d\t%.1f %.1f\n", i, seen, letters);
    }

    for (f = 0; f < 3; ++f)
        for (i = 0; i < (int)(sizeof marks / sizeof *marks); ++i)
        {
            int ink[3], points = 0;
            // Arial、Segoe UI 自己没有的字，真 Windows 平常画时到别的字体找，量轮廓的不找
            if (f && f != 1 && i != 2 && i != 14) continue;
            for (k = 0; k < 3; ++k)
            {
                HFONT old = SelectObject(dc, font_of(faces[f], k == 1 ? 900 : 0));
                clear(dc);
                if (k == 2)
                {
                    XFORM turn = {0, -1, 1, 0, 0, 0};
                    SetGraphicsMode(dc, GM_ADVANCED);
                    SetWorldTransform(dc, &turn);
                    TextOutW(dc, -100, 40, marks[i], lstrlenW(marks[i]));
                    ModifyWorldTransform(dc, NULL, MWT_IDENTITY);
                    SetGraphicsMode(dc, GM_COMPATIBLE);
                }
                else TextOutW(dc, 40, k ? 100 : 40, marks[i], lstrlenW(marks[i]));
                GdiFlush();
                ink[k] = inked(dc);
                DeleteObject(SelectObject(dc, old));
            }
            printf("mono_turned_%d_%d\tflat=%d leaning=%d world=%d\n", f, i, ink[0] > 60, ink[1] > 60, ink[2] > 60);
            printf("info_mono_turned_%d_%d\t%d %d %d\n", f, i, ink[0], ink[1], ink[2]);
            if (f == 1)
            {
                HFONT old = SelectObject(dc, font_of(faces[f], 0));
                BeginPath(dc);
                TextOutW(dc, 40, 40, marks[i], lstrlenW(marks[i]));
                EndPath(dc);
                points = GetPath(dc, NULL, NULL, 0);
                printf("mono_path_%d\t%d\n", i, points > 8);
                printf("info_mono_path_%d\t%d\n", i, points);
                if (i < 14)
                {
                    static const MAT2 same = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};
                    GLYPHMETRICS m = {0};
                    ABC abc = {0};
                    DWORD gray = GetGlyphOutlineW(dc, marks[i][0], GGO_GRAY8_BITMAP, &m, 0, NULL, &same);
                    DWORD native = GetGlyphOutlineW(dc, marks[i][0], GGO_NATIVE, &m, 0, NULL, &same);
                    GetCharABCWidthsW(dc, marks[i][0], marks[i][0], &abc);
                    printf("mono_outline_%d\tgray=%d native=%d box=%d abc=%d\n", i, gray != GDI_ERROR && gray > 100, native != GDI_ERROR && native > 40,
                           m.gmBlackBoxX > 12 && m.gmBlackBoxY > 12, abc.abcB > 12 && abc.abcB <= 48);
                    printf("info_mono_outline_%d\tgray=%lu native=%lu box=%u,%u abc=%d,%u,%d\n", i, gray, native, m.gmBlackBoxX, m.gmBlackBoxY, abc.abcA, abc.abcB, abc.abcC);
                }
                DeleteObject(SelectObject(dc, old));
            }
        }

    {
        HFONT old = SelectObject(dc, font_of(L"Segoe UI Emoji", 0));
        LARGE_INTEGER hz, from, to;
        BYTE start[12] = {0}, again[12] = {0};
        DWORD size, got, tail, past;
        size = GetFontData(dc, 0, 0, NULL, 0);
        QueryPerformanceFrequency(&hz);
        QueryPerformanceCounter(&from);
        for (i = 0; i < 20; ++i) GetFontData(dc, 0, 0, NULL, 0);
        QueryPerformanceCounter(&to);
        got = GetFontData(dc, 0, 0, start, 12);
        tail = GetFontData(dc, 0, size - 4, again, 12);
        past = GetFontData(dc, 0, size + 4, again, 12);
        printf("mono_file\tsized=%d got=%lu tail=%lu past=%lx quick=%d\n", size != GDI_ERROR && size > 1000000, got, tail, past,
               (to.QuadPart - from.QuadPart) * 1000 / hz.QuadPart < 100);
        printf("info_mono_file\t%lu %02x%02x%02x%02x %.3f ms\n", size, start[0], start[1], start[2], start[3],
               (to.QuadPart - from.QuadPart) * 1000.0 / hz.QuadPart / 20);
        DeleteObject(SelectObject(dc, old));
    }
    return 0;
}
