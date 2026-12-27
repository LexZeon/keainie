// SPDX-License-Identifier: MIT
// ID2D1RenderTarget::CreateSharedBitmap：拿 WIC 位图的锁、别的 Direct2D 位图、DXGI 表面当位图用。
// 问收哪些格式、写了属性和没写各是什么、建好以后改了内存再画算哪一份、锁放掉了还画不画得出、
// 位图那边还锁不锁得上（引用是不是一直拿着）。软件和显卡两种设备、设备上下文和 WIC 渲染目标都问。
// gcc -O2 -static d2dshare.c -o d2dshare.exe -ld2d1 -ld3d11 -ldxguid -luuid -lole32 -lwindowscodecs
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <d2d1_1.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>

// 返回结构的方法、mingw 头文件里写错的宏，照公开的方法次序数格子叫
#define SLOT(o, n, ret, ...) ((ret (WINAPI *)(void *, ##__VA_ARGS__))(*(void ***)(o))[n])
#define CALL(o, m, ...) (o)->lpVtbl->m(o, ##__VA_ARGS__)

static IWICImagingFactory *wic;
static ID2D1Factory1 *factory;
static const struct { const char *name; const GUID *wic; DXGI_FORMAT dxgi; UINT bpp; } formats[] = {
    {"pbgra", &GUID_WICPixelFormat32bppPBGRA, DXGI_FORMAT_B8G8R8A8_UNORM, 4},
    {"bgr32", &GUID_WICPixelFormat32bppBGR, DXGI_FORMAT_B8G8R8A8_UNORM, 4},
    {"bgra", &GUID_WICPixelFormat32bppBGRA, DXGI_FORMAT_B8G8R8A8_UNORM, 4},
    {"prgba", &GUID_WICPixelFormat32bppPRGBA, DXGI_FORMAT_R8G8B8A8_UNORM, 4},
    {"rgba", &GUID_WICPixelFormat32bppRGBA, DXGI_FORMAT_R8G8B8A8_UNORM, 4},
    {"alpha8", &GUID_WICPixelFormat8bppAlpha, DXGI_FORMAT_A8_UNORM, 1},
    {"gray8", &GUID_WICPixelFormat8bppGray, DXGI_FORMAT_R8_UNORM, 1},
    {"bgr24", &GUID_WICPixelFormat24bppBGR, DXGI_FORMAT_UNKNOWN, 3},
    {"half", &GUID_WICPixelFormat64bppPRGBAHalf, DXGI_FORMAT_R16G16B16A16_FLOAT, 8},
    {"float", &GUID_WICPixelFormat128bppPRGBAFloat, DXGI_FORMAT_R32G32B32A32_FLOAT, 16},
    {"rgba64", &GUID_WICPixelFormat64bppPRGBA, DXGI_FORMAT_R16G16B16A16_UNORM, 8},
};

static IWICBitmap *make(const GUID *format, UINT w, UINT h, BYTE v)
{
    IWICBitmap *b = NULL; IWICBitmapLock *l = NULL; WICRect r = {0, 0, w, h}; BYTE *p; UINT n;
    if (FAILED(IWICImagingFactory_CreateBitmap(wic, w, h, format, WICBitmapCacheOnLoad, &b))) return NULL;
    if (SUCCEEDED(IWICBitmap_Lock(b, &r, WICBitmapLockWrite, &l)))
    {
        IWICBitmapLock_GetDataPointer(l, &n, &p);
        memset(p, v, n);
        IWICBitmapLock_Release(l);
    }
    return b;
}

static void describe(const char *tag, const char *what, HRESULT hr, ID2D1Bitmap *b)
{
    printf("%s/%s\t%08lx", tag, what, hr);
    if (SUCCEEDED(hr) && b)
    {
        D2D1_PIXEL_FORMAT f; D2D1_SIZE_U s; FLOAT x, y; ID2D1Bitmap1 *one;
        SLOT(b, 6, void *, D2D1_PIXEL_FORMAT *)(b, &f);
        SLOT(b, 5, void *, D2D1_SIZE_U *)(b, &s);
        ID2D1Bitmap_GetDpi(b, &x, &y);
        printf(" format=%d alpha=%d size=%ux%u dpi=%g,%g", f.format, f.alphaMode, s.width, s.height, x, y);
        if (SUCCEEDED(IUnknown_QueryInterface((IUnknown *)b, &IID_ID2D1Bitmap1, (void **)&one)))
        {
            IDXGISurface *surface = NULL;
            printf(" options=%x", ID2D1Bitmap1_GetOptions(one));
            hr = ID2D1Bitmap1_GetSurface(one, &surface);
            printf(" surface=%08lx", hr);
            if (surface) IDXGISurface_Release(surface);
            IUnknown_Release((IUnknown *)one);
        }
    }
    putchar('\n');
}

struct view { ID2D1RenderTarget *rt; ID2D1DeviceContext *dc; ID2D1Bitmap1 *target, *cpu; IWICBitmap *image; };

static void pixel(const char *tag, const char *what, struct view *v, ID2D1Bitmap *b)
{
    D2D1_COLOR_F clear = {0, 0, 0, 0}; D2D1_RECT_F to = {0, 0, 4, 4}; HRESULT hr; DWORD c = 0xdeadbeef;
    ID2D1RenderTarget_BeginDraw(v->rt);
    ID2D1RenderTarget_Clear(v->rt, &clear);
    if (b) ID2D1RenderTarget_DrawBitmap(v->rt, b, &to, 1, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, NULL);
    hr = ID2D1RenderTarget_EndDraw(v->rt, NULL, NULL);
    if (v->dc)
    {
        D2D1_MAPPED_RECT m;
        if (SUCCEEDED(SLOT(v->cpu, 8, HRESULT, void *, void *, void *)(v->cpu, NULL, v->target, NULL)) &&
            SUCCEEDED(ID2D1Bitmap1_Map(v->cpu, D2D1_MAP_OPTIONS_READ, &m)))
        {
            c = *(DWORD *)(m.bits + m.pitch) ;
            ID2D1Bitmap1_Unmap(v->cpu);
        }
    }
    else
    {
        WICRect r = {0, 1, 1, 1};
        IWICBitmap_CopyPixels(v->image, &r, 4, 4, (BYTE *)&c);
    }
    printf("%s/%s\t%08lx %08lx\n", tag, what, hr, c);
}

static void ask(const char *kind, struct view *v)
{
    char tag[64]; ID2D1RenderTarget *rt = v->rt; ID2D1Bitmap *b; HRESULT hr;
    WICRect all = {0, 0, 4, 4}, part = {1, 1, 2, 3};
    for (UINT i = 0; i < ARRAYSIZE(formats); i++) for (UINT how = 0; how < 5; how++)
    {
        static const char *hows[] = {"null", "same", "ignore", "unknown", "straight"};
        D2D1_BITMAP_PROPERTIES d = {{formats[i].dxgi, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96};
        IWICBitmap *image = make(formats[i].wic, 4, 4, 0x40); IWICBitmapLock *l = NULL;
        if (how == 2) d.pixelFormat.alphaMode = D2D1_ALPHA_MODE_IGNORE;
        if (how == 3) { memset(&d, 0, sizeof(d)); }
        if (how == 4) d.pixelFormat.alphaMode = D2D1_ALPHA_MODE_STRAIGHT;
        snprintf(tag, sizeof(tag), "%s/%s/%s", kind, formats[i].name, hows[how]);
        if (!image) { printf("%s/image\tnone\n", tag); continue; }
        IWICBitmap_Lock(image, &all, WICBitmapLockRead, &l);
        b = NULL;
        hr = ID2D1RenderTarget_CreateSharedBitmap(rt, &IID_IWICBitmapLock, l, how ? &d : NULL, &b);
        describe(tag, "create", hr, b);
        if (SUCCEEDED(hr) && b) { pixel(tag, "draw", v, b); ID2D1Bitmap_Release(b); }
        if (l) IWICBitmapLock_Release(l);
        IWICBitmap_Release(image);
    }
    for (UINT write = 0; write < 3; write++)
    {
        IWICBitmap *image = make(&GUID_WICPixelFormat32bppPBGRA, 4, 4, 0x40); IWICBitmapLock *l = NULL, *again = NULL;
        BYTE *p = NULL; UINT n = 0; ULONG refs;
        D2D1_BITMAP_PROPERTIES d = {{DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 120, 72};
        snprintf(tag, sizeof(tag), "%s/life/%s", kind, write == 0 ? "read" : write == 1 ? "write" : "both");
        IWICBitmap_SetResolution(image, 192, 144);
        IWICBitmap_Lock(image, &all, write == 0 ? WICBitmapLockRead : write == 1 ? WICBitmapLockWrite : WICBitmapLockRead | WICBitmapLockWrite, &l);
        IWICBitmapLock_GetDataPointer(l, &n, &p);
        b = NULL;
        hr = ID2D1RenderTarget_CreateSharedBitmap(rt, &IID_IWICBitmapLock, l, write == 2 ? &d : NULL, &b);
        describe(tag, "create", hr, b);
        IWICBitmapLock_AddRef(l); refs = IWICBitmapLock_Release(l);
        printf("%s/refs\t%lu\n", tag, refs);
        if (FAILED(hr) || !b) { IWICBitmapLock_Release(l); IWICBitmap_Release(image); continue; }
        pixel(tag, "one", v, b);
        memset(p, 0x80, n);
        pixel(tag, "changed", v, b);
        memset(p, 0x20, n);
        ID2D1RenderTarget_Flush(rt, NULL, NULL);
        pixel(tag, "flushed", v, b);
        { DWORD fill[16]; D2D1_RECT_U r = {0, 0, 4, 4}; memset(fill, 0x60, sizeof(fill));
          hr = ID2D1Bitmap_CopyFromMemory(b, &r, fill, 16);
          printf("%s/copyfrom\t%08lx %02x\n", tag, hr, p[0]); pixel(tag, "copied", v, b); }
        hr = IWICBitmap_Lock(image, &all, WICBitmapLockWrite, &again);
        printf("%s/lock-held\t%08lx\n", tag, hr); if (again) IWICBitmapLock_Release(again); again = NULL;
        IWICBitmapLock_Release(l);
        hr = IWICBitmap_Lock(image, &all, WICBitmapLockWrite, &again);
        printf("%s/lock-released\t%08lx\n", tag, hr); if (again) IWICBitmapLock_Release(again); again = NULL;
        pixel(tag, "released", v, b);
        ID2D1Bitmap_Release(b);
        hr = IWICBitmap_Lock(image, &all, WICBitmapLockWrite, &again);
        printf("%s/lock-gone\t%08lx\n", tag, hr); if (again) IWICBitmapLock_Release(again);
        IWICBitmap_Release(image);
    }
    {
        IWICBitmap *image = make(&GUID_WICPixelFormat32bppPBGRA, 4, 4, 0x10); IWICBitmapLock *l = NULL; UINT n, stride; BYTE *p;
        IWICBitmap_Lock(image, &part, WICBitmapLockRead | WICBitmapLockWrite, &l);
        IWICBitmapLock_GetDataPointer(l, &n, &p); IWICBitmapLock_GetStride(l, &stride);
        for (UINT y = 0; y < 3; y++) memset(p + y * stride, 0x30 + y * 0x20, 8);
        b = NULL;
        snprintf(tag, sizeof(tag), "%s/part", kind);
        hr = ID2D1RenderTarget_CreateSharedBitmap(rt, &IID_IWICBitmapLock, l, NULL, &b);
        describe(tag, "create", hr, b);
        if (SUCCEEDED(hr) && b) { pixel(tag, "draw", v, b); ID2D1Bitmap_Release(b); }
        IWICBitmapLock_Release(l);
        b = (void *)1;
        hr = ID2D1RenderTarget_CreateSharedBitmap(rt, &IID_IWICBitmap, image, NULL, &b);
        printf("%s/iid-bitmap\t%08lx %s\n", tag, hr, b == (void *)1 ? "same" : b ? "set" : "null");
        b = (void *)1;
        hr = ID2D1RenderTarget_CreateSharedBitmap(rt, &IID_IUnknown, image, NULL, &b);
        printf("%s/iid-unknown\t%08lx %s\n", tag, hr, b == (void *)1 ? "same" : b ? "set" : "null");
        IWICBitmap_Release(image);
    }
    {
        D2D1_SIZE_U s = {4, 4}; DWORD fill[16]; ID2D1Bitmap *base = NULL;
        D2D1_BITMAP_PROPERTIES d = {{DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96};
        memset(fill, 0x50, sizeof(fill));
        snprintf(tag, sizeof(tag), "%s/bitmap", kind);
        ID2D1RenderTarget_CreateBitmap(rt, s, fill, 16, &d, &base);
        for (UINT how = 0; how < 9; how++)
        {
            char what[16];
            d.pixelFormat.alphaMode = how == 1 ? D2D1_ALPHA_MODE_IGNORE : how == 2 ? D2D1_ALPHA_MODE_UNKNOWN : D2D1_ALPHA_MODE_PREMULTIPLIED;
            d.pixelFormat.format = how == 3 ? DXGI_FORMAT_R8G8B8A8_UNORM : DXGI_FORMAT_B8G8R8A8_UNORM;
            // 5、6 只给一头的分辨率，7 两头都不给，8 换成带 sRGB 的同族格式
            if (how == 4) d.pixelFormat.alphaMode = D2D1_ALPHA_MODE_STRAIGHT;
            if (how == 8) d.pixelFormat.format = DXGI_FORMAT_B8G8R8A8_UNORM_SRGB;
            d.dpiX = how == 6 || how == 7 ? 0 : 48; d.dpiY = how == 5 || how == 7 ? 0 : 144;
            b = NULL;
            hr = ID2D1RenderTarget_CreateSharedBitmap(rt, &IID_ID2D1Bitmap, base, how ? &d : NULL, &b);
            snprintf(what, sizeof(what), "create%u", how);
            describe(tag, what, hr, b);
            if (SUCCEEDED(hr) && b) { snprintf(what, sizeof(what), "draw%u", how); pixel(tag, what, v, b); ID2D1Bitmap_Release(b); }
        }
        ID2D1Bitmap_Release(base);
    }
}

static void device(const char *kind, D3D_DRIVER_TYPE type)
{
    ID3D11Device *d3 = NULL; IDXGIDevice *dxgi; ID2D1Device *dev = NULL; struct view v = {0};
    D2D1_SIZE_U s = {8, 8}; HRESULT hr;
    D2D1_BITMAP_PROPERTIES1 d = {{DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, D2D1_BITMAP_OPTIONS_TARGET, NULL};
    hr = D3D11CreateDevice(NULL, type, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &d3, NULL, NULL);
    printf("%s/device\t%s\n", kind, SUCCEEDED(hr) ? "ok" : "none");
    if (FAILED(hr)) return;
    ID3D11Device_QueryInterface(d3, &IID_IDXGIDevice, (void **)&dxgi);
    ID2D1Factory1_CreateDevice(factory, dxgi, &dev);
    ID2D1Device_CreateDeviceContext(dev, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &v.dc);
    v.rt = (ID2D1RenderTarget *)v.dc;
    CALL(v.dc, CreateBitmap, s, NULL, 0, &d, &v.target);
    d.bitmapOptions = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
    CALL(v.dc, CreateBitmap, s, NULL, 0, &d, &v.cpu);
    ID2D1DeviceContext_SetTarget(v.dc, (ID2D1Image *)v.target);
    ask(kind, &v);
}

int main(void)
{
    struct view v = {0}; HRESULT hr;
    D2D1_RENDER_TARGET_PROPERTIES p = {D2D1_RENDER_TARGET_TYPE_DEFAULT, {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, 0, 0};
    setvbuf(stdout, NULL, _IONBF, 0);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&wic);
    D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, &IID_ID2D1Factory1, NULL, (void **)&factory);
    device("warp", D3D_DRIVER_TYPE_WARP);
    device("hard", D3D_DRIVER_TYPE_HARDWARE);
    v.image = make(&GUID_WICPixelFormat32bppPBGRA, 8, 8, 0);
    hr = ID2D1Factory_CreateWicBitmapRenderTarget((ID2D1Factory *)factory, v.image, &p, &v.rt);
    printf("wic/device\t%08lx\n", hr);
    if (SUCCEEDED(hr)) ask("wic", &v);
    puts("END");
    fflush(stdout);
    ExitProcess(0);
}
