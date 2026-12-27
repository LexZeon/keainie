/*
 * SPDX-License-Identifier: MIT
 * Direct2D 带样式的线画出来什么样：虚线、线头、线角、偏移、线宽不跟着变换变的几种，画在直线、方框、椭圆、圆角框、折线上。
 * 每种一行：96×48 的画布按 8×8 一格取平均的透明度（格:值，十六进制重复四遍，d2dgrad.py 能直接比）。
 * x86_64-w64-mingw32-gcc -O2 -static d2ddash.c -o d2ddash.exe -ld2d1 -ldxguid -luuid -lole32 -lwindowscodecs
 */
#define COBJMACROS
#include <stdio.h>
#include <windows.h>
#include <initguid.h>
#include <d2d1_1.h>
#include <wincodec.h>

enum { W = 96, H = 48 };
static ID2D1RenderTarget *t;
static ID2D1Factory *f;
static IWICBitmap *bitmap;
static ID2D1SolidColorBrush *b;
static ID2D1PathGeometry *path[2];

static void shape(int which, float width, ID2D1StrokeStyle *s)
{
    D2D1_POINT_2F p = {6.5f, 9.25f}, q = {88.25f, 37.5f};
    D2D1_RECT_F r = {10.5f, 8.25f, 84, 38.5f};
    D2D1_ELLIPSE e = {{48, 24}, 36.5f, 16.25f};
    D2D1_ROUNDED_RECT o = {r, 14, 9};
    if (which == 0) ID2D1RenderTarget_DrawLine(t, p, q, (ID2D1Brush *)b, width, s);
    if (which == 1) ID2D1RenderTarget_DrawRectangle(t, &r, (ID2D1Brush *)b, width, s);
    if (which == 2) ID2D1RenderTarget_DrawEllipse(t, &e, (ID2D1Brush *)b, width, s);
    if (which == 3) ID2D1RenderTarget_DrawRoundedRectangle(t, &o, (ID2D1Brush *)b, width, s);
    if (which >= 4) ID2D1RenderTarget_DrawGeometry(t, (ID2D1Geometry *)path[which - 4], (ID2D1Brush *)b, width, s);
}

static void one(const char *what, int which, float width, ID2D1StrokeStyle *s, const D2D1_MATRIX_3X2_F *m)
{
    static const D2D1_MATRIX_3X2_F same = {{{1, 0, 0, 1, 0, 0}}};
    static const char *const names[] = {"线", "框", "椭圆", "圆角", "折线", "三角"};
    static DWORD px[W * H];
    D2D1_COLOR_F none = {0, 0, 0, 0};
    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_SetTransform(t, &same);
    ID2D1RenderTarget_Clear(t, &none);
    ID2D1RenderTarget_SetTransform(t, m ? m : &same);
    shape(which, width, s);
    HRESULT hr = ID2D1RenderTarget_EndDraw(t, NULL, NULL);
    IWICBitmap_CopyPixels(bitmap, NULL, W * 4, sizeof(px), (BYTE *)px);
    printf("%s/%s %08lx", what, names[which], hr);
    for (int y = 0; y < H; y += 8)
        for (int x = 0; x < W; x += 8)
        {
            unsigned sum = 0;
            for (int i = 0; i < 64; i++) sum += px[(y + i / 8) * W + x + i % 8] >> 24;
            sum = (sum + 32) / 64;
            printf(" %d:%02x%02x%02x%02x", y / 8 * 12 + x / 8, sum, sum, sum, sum);
        }
    puts("");
}

static void sketch(ID2D1PathGeometry **out, int end)
{
    ID2D1GeometrySink *s;
    D2D1_POINT_2F p[4] = {{8, 40}, {30, 8}, {52, 38}, {86, 12}};
    ID2D1Factory_CreatePathGeometry(f, out);
    ID2D1PathGeometry_Open(*out, &s);
    ID2D1GeometrySink_BeginFigure(s, p[0], D2D1_FIGURE_BEGIN_HOLLOW);
    ID2D1GeometrySink_AddLines(s, p + 1, end ? 2 : 3);
    ID2D1GeometrySink_EndFigure(s, end);
    ID2D1GeometrySink_Close(s);
    ID2D1GeometrySink_Release(s);
}

int main(void)
{
    static const D2D1_MATRIX_3X2_F big = {{{1.5f, 0, 0, 1.5f, -20, -10}}}, skew = {{{.5f, .2f, -.3f, 1.2f, 20, -4}}};
    static const float custom[] = {4, 1, 1, 2, 0, 2};
    IWICImagingFactory *w;
    D2D1_RENDER_TARGET_PROPERTIES how = {0, {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, 0, 0};
    D2D1_COLOR_F white = {1, 1, 1, 1};
    char name[80];
    SetConsoleOutputCP(CP_UTF8);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&w);
    IWICImagingFactory_CreateBitmap(w, W, H, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad, &bitmap);
    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &IID_ID2D1Factory1, NULL, (void **)&f);
    if (FAILED(ID2D1Factory_CreateWicBitmapRenderTarget(f, bitmap, &how, &t))) return puts("建不出目标"), 1;
    ID2D1RenderTarget_CreateSolidColorBrush(t, &white, NULL, &b);
    sketch(&path[0], 0); sketch(&path[1], 1);

    for (int which = 0; which < 6; which++)
    {
        one("没样式", which, 5, NULL, NULL);
        for (int i = 0; i < 24; i++)
        {
            D2D1_STROKE_STYLE_PROPERTIES p = {i & 3, (i + 1) & 3, (i + 2) & 3, i / 4 & 3, 3, 1 + i % 5, i % 3 * .75f};
            ID2D1StrokeStyle *s = NULL;
            HRESULT hr = ID2D1Factory_CreateStrokeStyle(f, &p, p.dashStyle == D2D1_DASH_STYLE_CUSTOM ? custom : NULL,
                                                        p.dashStyle == D2D1_DASH_STYLE_CUSTOM ? 6 : 0, &s);
            snprintf(name, sizeof(name), "头%d尾%d节%d角%d虚%d偏%.2f", p.startCap, p.endCap, p.dashCap, p.lineJoin, p.dashStyle, p.dashOffset);
            if (FAILED(hr)) { printf("%s %08lx\n", name, hr); continue; }
            one(name, which, i < 12 ? 5 : 2.5f, s, i % 6 == 4 ? &big : i % 6 == 5 ? &skew : NULL);
            ID2D1StrokeStyle_Release(s);
        }
        for (int kind = 0; kind < 3; kind++)
        {
            D2D1_STROKE_STYLE_PROPERTIES1 p = {0, 0, 0, 0, 10, D2D1_DASH_STYLE_DASH, 0, kind};
            ID2D1StrokeStyle1 *s = NULL;
            HRESULT hr = ((HRESULT (WINAPI *)(void *, const void *, const float *, UINT32, void **))(*(void ***)f)[18])(f, &p, NULL, 0, (void **)&s);
            snprintf(name, sizeof(name), "线宽%d", kind);
            if (FAILED(hr)) { printf("%s %08lx\n", name, hr); continue; }
            one(name, which, 3, (ID2D1StrokeStyle *)s, &big);
            one(name, which, 3, (ID2D1StrokeStyle *)s, &skew);
            ID2D1StrokeStyle_Release((ID2D1StrokeStyle *)s);
        }
    }
    puts("END");
    return 0;
}
