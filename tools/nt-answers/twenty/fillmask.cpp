// SPDX-License-Identifier: MIT
// ID2D1RenderTarget::FillOpacityMask：拿一张图的透明度当遮罩填色。两个矩形不给各是什么意思、放大时怎么取、画刷照谁的位置、
// 哪些遮罩收、参数不对答什么。
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <d2d1_1.h>
#include <initializer_list>
#include <stdio.h>
static ID3D11Device *dev; static ID3D11DeviceContext *imm; static ID2D1DeviceContext *dc; static ID3D11Texture2D *t, *s; static ID2D1Brush *where;
static void look(const char *n, HRESULT hr)
{
    D3D11_MAPPED_SUBRESOURCE m = {}; imm->CopyResource(s, t); imm->Map(s, 0, D3D11_MAP_READ, 0, &m); printf("%s: %08lx", n, hr); bool any = false;
    for (int y : {2, 6, 14, 22, 30}) { const DWORD *r = (DWORD *)((BYTE *)m.pData + y * m.RowPitch); int left = 64; while (left && !(r[left - 1] >> 24)) left--; if (!left) continue; any = true; printf(" | row %d", y); for (int x = 0; x < left;) { int a = ((r[x] >> 24) + 3) / 8, k = x; while (k < left && ((r[k] >> 24) + 3) / 8 == a) k++; printf(" %dx%d", a, k - x); x = k; } printf(" ends in %d,%d", (int)(((r[left - 1] >> 16) & 255) + 2) / 4, (int)(((r[left - 1] >> 8) & 255) + 2) / 4); }
    printf("%s\n", any ? "" : " nothing"); imm->Unmap(s, 0);
}
static ID2D1Bitmap1 *mask(DXGI_FORMAT f, D2D1_ALPHA_MODE a, float dpi = 96)
{
    static DWORD px[16 * 8]; static BYTE b[16 * 8]; for (int i = 0; i < 128; i++) { int x = i % 16, y = i / 16; b[i] = y >= 4 ? 255 : x < 4 ? 0 : x < 8 ? 64 : x < 12 ? 128 : 255; px[i] = b[i] * 0x01010101u; }
    D2D1_BITMAP_PROPERTIES1 p = {{f, a}, dpi, dpi, D2D1_BITMAP_OPTIONS_NONE, 0}; ID2D1Bitmap1 *m = 0; HRESULT hr = dc->CreateBitmap(D2D1::SizeU(16, 8), f == DXGI_FORMAT_A8_UNORM ? (void *)b : px, f == DXGI_FORMAT_A8_UNORM ? 16 : 64, &p, &m); if (hr) printf("mask %08lx\n", hr); return m;
}
static void begin(D2D1_MATRIX_3X2_F m = D2D1::Matrix3x2F::Identity()) { dc->BeginDraw(); dc->SetTransform(D2D1::Matrix3x2F::Identity()); dc->SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED); D2D1_COLOR_F none = {}; dc->Clear(&none); dc->SetTransform(m); }
static void fill(const char *n, ID2D1Bitmap *m, const D2D1_RECT_F *to, const D2D1_RECT_F *from, D2D1_MATRIX_3X2_F by = D2D1::Matrix3x2F::Identity()) { begin(by); dc->FillOpacityMask(m, where, to, from); look(n, dc->EndDraw()); }
int main()
{
    setvbuf(stdout, 0, _IONBF, 0); if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm);
    IDXGIDevice *gx; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&gx); ID2D1Factory1 *f; D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&f); ID2D1Device *d2 = 0; f->CreateDevice(gx, &d2); d2->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
    D3D11_TEXTURE2D_DESC d = {64, 64, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE}; dev->CreateTexture2D(&d, 0, &t); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; dev->CreateTexture2D(&d, 0, &s);
    const D2D1_PIXEL_FORMAT bgra = {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}; IDXGISurface *u; t->QueryInterface(__uuidof(IDXGISurface), (void **)&u); D2D1_BITMAP_PROPERTIES1 p = {bgra, 96, 96, D2D1_BITMAP_OPTIONS_TARGET, 0}, q = {bgra, 96, 96, D2D1_BITMAP_OPTIONS_NONE, 0}; ID2D1Bitmap1 *b = 0, *map = 0; dc->CreateBitmapFromDxgiSurface(u, &p, &b); dc->SetTarget(b);
    static DWORD px[64 * 64]; for (int i = 0; i < 4096; i++) px[i] = 0xff000000 | (i % 64 * 4) << 16 | (i / 64 * 4) << 8; dc->CreateBitmap(D2D1::SizeU(64, 64), px, 256, &q, &map); ID2D1BitmapBrush1 *w; D2D1_BITMAP_BRUSH_PROPERTIES1 near_ = {D2D1_EXTEND_MODE_CLAMP, D2D1_EXTEND_MODE_CLAMP, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR}; dc->CreateBitmapBrush(map, &near_, 0, &w); where = w;
    ID2D1Bitmap1 *m = mask(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED), *a8 = mask(DXGI_FORMAT_A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED), *flat = mask(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE), *fine = mask(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED, 192);
    D2D1_RECT_F twice = {20, 10, 52, 26}, right = {8, 0, 16, 8}, back = {52, 26, 20, 10}, none = {20, 10, 20, 26}, over = {-4, -4, 20, 12}, half = {4.5f, 2.5f, 20.5f, 10.5f}, less = {20, 10, 28, 14};
    fill("neither", m, 0, 0); fill("to twice the size", m, &twice, 0); fill("from the right half", m, 0, &right); fill("both", m, &twice, &right); fill("to a smaller place", m, &less, 0); fill("half a pixel off", m, &half, 0);
    fill("to backwards", m, &twice, &back); fill("backwards", m, &back, 0); fill("to nothing", m, &none, 0); fill("from nothing", m, &twice, &none); fill("from past the edges", m, &twice, &over); fill("moved and doubled", m, 0, 0, D2D1::Matrix3x2F(2, 0, 0, 2, 6, 10)); fill("leaning", m, &twice, 0, D2D1::Matrix3x2F(1, 0, .5f, 1, 0, 0));
    fill("alpha only", a8, 0, 0); fill("no alpha", flat, 0, 0); fill("192 dpi", fine, 0, 0); fill("192 dpi, right half", fine, 0, &right);
    where->SetOpacity(.5f); fill("half a brush", m, 0, 0); where->SetOpacity(1); where->SetTransform(D2D1::Matrix3x2F::Translation(10, 5)); fill("brush moved", m, &twice, 0); where->SetTransform(D2D1::Matrix3x2F::Identity());
    for (int c : {0, 1, 2, 3, 77}) { char n[32]; sprintf(n, "content %d", c); begin(); ((ID2D1RenderTarget *)dc)->FillOpacityMask(m, where, (D2D1_OPACITY_MASK_CONTENT)c, &twice, 0); look(n, dc->EndDraw()); }
    begin(); dc->SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); dc->FillOpacityMask(m, where, &twice, 0); look("soft edges", dc->EndDraw());
    begin(); dc->PushAxisAlignedClip(D2D1::RectF(0, 0, 30, 20), D2D1_ANTIALIAS_MODE_ALIASED); dc->FillOpacityMask(m, where, &twice, 0); dc->PopAxisAlignedClip(); look("clipped", dc->EndDraw());
    ID2D1CommandList *l; dc->CreateCommandList(&l); dc->SetTarget(l); begin(); dc->FillOpacityMask(m, where, &twice, &right); HRESULT hr = dc->EndDraw(); l->Close(); dc->SetTarget(b); begin(); dc->DrawImage(l); look("recorded", hr ? hr : dc->EndDraw());
    ID2D1BitmapRenderTarget *other; dc->CreateCompatibleRenderTarget(D2D1::SizeF(16, 8), &other); other->BeginDraw(); D2D1_COLOR_F thin = {0, 0, 0, .5f}; other->Clear(&thin); other->EndDraw(); ID2D1Bitmap *drawn; other->GetBitmap(&drawn); fill("one drawn here", drawn, 0, 0);
    printf("done\n"); return 0;
}
