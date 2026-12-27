/*
 * SPDX-License-Identifier: MIT
 * Direct2D 图形的边缘怎么平滑：每种画一张 24×16 的小图，逐点打印透明度（一行 24 个十六进制）。
 * 默认是逐个图形平滑（D2D1_ANTIALIAS_MODE_PER_PRIMITIVE），也问不平滑的。
 * x86_64-w64-mingw32-gcc -O2 -static d2daa.c -o d2daa.exe -ld2d1 -ldxguid -luuid -lole32 -lwindowscodecs
 */
#define COBJMACROS
#include <stdio.h>
#include <math.h>
#include <windows.h>
#include <initguid.h>
#include <d2d1_1.h>
#include <wincodec.h>

enum { W = 24, H = 16 };
static ID2D1RenderTarget *t;
static ID2D1Factory *f;
static IWICBitmap *bitmap;
static ID2D1SolidColorBrush *b;
static DWORD px[W * H];

static void begin(const D2D1_MATRIX_3X2_F *m)
{
    static const D2D1_MATRIX_3X2_F same = {{{1, 0, 0, 1, 0, 0}}};
    D2D1_COLOR_F none = {0, 0, 0, 0};
    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_SetTransform(t, &same);
    ID2D1RenderTarget_Clear(t, &none);
    ID2D1RenderTarget_SetTransform(t, m ? m : &same);
}

static void end(const char *what)
{
    HRESULT hr = ID2D1RenderTarget_EndDraw(t, NULL, NULL);
    IWICBitmap_CopyPixels(bitmap, NULL, W * 4, sizeof(px), (BYTE *)px);
    if (hr) printf("%s %08lx\n", what, hr);
    for (int y = 0; y < H; y++)
    {
        int any = 0;
        for (int x = 0; x < W; x++) any |= px[y * W + x] >> 24;
        if (!any) continue;
        printf("%s/%02d\t", what, y);
        for (int x = 0; x < W; x++) printf("%02lx", px[y * W + x] >> 24);
        puts("");
    }
}

static ID2D1PathGeometry *poly(const D2D1_POINT_2F *p, int n, int mode)
{
    ID2D1PathGeometry *g; ID2D1GeometrySink *s;
    ID2D1Factory_CreatePathGeometry(f, &g);
    ID2D1PathGeometry_Open(g, &s);
    ID2D1GeometrySink_SetFillMode(s, mode);
    ID2D1GeometrySink_BeginFigure(s, p[0], D2D1_FIGURE_BEGIN_FILLED);
    ID2D1GeometrySink_AddLines(s, p + 1, n - 1);
    ID2D1GeometrySink_EndFigure(s, D2D1_FIGURE_END_CLOSED);
    ID2D1GeometrySink_Close(s);
    ID2D1GeometrySink_Release(s);
    return g;
}

static void colour(float a)
{
    D2D1_COLOR_F c = {1, 1, 1, a};
    ID2D1SolidColorBrush_SetColor(b, &c);
}

int main(void)
{
    static const D2D1_MATRIX_3X2_F turn = {{{.8f, .6f, -.6f, .8f, 8, -4}}}, half = {{{.5f, 0, 0, .5f, .25f, .25f}}}, big = {{{2.5f, 0, 0, 2.5f, -3, -2}}};
    IWICImagingFactory *w;
    D2D1_RENDER_TARGET_PROPERTIES how = {0, {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, 0, 0};
    D2D1_COLOR_F white = {1, 1, 1, 1};
    ID2D1Brush *br;
    char name[80];
    SetConsoleOutputCP(CP_UTF8);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&w);
    IWICImagingFactory_CreateBitmap(w, W, H, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad, &bitmap);
    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &IID_ID2D1Factory1, NULL, (void **)&f);
    if (FAILED(ID2D1Factory_CreateWicBitmapRenderTarget(f, bitmap, &how, &t))) return puts("建不出目标"), 1;
    ID2D1RenderTarget_CreateSolidColorBrush(t, &white, NULL, &b);
    br = (ID2D1Brush *)b;

    /* 竖直边一点点往右挪：覆盖率有几级，怎么舍入 */
    for (int i = 0; i <= 32; i++)
    {
        D2D1_RECT_F r = {3 + i / 32.f, 2, 9 + i / 64.f, 3 + i / 32.f};
        begin(NULL); ID2D1RenderTarget_FillRectangle(t, &r, br);
        snprintf(name, sizeof(name), "方块挪%02d", i); end(name);
    }
    /* 同样的边由路径给：是不是同一条路 */
    for (int i = 0; i <= 16; i++)
    {
        D2D1_POINT_2F p[] = {{3 + i / 16.f, 2}, {9 + i / 32.f, 2}, {9 + i / 32.f, 3 + i / 16.f}, {3 + i / 16.f, 3 + i / 16.f}};
        ID2D1PathGeometry *g = poly(p, 4, 0);
        begin(NULL); ID2D1RenderTarget_FillGeometry(t, (ID2D1Geometry *)g, br, NULL);
        snprintf(name, sizeof(name), "路径挪%02d", i); end(name);
        ID2D1PathGeometry_Release(g);
    }
    /* 比一个点还小、还细的 */
    for (int i = 1; i <= 8; i++)
    {
        D2D1_RECT_F r = {4.3f, 2.2f, 4.3f + i / 8.f, 9.7f};
        begin(NULL); ID2D1RenderTarget_FillRectangle(t, &r, br);
        snprintf(name, sizeof(name), "细条%d", i); end(name);
    }
    for (int mode = 0; mode < 2; mode++)
    {
        const char *m = mode ? "不平滑" : "平滑";
        ID2D1RenderTarget_SetAntialiasMode(t, mode);
        for (int k = 0; k < 4; k++)
        {
            const D2D1_MATRIX_3X2_F *x = k == 1 ? &turn : k == 2 ? &half : k == 3 ? &big : NULL;
            static const char *const by[] = {"", "转", "半", "大"};
            D2D1_RECT_F r = {3.4f, 2.3f, 17.6f, 11.8f}, clip = {5.4f, 3.7f, 12.3f, 9.2f};
            D2D1_ELLIPSE e = {{10.3f, 7.6f}, 6.7f, 4.9f};
            D2D1_ROUNDED_RECT o = {r, 4, 3};
            D2D1_POINT_2F star[] = {{10, 1}, {15, 14}, {2, 5}, {18, 5}, {4, 14}}, a = {2.2f, 3.1f}, z = {19.7f, 12.4f}, flat = {19.7f, 3.1f};
#define ONE(what, ...) do { snprintf(name, sizeof(name), "%s%s/" what, m, by[k]); begin(x); __VA_ARGS__; end(name); } while (0)
            ONE("方", ID2D1RenderTarget_FillRectangle(t, &r, br));
            ONE("椭圆", ID2D1RenderTarget_FillEllipse(t, &e, br));
            ONE("圆角", ID2D1RenderTarget_FillRoundedRectangle(t, &o, br));
            ONE("方框", ID2D1RenderTarget_DrawRectangle(t, &r, br, 1, NULL));
            ONE("粗框", ID2D1RenderTarget_DrawRectangle(t, &r, br, 2.5f, NULL));
            ONE("椭圆框", ID2D1RenderTarget_DrawEllipse(t, &e, br, 1, NULL));
            ONE("圆角框", ID2D1RenderTarget_DrawRoundedRectangle(t, &o, br, 1.5f, NULL));
            ONE("斜线", ID2D1RenderTarget_DrawLine(t, a, z, br, 1, NULL));
            ONE("粗斜线", ID2D1RenderTarget_DrawLine(t, a, z, br, 3, NULL));
            ONE("平线", ID2D1RenderTarget_DrawLine(t, a, flat, br, 1, NULL));
            ONE("细线", ID2D1RenderTarget_DrawLine(t, a, z, br, .3f, NULL));
            for (int fill = 0; fill < 2; fill++)
            {
                ID2D1PathGeometry *g = poly(star, 5, fill);
                if (fill) ONE("星绕", ID2D1RenderTarget_FillGeometry(t, (ID2D1Geometry *)g, br, NULL));
                else ONE("星交替", ID2D1RenderTarget_FillGeometry(t, (ID2D1Geometry *)g, br, NULL));
                ID2D1PathGeometry_Release(g);
            }
            /* 裁剪框自己也有平滑不平滑 */
            for (int c = 0; c < 2; c++)
            {
                snprintf(name, sizeof(name), "%s%s/裁%d", m, by[k], c);
                begin(x);
                ID2D1RenderTarget_PushAxisAlignedClip(t, &clip, c);
                ID2D1RenderTarget_FillEllipse(t, &e, br);
                ID2D1RenderTarget_PopAxisAlignedClip(t);
                end(name);
            }
            /* 图层的形状 */
            {
                ID2D1EllipseGeometry *g; ID2D1Layer *l;
                ID2D1Factory_CreateEllipseGeometry(f, &e, &g);
                ID2D1RenderTarget_CreateLayer(t, NULL, &l);
                D2D1_LAYER_PARAMETERS p = {{-1e6f, -1e6f, 1e6f, 1e6f}, (ID2D1Geometry *)g, mode, {{{1, 0, 0, 1, 0, 0}}}, .5f, NULL, 0};
                snprintf(name, sizeof(name), "%s%s/层", m, by[k]);
                begin(x);
                ID2D1RenderTarget_PushLayer(t, &p, l);
                ID2D1RenderTarget_FillRectangle(t, &r, br);
                ID2D1RenderTarget_PopLayer(t);
                end(name);
                ID2D1Layer_Release(l); ID2D1EllipseGeometry_Release(g);
            }
            /* 位图的边 */
            {
                ID2D1Bitmap *p; DWORD full[16]; D2D1_BITMAP_PROPERTIES bp = {how.pixelFormat, 96, 96}; D2D1_SIZE_U s = {4, 4};
                memset(full, 0xff, sizeof(full));
                ID2D1RenderTarget_CreateBitmap(t, s, full, 16, &bp, &p);
                ONE("图", ID2D1RenderTarget_DrawBitmap(t, p, &r, 1, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, NULL));
                ID2D1Bitmap_Release(p);
            }
        }
    }
    ID2D1RenderTarget_SetAntialiasMode(t, 0);
    /* 半透明的画笔乘覆盖率；两块并排共一条边，缝里是多少；同一块画两回 */
    {
        D2D1_RECT_F l = {2, 2, 6.5f, 5}, r = {6.5f, 2, 11, 5};
        colour(.5f);
        begin(NULL); ID2D1RenderTarget_FillRectangle(t, &l, br); end("半透明");
        begin(NULL); ID2D1RenderTarget_FillRectangle(t, &l, br); ID2D1RenderTarget_FillRectangle(t, &r, br); end("半透明并排");
        colour(1);
        begin(NULL); ID2D1RenderTarget_FillRectangle(t, &l, br); ID2D1RenderTarget_FillRectangle(t, &r, br); end("并排");
        begin(NULL); ID2D1RenderTarget_FillRectangle(t, &l, br); ID2D1RenderTarget_FillRectangle(t, &l, br); end("两回");
    }
    puts("END");
    return 0;
}
