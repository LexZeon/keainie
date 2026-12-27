// SPDX-License-Identifier: MIT
// ID2D1RenderTarget::Flush、BeginDraw、EndDraw 的返回码和两个标记（微软公开文档：
// https://learn.microsoft.com/en-us/windows/win32/api/d2d1/nf-d2d1-id2d1rendertarget-flush ）。
// 画在 WIC 位图上，不用显卡。编译加 -ld2d1 -ldxguid -luuid -lole32 -lwindowscodecs -lgdi32 -luser32
#define COBJMACROS
#include <stdio.h>
#include <initguid.h>
#include <d2d1_1.h>
#include <wincodec.h>

static ID2D1RenderTarget *t;
static D2D1_TAG a, b;
#define SAY(what, call) do { a = b = 77; HRESULT hr = (call); printf("%s %08lx %llu %llu\n", what, hr, (unsigned long long)a, (unsigned long long)b); } while (0)

static ID2D1Brush *brush(ID2D1RenderTarget *from)
{
    ID2D1SolidColorBrush *s = NULL;
    D2D1_COLOR_F c = {1, 0, 0, 1};
    ID2D1RenderTarget_CreateSolidColorBrush(from, &c, NULL, &s);
    return (ID2D1Brush *)s;
}

static ID2D1RenderTarget *target(ID2D1Factory *f, IWICImagingFactory *w, IWICBitmap **out)
{
    IWICBitmap *bitmap;
    ID2D1RenderTarget *r = NULL;
    D2D1_RENDER_TARGET_PROPERTIES p = {D2D1_RENDER_TARGET_TYPE_DEFAULT, {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, 0, 0};
    IWICImagingFactory_CreateBitmap(w, 16, 16, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand, &bitmap);
    printf("建目标 %08lx\n", ID2D1Factory_CreateWicBitmapRenderTarget(f, bitmap, &p, &r));
    *out = bitmap;
    return r;
}

static DWORD pixel(IWICBitmap *bitmap)
{
    WICRect one = {4, 4, 1, 1};
    DWORD v = 0x12345678;
    IWICBitmap_CopyPixels(bitmap, &one, 4, 4, (BYTE *)&v);
    return v;
}

static void gdi(ID2D1Factory *f)
{
    ID2D1DCRenderTarget *d = NULL;
    D2D1_RENDER_TARGET_PROPERTIES p = {D2D1_RENDER_TARGET_TYPE_DEFAULT, {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE}, 0, 0, 0, 0};
    BITMAPINFO i = {{sizeof(i.bmiHeader), 16, -16, 1, 32}};
    D2D1_COLOR_F blue = {0, 0, 1, 1}, red = {1, 0, 0, 1};
    RECT r = {0, 0, 16, 16};
    void *bits;
    HDC dc = CreateCompatibleDC(NULL);
    SelectObject(dc, CreateDIBSection(NULL, &i, DIB_RGB_COLORS, &bits, NULL, 0));
    printf("DC 目标 %08lx\n", ID2D1Factory_CreateDCRenderTarget(f, &p, &d));
    if (!d) return;
    printf("绑上 %08lx\n", ID2D1DCRenderTarget_BindDC(d, dc, &r));
    t = (ID2D1RenderTarget *)d;
    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_Clear(t, &blue);
    SAY("DC Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    GdiFlush();
    printf("DC Flush 以后 %06lx\n", *(DWORD *)bits & 0xffffff);
    ID2D1RenderTarget_Clear(t, &red);
    SAY("DC EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));
    GdiFlush();
    printf("DC EndDraw 以后 %06lx\n", *(DWORD *)bits & 0xffffff);
}

static COLORREF shown(HWND w)
{
    MSG m;
    for (DWORD end = GetTickCount() + 400; GetTickCount() < end; Sleep(10))
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    POINT at = {8, 8};
    ClientToScreen(w, &at);
    HDC dc = GetDC(NULL);
    COLORREF c = GetPixel(dc, at.x, at.y);
    ReleaseDC(NULL, dc);
    return c;
}

static void hwnd(ID2D1Factory *f)
{
    ID2D1HwndRenderTarget *h = NULL;
    HWND w = CreateWindowExW(WS_EX_TOPMOST, L"static", L"", WS_POPUP | WS_VISIBLE, 40, 40, 64, 64, NULL, NULL, NULL, NULL);
    D2D1_RENDER_TARGET_PROPERTIES p = {0};
    D2D1_HWND_RENDER_TARGET_PROPERTIES q = {w, {64, 64}, D2D1_PRESENT_OPTIONS_IMMEDIATELY};
    D2D1_COLOR_F blue = {0, 0, 1, 1}, red = {1, 0, 0, 1};
    printf("窗口目标 %08lx\n", ID2D1Factory_CreateHwndRenderTarget(f, &p, &q, &h));
    if (!h) return;
    t = (ID2D1RenderTarget *)h;
    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_Clear(t, &red);
    SAY("窗口 EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));
    printf("窗口 EndDraw 以后 %06lx\n", shown(w));
    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_Clear(t, &blue);
    SAY("窗口 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    printf("窗口 Flush 以后 %06lx\n", shown(w));
    ID2D1RenderTarget_EndDraw(t, NULL, NULL);
    printf("窗口再 EndDraw %06lx\n", shown(w));
}

int main(void)
{
    ID2D1Factory *f, *other;
    IWICImagingFactory *w;
    IWICBitmap *bitmap, *bitmap2;
    setbuf(stdout, NULL);
    CoInitialize(NULL);
    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &IID_ID2D1Factory, NULL, (void **)&f);
    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &IID_ID2D1Factory, NULL, (void **)&other);
    CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&w);
    if (!(t = target(f, w, &bitmap))) return 1;
    ID2D1RenderTarget *alien = target(other, w, &bitmap2);
    ID2D1Brush *red = brush(t), *bad = brush(alien);
    D2D1_RECT_F r = {0, 0, 16, 16};
    D2D1_COLOR_F blue = {0, 0, 1, 1};

    SAY("没开始就 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    SAY("没开始就 Flush，空地址", ID2D1RenderTarget_Flush(t, NULL, NULL));
    SAY("没开始就 EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));
    SAY("再 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    ID2D1RenderTarget_SetTags(t, 5, 6);
    SAY("设过标记没开始", ID2D1RenderTarget_Flush(t, &a, &b));

    ID2D1RenderTarget_BeginDraw(t);
    SAY("开始了 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    ID2D1RenderTarget_Clear(t, &blue);
    printf("画了没 Flush %08lx\n", pixel(bitmap));
    SAY("画了 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    printf("Flush 以后 %08lx\n", pixel(bitmap));
    SAY("只给一个地址", ID2D1RenderTarget_Flush(t, NULL, &b));
    SAY("EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));
    printf("EndDraw 以后 %08lx\n", pixel(bitmap));
    SAY("结束以后 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    SAY("再 EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));

    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_BeginDraw(t);
    SAY("开始两回 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    ID2D1RenderTarget_SetTags(t, 9, 10);
    SAY("改了标记再 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    SAY("开始两回 EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));

    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_SetTags(t, 11, 12);
    ID2D1RenderTarget_FillRectangle(t, &r, bad);
    ID2D1RenderTarget_SetTags(t, 13, 14);
    SAY("别家的画刷 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    SAY("再 Flush 一回", ID2D1RenderTarget_Flush(t, &a, &b));
    ID2D1RenderTarget_FillRectangle(t, &r, red);
    SAY("EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));
    printf("出错以后 %08lx\n", pixel(bitmap));
    SAY("结束以后 Flush", ID2D1RenderTarget_Flush(t, &a, &b));

    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_SetTags(t, 15, 16);
    ID2D1RenderTarget_PopAxisAlignedClip(t);
    ID2D1RenderTarget_SetTags(t, 17, 18);
    SAY("多退一层裁剪 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    SAY("EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));

    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_PushAxisAlignedClip(t, &r, D2D1_ANTIALIAS_MODE_ALIASED);
    SAY("裁剪没退 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    SAY("裁剪没退 EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));

    ID2D1RenderTarget_FillRectangle(t, &r, red);
    SAY("没开始就画，Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_Clear(t, &blue);
    ID2D1RenderTarget_EndDraw(t, NULL, NULL);
    ID2D1RenderTarget_FillRectangle(t, &r, red);
    ID2D1RenderTarget_BeginDraw(t);
    SAY("开始以后 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
    SAY("EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));
    printf("没开始就画的 %08lx\n", pixel(bitmap));

    ID2D1DeviceContext *c = NULL;
    printf("要设备上下文 %08lx\n", ID2D1RenderTarget_QueryInterface(t, &IID_ID2D1DeviceContext, (void **)&c));
    if (c)
    {
        ID2D1Device *d;
        ID2D1DeviceContext *empty;
        ID2D1DeviceContext_GetDevice(c, &d);
        printf("建空的 %08lx\n", ID2D1Device_CreateDeviceContext(d, 0, &empty));
        t = (ID2D1RenderTarget *)empty;
        SAY("没有目标，没开始 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
        ID2D1RenderTarget_BeginDraw(t);
        SAY("没有目标，开始了 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
        ID2D1RenderTarget_Clear(t, &blue);
        SAY("没有目标，画了 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
        SAY("没有目标，EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));
        ID2D1CommandList *l;
        ID2D1DeviceContext_CreateCommandList(empty, &l);
        ID2D1DeviceContext_SetTarget(empty, (ID2D1Image *)l);
        SAY("命令表，没开始 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
        ID2D1RenderTarget_BeginDraw(t);
        ID2D1RenderTarget_Clear(t, &blue);
        SAY("命令表，画了 Flush", ID2D1RenderTarget_Flush(t, &a, &b));
        SAY("命令表，EndDraw", ID2D1RenderTarget_EndDraw(t, &a, &b));
    }
    gdi(f);
    hwnd(f);
    puts("END");
    return 0;
}
