// SPDX-License-Identifier: MIT
// 录下来的命令（ID2D1CommandList）里有 Clear、FillOpacityMask：放回去是盖掉还是叠上去、管多大一块、算多大范围。
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <d2d1_1.h>
#include <d2d1effects.h>
#include <initializer_list>
#include <stdio.h>
static ID3D11Device *dev; static ID3D11DeviceContext *imm; static ID2D1DeviceContext *dc; static ID3D11Texture2D *t, *s; static ID2D1Bitmap1 *b; static ID2D1SolidColorBrush *ink;
static void look(const char *n, HRESULT hr)
{
    D3D11_MAPPED_SUBRESOURCE m = {}; imm->CopyResource(s, t); imm->Map(s, 0, D3D11_MAP_READ, 0, &m); printf("%s: %08lx", n, hr);
    for (POINT p : {POINT{2, 2}, POINT{12, 12}, POINT{25, 25}, POINT{45, 45}, POINT{60, 60}}) { DWORD v = ((DWORD *)((BYTE *)m.pData + p.y * m.RowPitch))[p.x]; printf(" | %d,%d,%d,%d", (int)((v >> 24) + 3) / 8, (int)(((v >> 16) & 255) + 3) / 8, (int)(((v >> 8) & 255) + 3) / 8, (int)((v & 255) + 3) / 8); } printf("\n"); imm->Unmap(s, 0);
}
template<class F> static ID2D1CommandList *record(F f) { ID2D1CommandList *l; dc->CreateCommandList(&l); dc->SetTarget(l); dc->BeginDraw(); dc->SetTransform(D2D1::Matrix3x2F::Identity()); f(); HRESULT hr = dc->EndDraw(), c = l->Close(); if (hr || c) printf("  recording %08lx %08lx\n", hr, c); dc->SetTarget(b); return l; }
static void begin() { dc->SetTransform(D2D1::Matrix3x2F::Identity()); dc->SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER); dc->BeginDraw(); D2D1_COLOR_F blue = {0, 0, 1, 1}; dc->Clear(&blue); }
static void bounds(const char *n, ID2D1Image *i) { D2D1_RECT_F r = {}; HRESULT hr = dc->GetImageLocalBounds(i, &r); printf("  %s bounds %08lx %g %g %g %g\n", n, hr, r.left, r.top, r.right, r.bottom); }
int main()
{
    setvbuf(stdout, 0, _IONBF, 0); if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm);
    IDXGIDevice *gx; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&gx); ID2D1Factory1 *f; D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&f); ID2D1Device *d2 = 0; f->CreateDevice(gx, &d2); d2->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
    D3D11_TEXTURE2D_DESC d = {64, 64, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE}; dev->CreateTexture2D(&d, 0, &t); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; dev->CreateTexture2D(&d, 0, &s);
    const D2D1_PIXEL_FORMAT bgra = {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}; IDXGISurface *u; t->QueryInterface(__uuidof(IDXGISurface), (void **)&u); D2D1_BITMAP_PROPERTIES1 p = {bgra, 96, 96, D2D1_BITMAP_OPTIONS_TARGET, 0}, q = {bgra, 96, 96, D2D1_BITMAP_OPTIONS_NONE, 0}; dc->CreateBitmapFromDxgiSurface(u, &p, &b); dc->SetTarget(b);
    D2D1_COLOR_F green = {0, 1, 0, 1}, half = {1, 0, 0, .5f}, none = {}; dc->CreateSolidColorBrush(green, &ink); static DWORD px[256]; for (DWORD &v : px) v = 0x80808080; ID2D1Bitmap1 *mask; dc->CreateBitmap(D2D1::SizeU(16, 16), px, 64, &q, &mask);
    auto box = [&] { dc->FillRectangle(D2D1::RectF(20, 20, 30, 30), ink); };
    ID2D1CommandList *thin = record([&] { dc->Clear(&half); box(); }), *empty = record([&] { dc->Clear(&none); box(); }), *nil = record([&] { dc->Clear(NULL); box(); }), *late = record([&] { box(); dc->Clear(&half); }), *clipped = record([&] { dc->PushAxisAlignedClip(D2D1::RectF(10, 10, 40, 40), D2D1_ANTIALIAS_MODE_ALIASED); dc->Clear(&half); dc->PopAxisAlignedClip(); box(); });
    ID2D1CommandList *masked = record([&] { dc->SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED); dc->FillOpacityMask(mask, ink); dc->FillOpacityMask(mask, ink, D2D1::RectF(20, 20, 40, 40)); dc->SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); }), *layered = record([&] { D2D1_LAYER_PARAMETERS1 l = {D2D1::RectF(8, 8, 50, 50), 0, D2D1_ANTIALIAS_MODE_ALIASED, D2D1::Matrix3x2F::Identity(), .5f, 0, D2D1_LAYER_OPTIONS1_NONE}; dc->PushLayer(l, NULL); dc->Clear(&half); dc->PopLayer(); });
    struct { const char *n; ID2D1CommandList *l; } all[] = {{"half", thin}, {"empty", empty}, {"nil", nil}, {"cleared late", late}, {"clear in a clip", clipped}, {"masks", masked}, {"clear in a layer", layered}};
    for (auto &x : all)
    {
        begin(); bounds(x.n, x.l); dc->DrawImage(x.l); look(x.n, dc->EndDraw());
        begin(); dc->DrawImage(x.l, D2D1::Point2F(5, 5), D2D1::RectF(10, 10, 40, 40)); look("  a part of it", dc->EndDraw());
        begin(); dc->PushAxisAlignedClip(D2D1::RectF(0, 0, 30, 30), D2D1_ANTIALIAS_MODE_ALIASED); dc->DrawImage(x.l); dc->PopAxisAlignedClip(); look("  in a clip", dc->EndDraw());
        begin(); dc->SetTransform(D2D1::Matrix3x2F::Scale(.5f, .5f)); dc->DrawImage(x.l); look("  half the size", dc->EndDraw());
        begin(); dc->DrawImage(x.l, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_COPY); look("  copied over", dc->EndDraw());
        begin(); dc->DrawImage(x.l, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_DESTINATION_OVER); look("  put under", dc->EndDraw());
        ID2D1ImageBrush *ib; D2D1_IMAGE_BRUSH_PROPERTIES ip = {D2D1::RectF(0, 0, 64, 64), D2D1_EXTEND_MODE_CLAMP, D2D1_EXTEND_MODE_CLAMP, D2D1_INTERPOLATION_MODE_LINEAR}; HRESULT hr = dc->CreateImageBrush(x.l, &ip, 0, &ib); begin(); if (!hr) dc->FillRectangle(D2D1::RectF(0, 0, 50, 50), ib); look("  as a brush", hr ? hr : dc->EndDraw());
        ID2D1Effect *e; dc->CreateEffect(CLSID_D2D1Crop, &e); e->SetInput(0, x.l); e->SetValue(D2D1_CROP_PROP_RECT, D2D1::RectF(0, 0, 50, 50)); begin(); bounds("  cropped", (ID2D1Image *)0 ? 0 : [&] { ID2D1Image *o; e->GetOutput(&o); return o; }()); dc->DrawImage(e); look("  through an effect", dc->EndDraw());
    }
    printf("done\n"); return 0;
}
