// SPDX-License-Identifier: LGPL-2.1-or-later
// 问 Direct2D 画夹着表情的一行字：带 D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT 时，表情后面的字还画不画、收尾答什么。
// 画在 WIC 的位图上。库：-ld2d1 -ldwrite -lole32 -lwindowscodecs -luuid
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <d2d1.h>
#include <dwrite.h>
#include <wincodec.h>
#include <stdio.h>

enum { WIDE = 240, HIGH = 48 };

int main(void) {
    ID2D1Factory *d2d = NULL;
    IDWriteFactory *dwrite = NULL;
    IWICImagingFactory *wic = NULL;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    HRESULT hr = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &IID_ID2D1Factory, NULL, (void **)&d2d);
    if (SUCCEEDED(hr)) hr = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, &IID_IDWriteFactory, (IUnknown **)&dwrite);
    if (SUCCEEDED(hr)) hr = CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&wic);
    printf("d2d_ready\t%08lx\n", hr);
    if (FAILED(hr)) return 0;
    static const WCHAR *const texts[] = {L"AAAA", L"AA\xD83D\xDE00" L"BB"};
    for (int color = 0; color < 2; color++)
        for (int t = 0; t < 2; t++) {
            IWICBitmap *bitmap = NULL;
            ID2D1RenderTarget *target = NULL;
            ID2D1SolidColorBrush *brush = NULL;
            IDWriteTextFormat *format = NULL;
            D2D1_RENDER_TARGET_PROPERTIES how = {D2D1_RENDER_TARGET_TYPE_DEFAULT, {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, 0, 0};
            D2D1_COLOR_F white = {1, 1, 1, 1}, black = {0, 0, 0, 1};
            D2D1_RECT_F all = {0, 0, WIDE, HIGH};
            hr = IWICImagingFactory_CreateBitmap(wic, WIDE, HIGH, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad, &bitmap);
            if (SUCCEEDED(hr)) hr = ID2D1Factory_CreateWicBitmapRenderTarget(d2d, bitmap, &how, &target);
            if (SUCCEEDED(hr)) hr = ID2D1RenderTarget_CreateSolidColorBrush(target, &black, NULL, &brush);
            if (SUCCEEDED(hr)) hr = IDWriteFactory_CreateTextFormat(dwrite, L"Arial", NULL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 32, L"en-US", &format);
            if (FAILED(hr)) {
                printf("d2d_line_%d_%d\t%08lx\n", color, t, hr);
                continue;
            }
            ID2D1RenderTarget_BeginDraw(target);
            ID2D1RenderTarget_Clear(target, &white);
            // 4 是 D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT
            ID2D1RenderTarget_DrawText(target, texts[t], lstrlenW(texts[t]), format, &all, (ID2D1Brush *)brush, (D2D1_DRAW_TEXT_OPTIONS)(color ? 4 : 0), DWRITE_MEASURING_MODE_NATURAL);
            hr = ID2D1RenderTarget_EndDraw(target, NULL, NULL);
            static BYTE px[WIDE * HIGH * 4];
            IWICBitmap_CopyPixels(bitmap, NULL, WIDE * 4, sizeof(px), px);
            int first = WIDE, last = -1, colors = 0;
            for (int i = 0; i < WIDE * HIGH; i++) {
                const BYTE *p = px + i * 4;
                if (p[0] > 200 && p[1] > 200 && p[2] > 200) continue;
                if (i % WIDE < first) first = i % WIDE;
                if (i % WIDE > last) last = i % WIDE;
                colors += abs(p[0] - p[2]) > 60;
            }
            // 四个 A 85 点宽；AA 43，后面还有 BB
            printf("d2d_line_%d_%d\t%08lx ink=%d beyond=%d colors=%d\n", color, t, hr, last >= first, last > 60, colors > 40);
            IDWriteTextFormat_Release(format);
            ID2D1SolidColorBrush_Release(brush);
            ID2D1RenderTarget_Release(target);
            IWICBitmap_Release(bitmap);
        }
    return 0;
}
