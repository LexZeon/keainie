/*
 * SPDX-License-Identifier: MIT
 * Direct2D 的渐变色带：两种建法各收什么、答什么，平铺方式和颜色空间画出来是什么颜色。
 * x86_64-w64-mingw32-gcc -O2 -static d2dgrad.c -o d2dgrad.exe -ld2d1 -ldxguid -luuid -lole32 -lwindowscodecs
 */
#define COBJMACROS
/* mingw 的 d2d1_1.h 只有 C++ 的声明，照公开的方法次序叫。 */
#define SLOT(o, n, ret, ...) ((ret (WINAPI *)(void *, ##__VA_ARGS__))(*(void ***)(o))[n])
#include <stdio.h>
#include <windows.h>
#include <initguid.h>
#include <d2d1_1.h>
#include <wincodec.h>

static ID2D1RenderTarget *t;
static IUnknown *c;
static IWICBitmap *bitmap;

static HRESULT modern(const D2D1_GRADIENT_STOP *s, UINT32 n, int pre, int post, int precision, int extend, int mode, IUnknown **out)
{
    return SLOT(c, 64, HRESULT, const D2D1_GRADIENT_STOP *, UINT32, int, int, int, int, int, IUnknown **)(c, s, n, pre, post, precision, extend, mode, out);
}

static void tell(const char *what, HRESULT hr, ID2D1GradientStopCollection *g)
{
    printf("%s %08lx", what, hr);
    if (SUCCEEDED(hr) && g)
    {
        IUnknown *o = NULL;
        HRESULT q = ID2D1GradientStopCollection_QueryInterface(g, &IID_ID2D1GradientStopCollection1, (void **)&o);
        printf(" 几个%u 平铺%d 伽马%d 新版%08lx", ID2D1GradientStopCollection_GetGradientStopCount(g),
               ID2D1GradientStopCollection_GetExtendMode(g), ID2D1GradientStopCollection_GetColorInterpolationGamma(g), q);
        if (o)
        {
            printf(" 前%d 后%d 精度%d 插值%d", SLOT(o, 9, int)(o),
                   SLOT(o, 10, int)(o), SLOT(o, 11, int)(o),
                   SLOT(o, 12, int)(o));
            IUnknown_Release((IUnknown *)o);
        }
    }
    puts("");
}

static void stops(const char *what, ID2D1GradientStopCollection *g)
{
    IUnknown *o = NULL;
    D2D1_GRADIENT_STOP s[6];
    for (int way = 0; way < 2; way++)
    {
        if (way && FAILED(ID2D1GradientStopCollection_QueryInterface(g, &IID_ID2D1GradientStopCollection1, (void **)&o))) return;
        memset(s, 0x7f, sizeof(s));
        if (way) SLOT(o, 8, void, D2D1_GRADIENT_STOP *, UINT32)(o, s, 5);
        else ID2D1GradientStopCollection_GetGradientStops(g, s, 5);
        printf("%s %s", what, way ? "新" : "老");
        for (int i = 0; i < 6; i++) printf(" [%.4g %.4g %.4g %.4g %.4g]", s[i].position, s[i].color.r, s[i].color.g, s[i].color.b, s[i].color.a);
        puts("");
    }
    IUnknown_Release((IUnknown *)o);
}

static void row(const char *what, int y, const int *at, int count)
{
    BYTE p[64 * 4];
    WICRect r = {0, y, 64, 1};
    IWICBitmap_CopyPixels(bitmap, &r, sizeof(p), sizeof(p), p);
    printf("%s", what);
    for (int i = 0; i < count; i++) printf(" %d:%02x%02x%02x%02x", at[i], p[at[i] * 4 + 3], p[at[i] * 4 + 2], p[at[i] * 4 + 1], p[at[i] * 4]);
    puts("");
}

static void paint(const char *what, ID2D1GradientStopCollection *g, int radial, float opacity)
{
    static const int at[] = {0, 3, 7, 8, 12, 15, 16, 19, 23, 24, 28, 31, 32, 36, 40, 47, 48, 55, 63};
    D2D1_COLOR_F none = {0, 0, 0, 0};
    D2D1_RECT_F all = {0, 0, 64, 8};
    D2D1_BRUSH_PROPERTIES bp = {opacity, {{{1, 0, 0, 1, 0, 0}}}};
    ID2D1Brush *b = NULL;
    char name[128];
    HRESULT hr;
    if (radial)
    {
        D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES p = {{32, 4}, {radial == 2 ? 4 : 0, 0}, 16, 16};
        hr = ID2D1RenderTarget_CreateRadialGradientBrush(t, &p, &bp, g, (ID2D1RadialGradientBrush **)&b);
    }
    else
    {
        D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES p = {{16, 0}, {32, 0}};
        hr = ID2D1RenderTarget_CreateLinearGradientBrush(t, &p, &bp, g, (ID2D1LinearGradientBrush **)&b);
    }
    if (FAILED(hr)) { printf("%s 画刷 %08lx\n", what, hr); return; }
    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_Clear(t, &none);
    ID2D1RenderTarget_FillRectangle(t, &all, b);
    hr = ID2D1RenderTarget_EndDraw(t, NULL, NULL);
    snprintf(name, sizeof(name), "%s 画 %08lx", what, hr);
    row(name, 4, at, ARRAYSIZE(at));
    ID2D1Brush_Release(b);
}

int main(void)
{
    static const D2D1_GRADIENT_STOP two[2] = {{0, {1, 0, 0, 1}}, {1, {0, 0, 1, 1}}}, half[2] = {{0, {1, 0, 0, 1}}, {1, {0, 1, 0, 0}}},
        many[4] = {{0.25f, {1, 0, 0, 1}}, {0.5f, {0, 1, 0, 1}}, {0.5f, {0, 0, 1, 1}}, {0.75f, {1, 1, 1, 1}}},
        wild[3] = {{1.5f, {2, -1, 0.5f, 1.5f}}, {-0.5f, {0, 1, 0, 1}}, {0.5f, {0, 0, 1, 1}}}, one[1] = {{0.5f, {0.25f, 0.5f, 0.75f, 0.5f}}};
    ID2D1Factory *f = NULL;
    IWICImagingFactory *w = NULL;
    D2D1_RENDER_TARGET_PROPERTIES p = {D2D1_RENDER_TARGET_TYPE_DEFAULT, {DXGI_FORMAT_UNKNOWN, D2D1_ALPHA_MODE_UNKNOWN}, 96, 96, 0, 0};
    ID2D1GradientStopCollection *g;
    IUnknown *h;
    HRESULT hr;
    char name[128];
    setvbuf(stdout, NULL, _IONBF, 0);
    SetConsoleOutputCP(65001);
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&w);
    IWICImagingFactory_CreateBitmap(w, 64, 8, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad, &bitmap);
    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &IID_ID2D1Factory, NULL, (void **)&f);
    hr = ID2D1Factory_CreateWicBitmapRenderTarget(f, bitmap, &p, &t);
    printf("目标 %08lx\n", hr);
    if (FAILED(hr)) { puts("END"); return 0; }
    printf("设备上下文 %08lx\n", ID2D1RenderTarget_QueryInterface(t, &IID_ID2D1DeviceContext, (void **)&c));

    for (int gamma = -1; gamma < 4; gamma++) for (int extend = -1; extend < 4; extend++)
    {
        g = NULL;
        hr = t->lpVtbl->CreateGradientStopCollection(t, two, 2, gamma, extend, &g);
        snprintf(name, sizeof(name), "老 伽马%d 平铺%d", gamma, extend);
        tell(name, hr, g);
        if (g) ID2D1GradientStopCollection_Release(g);
    }
    for (int n = 0; n < 3; n++)
    {
        g = NULL;
        hr = t->lpVtbl->CreateGradientStopCollection(t, two, n, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP, &g);
        snprintf(name, sizeof(name), "老 %d 格", n);
        tell(name, hr, g);
        if (g) ID2D1GradientStopCollection_Release(g);
    }
    for (int pre = 0; pre < 4; pre++) for (int post = 0; post < 4; post++)
    {
        h = NULL;
        hr = modern(two, 2, pre, post, D2D1_BUFFER_PRECISION_8BPC_UNORM, 0, 0, &h);
        snprintf(name, sizeof(name), "新 前%d 后%d", pre, post);
        tell(name, hr, (ID2D1GradientStopCollection *)h);
        if (h) IUnknown_Release((IUnknown *)h);
    }
    for (int precision = 0; precision < 8; precision++) for (int mode = 0; mode < 3; mode++)
    {
        h = NULL;
        hr = modern(two, 2, 1, 1, precision, 1, mode, &h);
        snprintf(name, sizeof(name), "新 精度%d 插值%d", precision, mode);
        tell(name, hr, (ID2D1GradientStopCollection *)h);
        if (h) IUnknown_Release((IUnknown *)h);
    }
    for (int extend = -1; extend < 4; extend++) for (int n = 0; n < 2; n++)
    {
        h = NULL;
        hr = modern(two, n, 1, 1, 1, extend, 0, &h);
        snprintf(name, sizeof(name), "新 平铺%d %d 格", extend, n);
        tell(name, hr, (ID2D1GradientStopCollection *)h);
        if (h) IUnknown_Release((IUnknown *)h);
    }

    const struct { const char *name; const D2D1_GRADIENT_STOP *s; int n; } set[] = {{"两格", two, 2}, {"到透明", half, 2}, {"四格", many, 4}, {"乱序越界", wild, 3}, {"一格", one, 1}};
    for (int i = 0; i < (int)ARRAYSIZE(set); i++)
    {
        for (int gamma = 0; gamma < 2; gamma++)
        {
            g = NULL;
            if (FAILED(t->lpVtbl->CreateGradientStopCollection(t, set[i].s, set[i].n, gamma, 0, &g))) continue;
            snprintf(name, sizeof(name), "%s 老 伽马%d", set[i].name, gamma);
            stops(name, g);
            for (int extend = 0; extend < 3; extend++)
            {
                ID2D1GradientStopCollection *e = NULL;
                t->lpVtbl->CreateGradientStopCollection(t, set[i].s, set[i].n, gamma, extend, &e);
                snprintf(name, sizeof(name), "%s 老 伽马%d 平铺%d", set[i].name, gamma, extend);
                if (e) { paint(name, e, 0, 1); ID2D1GradientStopCollection_Release(e); }
            }
            ID2D1GradientStopCollection_Release(g);
        }
        for (int space = 0; space < 4; space++) for (int mode = 0; mode < 2; mode++) for (int precision = 1; precision < 6; precision += 2)
        {
            h = NULL;
            if (precision != 1 && (space != 3 || mode)) continue;
            hr = modern(set[i].s, set[i].n, 1 + (space & 1), 1 + (space >> 1), precision, 0, mode, &h);
            snprintf(name, sizeof(name), "%s 新 前%d 后%d 插值%d 精度%d", set[i].name, 1 + (space & 1), 1 + (space >> 1), mode, precision);
            if (!h) { printf("%s %08lx\n", name, hr); continue; }
            stops(name, (ID2D1GradientStopCollection *)h);
            paint(name, (ID2D1GradientStopCollection *)h, 0, 1);
            IUnknown_Release((IUnknown *)h);
        }
    }
    for (int extend = 0; extend < 3; extend++) for (int radial = 1; radial < 3; radial++)
    {
        g = NULL;
        t->lpVtbl->CreateGradientStopCollection(t, two, 2, D2D1_GAMMA_2_2, extend, &g);
        snprintf(name, sizeof(name), "圆%d 平铺%d", radial, extend);
        paint(name, g, radial, 1);
        ID2D1GradientStopCollection_Release(g);
    }
    t->lpVtbl->CreateGradientStopCollection(t, half, 2, D2D1_GAMMA_2_2, 1, &g);
    paint("半透明画刷", g, 0, 0.5f);
    puts("END");
    return 0;
}
