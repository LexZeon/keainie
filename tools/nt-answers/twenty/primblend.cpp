// SPDX-License-Identifier: MIT
// ID2D1DeviceContext::SetPrimitiveBlend：五种把新画的和底下的合起来的办法。Learn 写了名字，没写透明的、软边的、
// 裁剪和层里、画图片时各是什么样；这里拿半透明的底、几种颜色逐种问。
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <d2d1_1.h>
#include <initializer_list>
#include <stdio.h>
static ID3D11Device *dev; static ID3D11DeviceContext *imm; static ID2D1Factory1 *factory; static ID2D1DeviceContext *dc; static ID3D11Texture2D *t, *s;
static DWORD at(int x, int y) { D3D11_MAPPED_SUBRESOURCE m = {}; imm->CopyResource(s, t); imm->Map(s, 0, D3D11_MAP_READ, 0, &m); DWORD v = ((DWORD *)((BYTE *)m.pData + y * m.RowPitch))[x]; imm->Unmap(s, 0); return v; }
static void colour(DWORD v) { printf(" %d,%d,%d,%d", (int)(((v >> 24) + 1) / 5), (int)((((v >> 16) & 255) + 1) / 5), (int)((((v >> 8) & 255) + 1) / 5), (int)(((v & 255) + 1) / 5)); } /* 五级一档，舍入差一级不算 */
int main()
{
    setvbuf(stdout, 0, _IONBF, 0); if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm);
    IDXGIDevice *gx; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&gx); D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&factory); ID2D1Device *d2 = 0; factory->CreateDevice(gx, &d2); d2->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
    D3D11_TEXTURE2D_DESC d = {32, 16, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE}; dev->CreateTexture2D(&d, 0, &t); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; dev->CreateTexture2D(&d, 0, &s);
    const D2D1_PIXEL_FORMAT bgra = {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}; IDXGISurface *u; t->QueryInterface(__uuidof(IDXGISurface), (void **)&u); D2D1_BITMAP_PROPERTIES1 p = {bgra, 96, 96, D2D1_BITMAP_OPTIONS_TARGET, 0}, q = {bgra, 96, 96, D2D1_BITMAP_OPTIONS_NONE, 0}; ID2D1Bitmap1 *b = 0, *pic = 0; dc->CreateBitmapFromDxgiSurface(u, &p, &b); dc->SetTarget(b);
    static DWORD px[8 * 8]; for (int i = 0; i < 64; i++) px[i] = i % 8 < 4 ? 0x99663300 : 0xff0080ff; dc->CreateBitmap(D2D1::SizeU(8, 8), px, 32, &q, &pic); const D2D1_COLOR_F back = {.2f, .6f, .8f, 1}, thin = {.2f, .6f, .8f, .6f}, inks[] = {{.8f, .4f, .2f, 1}, {.8f, .4f, .2f, .6f}, {.8f, .4f, .2f, 0}}; ID2D1SolidColorBrush *ink[3]; for (int i = 0; i < 3; i++) dc->CreateSolidColorBrush(inks[i], ink + i);
    printf("at first %d", dc->GetPrimitiveBlend()); for (int v : {4, 5, 77, -1, 0}) { dc->SetPrimitiveBlend((D2D1_PRIMITIVE_BLEND)v); printf(", %d gives %d", v, dc->GetPrimitiveBlend()); } printf(", state %08lx\n", dc->Flush());
    for (int blend = 0; blend < 5; blend++) for (int under = 0; under < 2; under++)
    {
        printf("blend %d, %s\n", blend, under ? "half clear below" : "solid below"); auto begin = [&] { dc->SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER); dc->BeginDraw(); dc->Clear(under ? &thin : &back); dc->SetPrimitiveBlend((D2D1_PRIMITIVE_BLEND)blend); }; auto end = [&](const char *what) { HRESULT hr = dc->EndDraw(); if (hr) printf("  %s %08lx\n", what, hr); else printf("  %s:", what); };
        begin(); for (int i = 0; i < 3; i++) dc->FillRectangle(D2D1::RectF(i * 8.f, 0, i * 8.f + 8, 8), ink[i]); end("filled"); for (int i = 0; i < 3; i++) colour(at(i * 8 + 4, 4)); colour(at(28, 4)); printf("\n");
        begin(); dc->FillRectangle(D2D1::RectF(4.25f, 4.25f, 12.25f, 12.25f), ink[0]); end("soft edge"); colour(at(4, 8)); colour(at(8, 8)); colour(at(12, 8)); colour(at(3, 8)); colour(at(13, 8)); printf("\n");
        begin(); dc->SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED); dc->FillRectangle(D2D1::RectF(4.4f, 4.4f, 12.4f, 12.4f), ink[1]); dc->SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); end("hard edge"); colour(at(4, 8)); colour(at(8, 8)); colour(at(12, 8)); printf("\n");
        begin(); dc->DrawBitmap(pic, D2D1::RectF(4, 4, 12, 12), 1, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR); dc->DrawBitmap(pic, D2D1::RectF(16, 4, 24, 12), .8f, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR); end("a picture"); for (int x : {5, 10, 17, 22}) colour(at(x, 8)); printf("\n");
        begin(); dc->DrawImage(pic, D2D1::Point2F(4, 4), D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_COMPOSITE_MODE_SOURCE_OVER); end("an image"); for (int x : {5, 10}) colour(at(x, 8)); printf("\n");
        begin(); dc->PushAxisAlignedClip(D2D1::RectF(0, 0, 8, 16), D2D1_ANTIALIAS_MODE_ALIASED); dc->FillRectangle(D2D1::RectF(0, 0, 32, 16), ink[1]); dc->PopAxisAlignedClip(); end("clipped"); colour(at(4, 8)); colour(at(12, 8)); printf("\n");
        begin(); D2D1_LAYER_PARAMETERS1 l = D2D1::LayerParameters1(D2D1::RectF(0, 0, 16, 16), 0, D2D1_ANTIALIAS_MODE_ALIASED, D2D1::IdentityMatrix(), .6f); dc->PushLayer(&l, 0); dc->FillRectangle(D2D1::RectF(0, 0, 8, 16), ink[0]); dc->PopLayer(); end("in a layer"); colour(at(4, 8)); colour(at(12, 8)); colour(at(24, 8)); printf("\n");
        begin(); dc->DrawLine(D2D1::Point2F(2, 8), D2D1::Point2F(30, 8), ink[0], 4); dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(24, 8), 6, 6), ink[1]); end("a line and an ellipse"); colour(at(8, 8)); colour(at(24, 4)); colour(at(24, 12)); printf("\n");
        begin(); D2D1_COLOR_F z = inks[1]; dc->Clear(&z); end("cleared"); colour(at(4, 8)); printf("\n");
    }
    printf("done\n"); return 0;
}
