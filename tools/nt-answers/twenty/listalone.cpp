// SPDX-License-Identifier: LGPL-2.1-or-later
// 录命令表的画图设备先没了、两个设备录同一张、裁剪没弹完就没了：收口答什么、还能不能再画。库 d3d11 d2d1 ole32 dxguid uuid
#include <windows.h>
#include <stdio.h>
#include <d3d11.h>
#include <d2d1_1.h>
static ID2D1Factory1 *f; static ID2D1Device *dev; static ID3D11Device *gpu; static ID3D11DeviceContext *ctx;
static ID2D1DeviceContext *make() { ID2D1DeviceContext *c = 0; dev->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &c); return c; }
static HRESULT draw(ID2D1DeviceContext *c, ID2D1Image *to, float x, bool clip)
{
    ID2D1SolidColorBrush *b = 0; D2D1_COLOR_F k = {1, 0, 0, 1}; c->SetTarget(to); c->BeginDraw(); c->CreateSolidColorBrush(&k, 0, &b); D2D1_RECT_F r = {x, 0, x + 8, 8}, all = {0, 0, 64, 64};
    if (clip) c->PushAxisAlignedClip(&all, D2D1_ANTIALIAS_MODE_ALIASED); c->FillRectangle(&r, b); b->Release(); return clip ? S_OK : c->EndDraw(0, 0);
}
// 拿另一台设备把这张表画出来，数红点
static void show(ID2D1CommandList *l)
{
    ID2D1DeviceContext *c = make(); ID2D1Bitmap1 *t = 0, *cpu = 0; D2D1_BITMAP_PROPERTIES1 p = {}; p.pixelFormat.format = DXGI_FORMAT_B8G8R8A8_UNORM; p.pixelFormat.alphaMode = D2D1_ALPHA_MODE_PREMULTIPLIED; p.dpiX = p.dpiY = 96; p.bitmapOptions = D2D1_BITMAP_OPTIONS_TARGET; D2D1_SIZE_U z = {64, 64};
    HRESULT hr = c->CreateBitmap(z, 0, 0, &p, &t); p.bitmapOptions = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW; c->CreateBitmap(z, 0, 0, &p, &cpu); c->SetTarget(t); c->BeginDraw(); c->Clear(0); c->DrawImage(l, (D2D1_POINT_2F *)0, 0, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER); hr = c->EndDraw(0, 0);
    int n = 0; D2D1_MAPPED_RECT m = {}; cpu->CopyFromBitmap(0, t, 0); if (SUCCEEDED(cpu->Map(D2D1_MAP_OPTIONS_READ, &m))) { for (int y = 0; y < 64; y++) for (int x = 0; x < 64; x++) n += ((DWORD *)(m.bits + y * m.pitch))[x] == 0xffff0000; cpu->Unmap(); }
    printf("  drawn %08lx, %d red\n", hr, n); cpu->Release(); t->Release(); c->Release();
}
static void who(const char *s, ID2D1DeviceContext *c, ID2D1Image *l) { ID2D1Image *t = 0; c->GetTarget(&t); printf("  %s target %s\n", s, !t ? "none" : t == l ? "the list" : "other"); if (t) t->Release(); }
int main()
{
    setvbuf(stdout, 0, _IONBF, 0); CoInitialize(0); HRESULT hr = D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &gpu, 0, &ctx); if (FAILED(hr)) hr = D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &gpu, 0, &ctx);
    IDXGIDevice *x = 0; gpu->QueryInterface(&x); D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&f); hr = f->CreateDevice(x, &dev); if (FAILED(hr)) { printf("no device %08lx\n", hr); return 1; }
    // 一个设备：画完没有、裁剪弹没弹、走没走开、设备没没，收口一回还是两回
    for (int k = 0; k < 32; k++)
    {
        bool ended = k & 1, clip = k & 2, away = k & 4, gone = k & 8, twice = k & 16; ID2D1DeviceContext *a = make(); ID2D1CommandList *l = 0; ID2D1SolidColorBrush *b = 0; D2D1_COLOR_F c = {1, 0, 0, 1}; D2D1_RECT_F r = {0, 0, 8, 8}, all = {0, 0, 64, 64};
        printf("%s%s%s%s%s\n", ended ? "ended" : "drawing", clip ? ", clip open" : "", away ? ", away" : "", gone ? ", gone" : "", twice ? ", closed twice" : "");
        a->CreateCommandList(&l); a->SetTarget(l); a->BeginDraw(); a->CreateSolidColorBrush(&c, 0, &b); if (clip) a->PushAxisAlignedClip(&all, D2D1_ANTIALIAS_MODE_ALIASED); a->FillRectangle(&r, b); b->Release();
        if (ended) printf("  end %08lx\n", a->EndDraw(0, 0)); if (away) a->SetTarget(0); if (gone) a->Release(); printf("  close %08lx\n", l->Close()); if (twice) printf("  again %08lx\n", l->Close()); if (!gone) { who("its", a, l); if (!ended) printf("  end %08lx\n", a->EndDraw(0, 0)); } show(l); l->Release(); if (!gone) a->Release();
    }
    // 两个设备录同一张
    for (int k = 0; k < 8; k++)
    {
        ID2D1DeviceContext *a = make(), *b = make(); ID2D1CommandList *l = 0; printf("two contexts%s%s%s\n", k & 1 ? ", first gone" : "", k & 2 ? ", second gone" : "", k & 4 ? ", closed while the second draws" : "");
        a->CreateCommandList(&l); printf("  first %08lx\n", draw(a, l, 0, false)); if (k & 4) { draw(b, l, 20, true); b->PopAxisAlignedClip(); } else printf("  second %08lx\n", draw(b, l, 20, false)); if (k & 1) a->Release(); if (k & 2) b->Release(); printf("  close %08lx\n", l->Close());
        if (!(k & 1)) who("first", a, l); if (!(k & 2)) { who("second", b, l); if (k & 4) printf("  end %08lx\n", b->EndDraw(0, 0)); } show(l); if (!(k & 1)) { printf("  first draws into it again %08lx\n", draw(a, l, 30, false)); a->Release(); } if (!(k & 2)) b->Release(); l->Release();
    }
    printf("done\n"); TerminateProcess(GetCurrentProcess(), 0);
}
