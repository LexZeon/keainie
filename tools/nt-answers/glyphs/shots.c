// SPDX-License-Identifier: LGPL-2.1-or-later
// 自己写的 GDI 和 DirectWrite 小程序：同样的表情、图标、符号，两条路各画一遍，存成 shots.bmp。给人看的，不进比对。
// 库：-ldwrite -lgdi32 -luser32 -lole32 -lwindowscodecs -luuid
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <initguid.h>
#include <dwrite_3.h>
#include <wincodec.h>
#include <stdio.h>
#include <math.h>

enum { WIDE = 900, HIGH = 760 };
static DWORD *bits;
static IDWriteFactory4 *factory;
static IWICImagingFactory *wic;

static void blend(int x, int y, unsigned a, unsigned r, unsigned g, unsigned b) // 预乘过的
{
    DWORD *p, o;
    if (x < 0 || y < 0 || x >= WIDE || y >= HIGH) return;
    p = bits + y * WIDE + x;
    o = *p;
#define MIX(c, s) min(255u, (c) + ((o >> (s) & 0xff) * (255 - a) + 127) / 255)
    *p = MIX(r, 16) << 16 | MIX(g, 8) << 8 | MIX(b, 0);
}

static void picture(IDWriteFontFace4 *face, UINT16 glyph, float em, float x, float y)
{
    DWRITE_GLYPH_IMAGE_DATA data;
    void *context = NULL;
    IWICStream *stream;
    IWICBitmapDecoder *decoder;
    IWICBitmapFrameDecode *frame;
    IWICBitmapSource *source;
    BYTE *pixels;
    float k;
    int w, h, i, j, x0, y0, x1, y1;

    if (FAILED(IDWriteFontFace4_GetGlyphImageData(face, glyph, (UINT32)em, DWRITE_GLYPH_IMAGE_FORMATS_PNG, &data, &context)) || !data.imageData) return;
    w = data.pixelSize.width; h = data.pixelSize.height; k = em / data.pixelsPerEm;
    IWICImagingFactory_CreateStream(wic, &stream);
    IWICStream_InitializeFromMemory(stream, (BYTE *)data.imageData, data.imageDataSize);
    if (SUCCEEDED(IWICImagingFactory_CreateDecoderFromStream(wic, (IStream *)stream, NULL, WICDecodeMetadataCacheOnDemand, &decoder)))
    {
        IWICBitmapDecoder_GetFrame(decoder, 0, &frame);
        WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, (IWICBitmapSource *)frame, &source);
        pixels = malloc(w * h * 4);
        IWICBitmapSource_CopyPixels(source, NULL, w * 4, w * h * 4, pixels);
        x -= data.horizontalLeftOrigin.x * k; y -= data.horizontalLeftOrigin.y * k;
        x0 = (int)floorf(x); y0 = (int)floorf(y); x1 = (int)ceilf(x + w * k); y1 = (int)ceilf(y + h * k);
        for (j = y0; j < y1; ++j) for (i = x0; i < x1; ++i)
        {
            // 每个点里取 4×4 个样
            unsigned s[4] = {0}; int u, v, c;
            for (v = 0; v < 4; ++v) for (u = 0; u < 4; ++u)
            {
                int px = (int)((i + (u + .5f) / 4 - x) / k), py = (int)((j + (v + .5f) / 4 - y) / k);
                if (px < 0 || py < 0 || px >= w || py >= h) continue;
                for (c = 0; c < 4; ++c) s[c] += pixels[(py * w + px) * 4 + c];
            }
            blend(i, j, s[3] / 16, s[2] / 16, s[1] / 16, s[0] / 16);
        }
        free(pixels);
    }
    IDWriteFontFace4_ReleaseGlyphImageData(face, context);
}

static void plain(const DWRITE_GLYPH_RUN *run, float x, float y, unsigned r, unsigned g, unsigned b)
{
    IDWriteGlyphRunAnalysis *analysis;
    RECT box;
    BYTE *cover;
    int i, j;

    if (FAILED(IDWriteFactory_CreateGlyphRunAnalysis((IDWriteFactory *)factory, run, 1.0f, NULL, DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
            DWRITE_MEASURING_MODE_NATURAL, x, y, &analysis))) return;
    IDWriteGlyphRunAnalysis_GetAlphaTextureBounds(analysis, DWRITE_TEXTURE_CLEARTYPE_3x1, &box);
    if (box.right > box.left)
    {
        int w = box.right - box.left, h = box.bottom - box.top;
        cover = malloc(w * h * 3);
        IDWriteGlyphRunAnalysis_CreateAlphaTexture(analysis, DWRITE_TEXTURE_CLEARTYPE_3x1, &box, cover, w * h * 3);
        for (j = 0; j < h; ++j) for (i = 0; i < w; ++i)
        {
            unsigned a = (cover[(j * w + i) * 3] + cover[(j * w + i) * 3 + 1] + cover[(j * w + i) * 3 + 2]) / 3;
            blend(box.left + i, box.top + j, a, r * a / 255, g * a / 255, b * a / 255);
        }
        free(cover);
    }
    IDWriteGlyphRunAnalysis_Release(analysis);
}

static HRESULT WINAPI draw(IDWriteTextRenderer *iface, void *c, FLOAT x, FLOAT y, DWRITE_MEASURING_MODE mode, const DWRITE_GLYPH_RUN *run,
        const DWRITE_GLYPH_RUN_DESCRIPTION *d, IUnknown *e)
{
    IDWriteColorGlyphRunEnumerator1 *runs;
    D2D1_POINT_2F at = {x, y};
    BOOL more;

    if (FAILED(IDWriteFactory4_TranslateColorGlyphRun(factory, at, run, d, 0x1ff, mode, NULL, 0, &runs)))
    {
        plain(run, x, y, 0, 0, 0);
        return S_OK;
    }
    while (SUCCEEDED(IDWriteColorGlyphRunEnumerator1_MoveNext(runs, &more)) && more)
    {
        const DWRITE_COLOR_GLYPH_RUN1 *one;
        IDWriteFontFace4 *face;
        float dx = 0;
        UINT32 i;

        IDWriteColorGlyphRunEnumerator1_GetCurrentRun(runs, &one);
        if (one->glyphImageFormat != DWRITE_GLYPH_IMAGE_FORMATS_PNG)
        {
            plain(&one->glyphRun, one->baselineOriginX, one->baselineOriginY, one->runColor.r * 255, one->runColor.g * 255, one->runColor.b * 255);
            continue;
        }
        IDWriteFontFace_QueryInterface(one->glyphRun.fontFace, &IID_IDWriteFontFace4, (void **)&face);
        for (i = 0; i < one->glyphRun.glyphCount; ++i)
        {
            picture(face, one->glyphRun.glyphIndices[i], one->glyphRun.fontEmSize, one->baselineOriginX + dx, one->baselineOriginY);
            dx += one->glyphRun.glyphAdvances[i];
        }
        IDWriteFontFace4_Release(face);
    }
    IDWriteColorGlyphRunEnumerator1_Release(runs);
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

static const struct { const WCHAR *face, *text; } rows[] =
{
    {L"Segoe UI", L"UI 表情 \xd83d\xde00\xd83d\xde02\xd83d\xde80\xd83c\xdf89\xd83d\xdc4d\xd83c\xdffd \x2764\xfe0f \x2b50 \x2705 \x26a0\xfe0f \xd83c\xddef\xd83c\xddf5 \xd83d\xdc69\x200d\xd83d\xdcbb 1\xfe0f\x20e3"},
    {L"Segoe UI Emoji", L"Emoji \xd83d\xde00\xd83d\xde02\xd83d\xde80\xd83c\xdf89 \x2764 \x2b50 \x2705 \x26a0"},
    {L"Segoe UI", L"\x2713 \x2717 \x25b6 \x2605 \x2606 \x2318 \x23ce \x25cf \x25cb \x2190\x2191\x2192\x2193 \x221e \x2260 \xd835\xdd38 \x2654\x265e \x2776"},
    {L"Segoe MDL2 Assets", L"\xe921\xe922\xe923\xe8bb \xe700\xe70d\xe70e\xe76b\xe76c\xe72a\xe72b \xe710\xe711\xe738\xe73e\xe712\xe713\xe721\xe72c\xe74d\xe74e"},
    {L"Segoe Fluent Icons", L"\xe80f\xe715\xe787\xe77b\xe8b7\xe8a5\xe749\xe8c8\xe77f\xe8c6\xe7a7\xe7a6\xe768\xe769\xe767\xe74f\xe946\xe7ba\xe783\xe72e"},
    {L"Segoe UI Symbol", L"Symbol \x2713 \x2605 \xe10a\xe10b\xe115\xe11a\xe100\xe101 \x263a"},
    {L"Marlett", L"0123 rstuv a b c d"},
    {L"Webdings", L"0123 abcde 456"},
    {L"Wingdings", L"JKL \xf0fc\xf0fb\xf0fe \xf0e0"},
};

int main(void)
{
    BITMAPINFO info = {{sizeof(BITMAPINFOHEADER), WIDE, -HIGH, 1, 32}};
    BITMAPFILEHEADER head = {0x4d42, 54 + WIDE * HIGH * 4, 0, 0, 54};
    HDC dc = CreateCompatibleDC(NULL);
    FILE *f;
    int i, y = 6;

    CoInitialize(NULL);
    SelectObject(dc, CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&bits, NULL, 0));
    memset(bits, 0xff, WIDE * HIGH * 4);
    SetBkMode(dc, TRANSPARENT);
    for (i = 0; i < ARRAYSIZE(rows); ++i, y += 40)
    {
        SelectObject(dc, CreateFontW(-26, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, ANTIALIASED_QUALITY, 0, rows[i].face));
        TextOutW(dc, 6, y, rows[i].text, lstrlenW(rows[i].text));
    }
    GdiFlush();
    y += 10;
    for (i = 0; i < WIDE; ++i) bits[y * WIDE + i] = 0;
    y += 10;
    CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&wic);
    if (SUCCEEDED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWriteFactory4, (IUnknown **)&factory)))
        for (i = 0; i < ARRAYSIZE(rows); ++i, y += 40)
        {
            IDWriteTextFormat *format;
            IDWriteTextLayout *layout;
            IDWriteFactory4_CreateTextFormat(factory, rows[i].face, NULL, 400, 0, 5, 26, L"zh-CN", &format);
            IDWriteFactory4_CreateTextLayout(factory, rows[i].text, lstrlenW(rows[i].text), format, WIDE, 40, &layout);
            IDWriteTextLayout_Draw(layout, NULL, &renderer, 6, y);
        }
    f = fopen("shots.bmp", "wb");
    fwrite(&head, 14, 1, f);
    fwrite(&info.bmiHeader, 40, 1, f);
    fwrite(bits, WIDE * HIGH * 4, 1, f);
    fclose(f);
    return 0;
}
