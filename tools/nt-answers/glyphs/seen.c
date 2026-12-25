// SPDX-License-Identifier: LGPL-2.1-or-later
// 表情和图标看不看得见：几个常用的码点在「Segoe MDL2 Assets」「Segoe Fluent Icons」里有没有字形、墨框和真 Windows 的差得远不远、
// 窗口按钮照 10 像素画出来是哪几个点；表情在 GDI 里有没有墨、是不是只有一个颜色，在 DirectWrite 里是不是真有颜色。
// 库：-ldwrite -lgdi32 -luser32 -lole32 -lwindowscodecs -luuid
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <dwrite_3.h>
#include <wincodec.h>
#include <stdio.h>
#include <stdlib.h>

enum { SIZE_ = 64 };
static DWORD *bits;
static HDC dc;

// 码点、真 Windows Server 2025 的墨框（families.answer，千分之一 em）：左、上、宽、高；头四个是 MDL2 的，后四个是 Fluent 的
static const struct { WCHAR c; short mdl2[4], fluent[4]; } icons[] =
{
    {0xe921, {0, 600, 1000, 100}, {0, 600, 1000, 100}},
    {0xe922, {0, 1000, 1000, 1000}, {0, 1000, 1000, 1000}},
    {0xe923, {0, 1000, 1000, 1000}, {0, 1000, 1000, 1000}},
    {0xe8bb, {0, 1000, 1000, 1000}, {0, 1000, 1000, 1000}},
    {0xef2d, {0, 600, 1000, 200}, {0, 600, 1000, 200}},
    {0xe700, {0, 750, 1000, 565}, {0, 875, 1000, 688}},
    {0xe70d, {9, 772, 982, 535}, {125, 688, 750, 407}},
    {0xe70e, {1, 794, 998, 543}, {125, 719, 750, 407}},
    {0xe76b, {206, 999, 543, 998}, {281, 875, 407, 750}},
    {0xe76c, {251, 999, 543, 998}, {312, 875, 407, 750}},
    {0xe710, {0, 1000, 1000, 1000}, {62, 938, 813, 813}},
    {0xe711, {119, 881, 762, 762}, {125, 875, 688, 688}},
    {0xe712, {62, 563, 876, 126}, {109, 578, 782, 156}},
    {0xe713, {3, 997, 994, 994}, {27, 1000, 946, 1000}},
    {0xe721, {0, 1000, 1000, 1000}, {62, 938, 876, 876}},
    {0xe72a, {0, 959, 997, 918}, {0, 1000, 1000, 938}},
    {0xe72b, {3, 959, 997, 918}, {0, 1000, 1000, 938}},
    {0xe73e, {103, 772, 794, 566}, {125, 750, 750, 531}},
    {0xe8fb, {9, 866, 982, 723}, {0, 875, 1000, 688}},
    {0xe739, {0, 1000, 1000, 1000}, {0, 1000, 1000, 1000}},
    {0xe768, {250, 938, 625, 876}, {125, 940, 809, 880}},
    {0xe80f, {41, 919, 918, 857}, {62, 999, 876, 937}},
    {0xeddc, {0, 750, 1000, 500}, {0, 875, 1000, 750}},
    {0xedd6, {250, 1000, 500, 1000}, {125, 1000, 750, 1000}},
};

static void clear(void)
{
    memset(bits, 0xff, SIZE_ * SIZE_ * 4);
}

static HFONT use(const WCHAR *face, int height, DWORD quality)
{
    HFONT font = CreateFontW(height, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, quality, 0, face);
    SelectObject(dc, font);
    return font;
}

static void look_at_icons(const WCHAR *face, const char *name, BOOL fluent)
{
    static const MAT2 same = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};
    HFONT font = use(face, -1000, DEFAULT_QUALITY);
    unsigned int i, k;

    for (i = 0; i < ARRAYSIZE(icons); ++i)
    {
        const short *want = fluent ? icons[i].fluent : icons[i].mdl2;
        GLYPHMETRICS got = {0};
        WORD glyph = 0xffff;
        int have[4], near_ = 1;

        GetGlyphIndicesW(dc, &icons[i].c, 1, &glyph, GGI_MARK_NONEXISTING_GLYPHS);
        GetGlyphOutlineW(dc, icons[i].c, GGO_METRICS, &got, 0, NULL, &same);
        have[0] = got.gmptGlyphOrigin.x; have[1] = got.gmptGlyphOrigin.y;
        have[2] = got.gmBlackBoxX; have[3] = got.gmBlackBoxY;
        for (k = 0; k < 4; ++k) near_ = near_ && abs(have[k] - want[k]) <= 350;
        printf("seen_icon_%s_%04x\there=%d wide=%d near=%d\n", name, icons[i].c, glyph != 0xffff, got.gmCellIncX, near_);
        printf("info_icon_%s_%04x\t%d,%d,%d,%d\n", name, icons[i].c, have[0], have[1], have[2], have[3]);
    }
    DeleteObject(SelectObject(dc, GetStockObject(SYSTEM_FONT)));
    // 火狐、VS Code 都照 10 像素画这几个按钮：每行多少个点有墨
    font = use(face, -10, ANTIALIASED_QUALITY);
    for (i = 0; i < 4; ++i)
    {
        int x, y;
        clear();
        TextOutW(dc, 10, 10, &icons[i].c, 1);
        GdiFlush();
        printf("seen_button_%s_%04x\t", name, icons[i].c);
        for (y = 10; y < 20; ++y)
        {
            int solid = 0;
            // 叉是斜的，没有实的点，数有墨的行
            for (x = 10; x < 20; ++x) solid += (bits[y * SIZE_ + x] & 0xff) < (i == 3 ? 0xe0 : 0x60);
            printf("%d ", i == 3 ? solid > 0 : solid);
        }
        printf("\n");
    }
    DeleteObject(SelectObject(dc, GetStockObject(SYSTEM_FONT)));
    (void)font;
}

static const WCHAR *const emoji[] = {L"\xd83d\xde00", L"\xd83d\xde80", L"\x2764", L"\xd83c\xdf55", L"\xd83e\xdd8a", L"\xd83c\xddef", L"\x2705",
    L"\xd83d\xdc4d", L"\xd83d\xdca1", L"\x2699", L"\x260e", L"\xd83e\xee00"};

static int far_from_gray(int r, int g, int b)
{
    return max(max(r, g), b) - min(min(r, g), b) > 40;
}

static void look_at_gdi_emoji(void)
{
    unsigned int i;

    use(L"Segoe UI Emoji", -40, ANTIALIASED_QUALITY);
    SetTextColor(dc, RGB(0, 0, 0));
    for (i = 0; i < ARRAYSIZE(emoji) - 1; ++i)
    {
        int x, y, ink = 0, colors = 0, pale = 0;
        clear();
        TextOutW(dc, 2, 4, emoji[i], lstrlenW(emoji[i]));
        GdiFlush();
        for (y = 0; y < SIZE_; ++y) for (x = 0; x < SIZE_; ++x)
        {
            DWORD p = bits[y * SIZE_ + x] & 0xffffff;
            if (p == 0xffffff) continue;
            ++ink;
            pale += (p & 0xff) > 0x60;
            colors += (p >> 16) != (p & 0xff) || (p >> 8 & 0xff) != (p & 0xff);
        }
        // 有墨、只有灰的、不是黑乎乎一整块
        printf("seen_gdi_%u\tink=%d colors=%d blob=%d\n", i, ink > 100, colors, pale * 8 < ink);
        printf("info_gdi_%u\tink=%d pale=%d\n", i, ink, pale);
    }
    DeleteObject(SelectObject(dc, GetStockObject(SYSTEM_FONT)));
}

struct source { IDWriteTextAnalysisSource iface; const WCHAR *text; };

static HRESULT WINAPI source_qi(IDWriteTextAnalysisSource *iface, REFIID riid, void **out)
{
    if (IsEqualIID(riid, &IID_IUnknown) || IsEqualIID(riid, &IID_IDWriteTextAnalysisSource)) { *out = iface; return S_OK; }
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI source_ref(IDWriteTextAnalysisSource *iface) { return 1; }
static HRESULT WINAPI source_at(IDWriteTextAnalysisSource *iface, UINT32 at, const WCHAR **text, UINT32 *length)
{
    struct source *source = (struct source *)iface;
    UINT32 all = lstrlenW(source->text);
    *text = at < all ? source->text + at : NULL;
    *length = at < all ? all - at : 0;
    return S_OK;
}
static HRESULT WINAPI source_before(IDWriteTextAnalysisSource *iface, UINT32 at, const WCHAR **text, UINT32 *length)
{
    struct source *source = (struct source *)iface;
    *text = at ? source->text : NULL;
    *length = at;
    return S_OK;
}
static DWRITE_READING_DIRECTION WINAPI source_direction(IDWriteTextAnalysisSource *iface) { return DWRITE_READING_DIRECTION_LEFT_TO_RIGHT; }
static HRESULT WINAPI source_locale(IDWriteTextAnalysisSource *iface, UINT32 at, UINT32 *length, const WCHAR **name)
{
    struct source *source = (struct source *)iface;
    *length = lstrlenW(source->text) - at;
    *name = L"en-US";
    return S_OK;
}
static HRESULT WINAPI source_numbers(IDWriteTextAnalysisSource *iface, UINT32 at, UINT32 *length, IDWriteNumberSubstitution **numbers)
{
    struct source *source = (struct source *)iface;
    *length = lstrlenW(source->text) - at;
    *numbers = NULL;
    return S_OK;
}
static const IDWriteTextAnalysisSourceVtbl source_vtbl = {source_qi, source_ref, source_ref, source_at, source_before,
    source_direction, source_locale, source_numbers};

// 一张 PNG 里有没有不是灰的点
static int colorful(IWICImagingFactory *wic, const DWRITE_GLYPH_IMAGE_DATA *data)
{
    IWICStream *stream = NULL;
    IWICBitmapDecoder *decoder = NULL;
    IWICBitmapFrameDecode *frame = NULL;
    IWICBitmapSource *source = NULL;
    UINT w = 0, h = 0, i, n = 0;
    BYTE *p;

    if (!wic || FAILED(IWICImagingFactory_CreateStream(wic, &stream))) return 0;
    IWICStream_InitializeFromMemory(stream, (BYTE *)data->imageData, data->imageDataSize);
    if (FAILED(IWICImagingFactory_CreateDecoderFromStream(wic, (IStream *)stream, NULL, WICDecodeMetadataCacheOnDemand, &decoder))
            || FAILED(IWICBitmapDecoder_GetFrame(decoder, 0, &frame))
            || FAILED(WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, (IWICBitmapSource *)frame, &source)))
        return 0;
    IWICBitmapSource_GetSize(source, &w, &h);
    if (w != data->pixelSize.width || h != data->pixelSize.height) return 0;
    p = malloc(w * h * 4);
    IWICBitmapSource_CopyPixels(source, NULL, w * 4, w * h * 4, p);
    for (i = 0; i < w * h; ++i) n += far_from_gray(p[i * 4 + 2], p[i * 4 + 1], p[i * 4]);
    free(p);
    return n > w * h / 50;
}

static void look_at_dwrite_emoji(void)
{
    struct source source = {{&source_vtbl}};
    IDWriteFontCollection *fonts = NULL;
    IDWriteFontFallback *fallback = NULL;
    IDWriteFactory4 *factory = NULL;
    IWICImagingFactory *wic = NULL;
    // 轮廓、一层一层的颜色、PNG。连 DWRITE_GLYPH_IMAGE_FORMATS_COLR_PAINT_TREE（0x100）一起给，真 Windows 的表情字体答 E_INVALIDARG
    static const DWRITE_GLYPH_IMAGE_FORMATS formats = DWRITE_GLYPH_IMAGE_FORMATS_TRUETYPE | DWRITE_GLYPH_IMAGE_FORMATS_CFF
            | DWRITE_GLYPH_IMAGE_FORMATS_COLR | DWRITE_GLYPH_IMAGE_FORMATS_PNG;
    unsigned int i;

    CoInitialize(NULL);
    CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&wic);
    if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWriteFactory4, (IUnknown **)&factory))) return;
    IDWriteFactory4_GetSystemFontFallback(factory, &fallback);
    IDWriteFactory_GetSystemFontCollection((IDWriteFactory *)factory, &fonts, FALSE);
    for (i = 0; i < ARRAYSIZE(emoji) - 1; ++i)
    {
        IDWriteColorGlyphRunEnumerator1 *runs = NULL;
        IDWriteFont *font = NULL;
        IDWriteFontFace *face = NULL;
        IDWriteFontFace4 *face4 = NULL;
        DWRITE_GLYPH_RUN run = {0};
        D2D1_POINT_2F at = {0, 0};
        UINT32 length = 0, code;
        UINT16 glyph = 0;
        float scale = 0, advance = 32;
        HRESULT hr = E_FAIL;
        int color = 0;
        BOOL more = FALSE;

        source.text = emoji[i];
        code = lstrlenW(emoji[i]) == 2 ? 0x10000 + ((emoji[i][0] - 0xd800) << 10) + (emoji[i][1] - 0xdc00) : emoji[i][0];
        IDWriteFontFallback_MapCharacters(fallback, &source.iface, 0, lstrlenW(emoji[i]), fonts, L"Segoe UI", 400, 0, 5, &length, &font, &scale);
        if (font)
        {
            IDWriteFont_CreateFontFace(font, &face);
            IDWriteFontFace_GetGlyphIndices(face, &code, 1, &glyph);
            IDWriteFontFace_QueryInterface(face, &IID_IDWriteFontFace4, (void **)&face4);
            run.fontFace = face; run.fontEmSize = 32; run.glyphCount = 1; run.glyphIndices = &glyph;
            run.glyphAdvances = &advance;
            hr = IDWriteFactory4_TranslateColorGlyphRun(factory, at, &run, NULL, formats, DWRITE_MEASURING_MODE_NATURAL, NULL, 0, &runs);
        }
        while (runs && SUCCEEDED(IDWriteColorGlyphRunEnumerator1_MoveNext(runs, &more)) && more)
        {
            const DWRITE_COLOR_GLYPH_RUN1 *one = NULL;
            if (FAILED(IDWriteColorGlyphRunEnumerator1_GetCurrentRun(runs, &one)) || !one) break;
            if (one->glyphImageFormat & DWRITE_GLYPH_IMAGE_FORMATS_PNG)
            {
                DWRITE_GLYPH_IMAGE_DATA data;
                void *context = NULL;
                if (SUCCEEDED(IDWriteFontFace4_GetGlyphImageData(face4, glyph, 32, DWRITE_GLYPH_IMAGE_FORMATS_PNG, &data, &context)) && data.imageData)
                {
                    color |= colorful(wic, &data);
                    IDWriteFontFace4_ReleaseGlyphImageData(face4, context);
                }
            }
            else
                color |= far_from_gray(one->runColor.r * 255, one->runColor.g * 255, one->runColor.b * 255);
        }
        printf("seen_dwrite_%u\thr=%08lx glyph=%d length=%u color=%d\n", i, hr, glyph != 0, length, color);
    }
}

int main(void)
{
    BITMAPINFO info = {{sizeof(BITMAPINFOHEADER), SIZE_, -SIZE_, 1, 32}};

    setvbuf(stdout, NULL, _IONBF, 0);
    dc = CreateCompatibleDC(NULL);
    SelectObject(dc, CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&bits, NULL, 0));
    SetBkMode(dc, TRANSPARENT);
    look_at_icons(L"Segoe MDL2 Assets", "mdl2", FALSE);
    look_at_icons(L"Segoe Fluent Icons", "fluent", TRUE);
    look_at_gdi_emoji();
    look_at_dwrite_emoji();
    return 0;
}
