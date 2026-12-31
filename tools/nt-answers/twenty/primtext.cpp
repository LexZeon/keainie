// SPDX-License-Identifier: MIT
// 叠法（SetPrimitiveBlend）底下写字、用透明度画刷、拿一张图当遮罩：字缝里、遮罩是零的地方动不动底下的。
// 问的是字缝和笔画正中，不问边上，字体差一点也不要紧。
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <d2d1_1.h>
#include <dwrite.h>
#include <initializer_list>
#include <stdio.h>
#include <stdlib.h>
static ID3D11Device *dev; static ID3D11DeviceContext *imm; static ID2D1DeviceContext *dc; static ID3D11Texture2D *t, *s;
static DWORD at(int x, int y) { D3D11_MAPPED_SUBRESOURCE m = {}; imm->CopyResource(s, t); imm->Map(s, 0, D3D11_MAP_READ, 0, &m); DWORD v = ((DWORD *)((BYTE *)m.pData + y * m.RowPitch))[x]; imm->Unmap(s, 0); return v; }
static void colour(const char *n, DWORD v) { printf(" %s %d,%d,%d,%d", n, (int)(((v >> 24) + 3) / 8), (int)((((v >> 16) & 255) + 3) / 8), (int)((((v >> 8) & 255) + 3) / 8), (int)(((v & 255) + 3) / 8)); }
int main()
{
    setvbuf(stdout, 0, _IONBF, 0); if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm);
    IDXGIDevice *gx; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&gx); ID2D1Factory1 *f; D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&f); ID2D1Device *d2 = 0; f->CreateDevice(gx, &d2); d2->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
    D3D11_TEXTURE2D_DESC d = {256, 256, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE}; dev->CreateTexture2D(&d, 0, &t); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; dev->CreateTexture2D(&d, 0, &s);
    const D2D1_PIXEL_FORMAT bgra = {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}; IDXGISurface *u; t->QueryInterface(__uuidof(IDXGISurface), (void **)&u); D2D1_BITMAP_PROPERTIES1 p = {bgra, 96, 96, D2D1_BITMAP_OPTIONS_TARGET, 0}, q = {bgra, 96, 96, D2D1_BITMAP_OPTIONS_NONE, 0}; ID2D1Bitmap1 *b = 0, *mask = 0; dc->CreateBitmapFromDxgiSurface(u, &p, &b); dc->SetTarget(b);
    static DWORD px[32 * 32]; for (int i = 0; i < 1024; i++) px[i] = i % 32 < 10 ? 0 : i % 32 < 20 ? 0x80808080 : 0xffffffff; dc->CreateBitmap(D2D1::SizeU(32, 32), px, 128, &q, &mask); ID2D1BitmapBrush1 *veil; dc->CreateBitmapBrush(mask, &veil); static DWORD solid[32 * 32]; for (int i = 0; i < 1024; i++) solid[i] = 0x997a3d1f; ID2D1Bitmap1 *flat; dc->CreateBitmap(D2D1::SizeU(32, 32), solid, 128, &q, &flat); ID2D1BitmapBrush1 *paint; dc->CreateBitmapBrush(flat, &paint);
    const D2D1_COLOR_F back = {.2f, .6f, .8f, .8f}, ink_ = {.8f, .4f, .2f, .6f}; ID2D1SolidColorBrush *ink; dc->CreateSolidColorBrush(ink_, &ink); ID2D1RectangleGeometry *box; f->CreateRectangleGeometry(D2D1::RectF(0, 0, 32, 32), &box);
    IDWriteFactory *w; DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory), (IUnknown **)&w); static const float sizes[] = {30, 260};
    for (int blend = 0; blend < 5; blend++)
    {
        auto begin = [&] { dc->SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER); dc->BeginDraw(); dc->Clear(&back); dc->SetPrimitiveBlend((D2D1_PRIMITIVE_BLEND)blend); }; auto end = [&] { HRESULT hr = dc->EndDraw(); if (hr) printf(" end %08lx", hr); };
        printf("blend %d\n", blend);
        for (float size : sizes) for (int how = 1; how < 4; how++)
        {
            IDWriteTextFormat *form; w->CreateTextFormat(L"Arial", 0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, L"en-us", &form); begin(); dc->SetTextAntialiasMode((D2D1_TEXT_ANTIALIAS_MODE)how); dc->DrawText(L"H", 1, form, D2D1::RectF(0, 0, 250, 250), ink); end();
            int y = (int)(size * .3f), gap = (int)(size * .3f), stem = (int)(size * .12f); printf("  text %d, way %d:", (int)size, how); colour("gap", at(gap, y)); colour("stem", at(stem, y)); colour("far", at(255, 255)); printf("\n"); form->Release();
        }
        begin(); dc->FillGeometry(box, paint, veil); end(); printf("  through a brush:"); for (int x : {5, 15, 25, 40}) colour("", at(x, 10)); printf("\n");
        begin(); dc->SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED); dc->FillGeometry(box, paint, veil); end(); printf("  the same, hard edges:"); for (int x : {5, 15, 25, 40}) colour("", at(x, 10)); printf("\n");
        begin(); dc->FillOpacityMask(mask, ink, D2D1_OPACITY_MASK_CONTENT_GRAPHICS); end(); dc->SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); printf("  through a mask:"); for (int x : {5, 15, 25, 40}) colour("", at(x, 10)); printf("\n");
        begin(); dc->DrawBitmap(mask, D2D1::RectF(0, 0, 32, 32), .5f, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR); end(); printf("  half a picture:"); for (int x : {5, 15, 25, 40}) colour("", at(x, 10)); printf("\n");
    }
    printf("done\n"); return 0;
}
