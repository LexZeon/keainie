// SPDX-License-Identifier: MIT
// IDXGIResource1::CreateSubresourceSurface：把一张纹理里的某一层当成单独的一块画布。哪些纹理给、给出来的是什么、
// Direct2D 画上去落在哪一层。WinUI 3 的合成线程每画一帧都这样要一回。
#include <initguid.h>
#include <windows.h>
#include <d3d11_1.h>
#include <d2d1_1.h>
#include <dxgi1_2.h>
#include <stdio.h>
static ID3D11Device *dev; static ID3D11DeviceContext *ctx; static ID2D1DeviceContext *dc;
static int refs(IUnknown *u) { u->AddRef(); return u->Release(); }
static const char *yes(IUnknown *u, REFIID id) { IUnknown *p = 0; HRESULT hr = u->QueryInterface(id, (void **)&p); if (p) p->Release(); return SUCCEEDED(hr) ? "yes" : "no"; }
static void look(const char *what, ID3D11Resource *t, UINT many)
{
    IDXGIResource1 *r = 0; HRESULT hr = t ? t->QueryInterface(__uuidof(IDXGIResource1), (void **)&r) : E_FAIL; printf("%s: resource %08lx\n", what, hr); if (!r) return;
    for (UINT i = 0; i <= many; i++) { IDXGISurface2 *s = (IDXGISurface2 *)0x77; int before = refs(t); hr = r->CreateSubresourceSurface(i, &s); printf("  %u: %08lx", i, hr); if (FAILED(hr)) { printf(" %s\n", !s ? "null" : s == (void *)0x77 ? "untouched" : "?"); continue; }
        DXGI_SURFACE_DESC d; s->GetDesc(&d); printf(" %ux%u format %d x%u, holds the texture %d", d.Width, d.Height, d.Format, d.SampleDesc.Count, refs(t) > before);
        IUnknown *back = 0; UINT n = 99; hr = s->GetResource(__uuidof(ID3D11Resource), (void **)&back, &n); printf("; from %08lx %u %s", hr, n, back == t ? "it" : "another"); if (back) back->Release();
        IUnknown *a = 0, *b = 0; s->QueryInterface(__uuidof(IUnknown), (void **)&a); t->QueryInterface(__uuidof(IUnknown), (void **)&b); printf("; one object %d", a == b); a->Release(); b->Release();
        printf("; surface %s, surface1 %s, resource %s, texture %s, 11 resource %s, child %s", yes(s, __uuidof(IDXGISurface)), yes(s, __uuidof(IDXGISurface1)), yes(s, __uuidof(IDXGIResource)), yes(s, __uuidof(ID3D11Texture2D)), yes(s, __uuidof(ID3D11Resource)), yes(s, __uuidof(ID3D11DeviceChild)));
        IDXGISurface2 *again = 0; r->CreateSubresourceSurface(i, &again); printf("; again %s", again == s ? "the same" : "another"); if (again) again->Release();
        ID2D1Bitmap1 *bm = 0; hr = dc->CreateBitmapFromDxgiSurface(s, 0, &bm); printf("; bitmap %08lx", hr); if (bm) { D2D1_SIZE_U z = bm->GetPixelSize(); IDXGISurface *of = 0; hr = bm->GetSurface(&of); printf(" %ux%u options %x, its surface %08lx", z.width, z.height, bm->GetOptions(), hr); if (of) of->Release();
            if (bm->GetOptions() & D2D1_BITMAP_OPTIONS_TARGET) { dc->SetTarget(bm); dc->BeginDraw(); dc->Clear(D2D1::ColorF((i + 1) * .2f, 0, 1, 1)); hr = dc->EndDraw(); dc->SetTarget(0); printf(", drawn %08lx", hr); } bm->Release(); }
        int with = refs(t); int left = s->Release(); printf("; left %d, let go %d\n", left, refs(t) < with); }
    r->Release();
}
static ID3D11Texture2D *flat(UINT w, UINT h, UINT mips, UINT layers, DXGI_FORMAT f, D3D11_USAGE u, UINT bind, UINT cpu, UINT misc = 0, UINT samples = 1) { D3D11_TEXTURE2D_DESC d = {w, h, mips, layers, f, {samples, 0}, u, bind, cpu, misc}; ID3D11Texture2D *t = 0; HRESULT hr = dev->CreateTexture2D(&d, 0, &t); if (FAILED(hr)) printf("no texture %08lx\n", hr); return t; }
int main()
{
    setvbuf(stdout, 0, _IONBF, 0); D3D_FEATURE_LEVEL l; if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, &l, &ctx))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, &l, &ctx);
    IDXGIDevice *gx = 0; ID2D1Factory1 *f = 0; ID2D1Device *d2 = 0; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&gx); D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&f); f->CreateDevice(gx, &d2); d2->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
    const DXGI_FORMAT bgra = DXGI_FORMAT_B8G8R8A8_UNORM; const UINT rt = D3D11_BIND_RENDER_TARGET, sr = D3D11_BIND_SHADER_RESOURCE; ID3D11Texture2D *t, *many;
    look("one layer", t = flat(16, 8, 1, 1, bgra, D3D11_USAGE_DEFAULT, rt | sr, 0), 1); t->Release();
    look("layers and levels", many = flat(16, 8, 2, 2, bgra, D3D11_USAGE_DEFAULT, rt | sr, 0), 4);
    { D3D11_TEXTURE2D_DESC d; many->GetDesc(&d); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; ID3D11Texture2D *c = 0; dev->CreateTexture2D(&d, 0, &c); ctx->CopyResource(c, many); for (UINT i = 0; i < 4; i++) { D3D11_MAPPED_SUBRESOURCE m; if (SUCCEEDED(ctx->Map(c, i, D3D11_MAP_READ, 0, &m))) { printf("layer %u holds %08x\n", i, *(UINT *)m.pData); ctx->Unmap(c, i); } } c->Release(); many->Release(); }
    look("only drawn on", t = flat(16, 8, 1, 1, bgra, D3D11_USAGE_DEFAULT, rt, 0), 0); t->Release(); look("only read", t = flat(16, 8, 1, 1, bgra, D3D11_USAGE_DEFAULT, sr, 0), 0); t->Release();
    look("written by the processor", t = flat(16, 8, 1, 1, bgra, D3D11_USAGE_DYNAMIC, sr, D3D11_CPU_ACCESS_WRITE), 0); t->Release(); look("staging", t = flat(16, 8, 1, 1, bgra, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ), 0); t->Release();
    look("four samples", t = flat(16, 8, 1, 1, bgra, D3D11_USAGE_DEFAULT, rt, 0, 0, 4), 0); t->Release(); look("floats", t = flat(16, 8, 1, 1, DXGI_FORMAT_R16G16B16A16_FLOAT, D3D11_USAGE_DEFAULT, rt | sr, 0), 0); t->Release(); look("a cube", t = flat(8, 8, 1, 6, bgra, D3D11_USAGE_DEFAULT, rt | sr, 0, D3D11_RESOURCE_MISC_TEXTURECUBE), 0); t->Release(); look("depth", t = flat(16, 8, 1, 1, DXGI_FORMAT_D24_UNORM_S8_UINT, D3D11_USAGE_DEFAULT, D3D11_BIND_DEPTH_STENCIL, 0), 0); t->Release();
    { ID3D11Texture1D *a = 0; D3D11_TEXTURE1D_DESC d = {16, 1, 1, bgra, D3D11_USAGE_DEFAULT, rt | sr}; dev->CreateTexture1D(&d, 0, &a); look("a line", a, 0); ID3D11Texture3D *b = 0; D3D11_TEXTURE3D_DESC e = {16, 8, 2, 1, bgra, D3D11_USAGE_DEFAULT, rt | sr}; dev->CreateTexture3D(&e, 0, &b); look("a block", b, 0); b->Release(); b = 0; e.Depth = 1; dev->CreateTexture3D(&e, 0, &b); look("a flat block", b, 0); ID3D11Buffer *c = 0; D3D11_BUFFER_DESC g = {64, D3D11_USAGE_DEFAULT, D3D11_BIND_VERTEX_BUFFER}; dev->CreateBuffer(&g, 0, &c); look("a buffer", c, 0); }
    { IDXGIResource1 *r = 0; IDXGISurface2 *s = 0; t = flat(16, 8, 1, 1, bgra, D3D11_USAGE_DEFAULT, rt | sr, 0); t->QueryInterface(__uuidof(IDXGIResource1), (void **)&r); HRESULT hr; r->CreateSubresourceSurface(0, &s); r->Release(); t->Release(); DXGI_SURFACE_DESC d = {}; if (s) { hr = s->GetDesc(&d); printf("outlives the texture %08lx %ux%u, left %d\n", hr, d.Width, d.Height, (int)s->Release()); } }
    return 0;
}
