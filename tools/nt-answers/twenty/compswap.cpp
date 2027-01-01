/* SPDX-License-Identifier: LGPL-2.1-or-later
 * 给合成器开的画布（CreateSwapChainForComposition）和给窗口开的画布（ForHwnd）：认哪几代接口、什么参数开得成、
 * 每个问和改的调用怎么答、改大小、交画面、等一帧的句柄。段名前面带 w 的是给窗口开的。 */
#define COBJMACROS
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>
#include <d3d11.h>
#include <dxgi1_6.h>
#include <d2d1_1.h>
#include <dcomp.h>

static ID3D11Device *dev; static ID3D11DeviceContext *ctx; static IDXGIFactory2 *fac; static IDXGIOutput *screen; static HWND win; static int windowed;
static const DXGI_SWAP_CHAIN_DESC1 plain = {64, 48, DXGI_FORMAT_B8G8R8A8_UNORM, FALSE, {1, 0}, DXGI_USAGE_RENDER_TARGET_OUTPUT, 2, DXGI_SCALING_STRETCH, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_ALPHA_MODE_PREMULTIPLIED, 0};

static DWORD WINAPI dog(void *) { Sleep(25000); printf("stuck here\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0; }
static HRESULT make(const DXGI_SWAP_CHAIN_DESC1 *d, IDXGISwapChain1 **out)
{
    *out = NULL;
    return windowed ? fac->CreateSwapChainForHwnd(dev, win, d, NULL, NULL, out) : fac->CreateSwapChainForComposition(dev, d, NULL, out);
}
static void drop(IUnknown *u) { if (u) u->Release(); ctx->ClearState(); ctx->Flush(); }
static void desc(IDXGISwapChain1 *c)
{
    DXGI_SWAP_CHAIN_DESC1 d; memset(&d, 0xcc, sizeof d); HRESULT hr = c->GetDesc1(&d);
    printf(" desc %08lx %ux%u fmt %d stereo %d ms %u/%u use %x n %u scale %d fx %d alpha %d flags %x\n", hr, d.Width, d.Height, d.Format, d.Stereo, d.SampleDesc.Count, d.SampleDesc.Quality, (unsigned)d.BufferUsage, d.BufferCount, d.Scaling, d.SwapEffect, d.AlphaMode, d.Flags);
}
static IDXGISwapChain1 *one(UINT n = 2, UINT flags = 0, DXGI_SWAP_EFFECT fx = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL)
{
    DXGI_SWAP_CHAIN_DESC1 d = plain; d.BufferCount = n; d.Flags = flags; d.SwapEffect = fx; if (windowed) d.AlphaMode = DXGI_ALPHA_MODE_IGNORE;
    IDXGISwapChain1 *c; HRESULT hr = make(&d, &c); if (FAILED(hr)) printf("no chain %08lx\n", hr); return c;
}

static void who()
{
    IDXGISwapChain1 *c = one(); if (!c) return;
    struct { const char *n; const IID *i; } k[] = {{"unknown", &__uuidof(IUnknown)}, {"object", &__uuidof(IDXGIObject)}, {"sub object", &__uuidof(IDXGIDeviceSubObject)}, {"chain", &__uuidof(IDXGISwapChain)}, {"chain1", &__uuidof(IDXGISwapChain1)},
        {"chain2", &__uuidof(IDXGISwapChain2)}, {"chain3", &__uuidof(IDXGISwapChain3)}, {"chain4", &__uuidof(IDXGISwapChain4)}, {"media", &__uuidof(IDXGISwapChainMedia)}, {"decode", &__uuidof(IDXGIDecodeSwapChain)}, {"factory", &__uuidof(IDXGIFactory)}, {"surface", &__uuidof(IDXGISurface)}};
    for (auto &x : k) { IUnknown *u = NULL; HRESULT hr = c->QueryInterface(*x.i, (void **)&u); printf("%s %08lx same %d\n", x.n, hr, u && (void *)u == (void *)c); if (u) u->Release(); }
    IDXGIDevice *d = NULL; HRESULT hr = c->GetDevice(__uuidof(IDXGIDevice), (void **)&d); printf("device %08lx\n", hr); if (d) d->Release();
    ID3D11Device *e = NULL; hr = c->GetDevice(__uuidof(ID3D11Device), (void **)&e); printf("d3d11 device %08lx same %d\n", hr, e == dev); if (e) e->Release();
    IDXGIFactory4 *f = NULL; hr = c->GetParent(__uuidof(IDXGIFactory4), (void **)&f); printf("parent %08lx\n", hr); if (f) f->Release();
    printf("release %lu\n", c->Release());
}
static void tried(const char *what, int v, const DXGI_SWAP_CHAIN_DESC1 *d)
{
    IDXGISwapChain1 *c; HRESULT hr = make(d, &c); printf("%s %x: %08lx", what, v, hr); if (c) desc(c); else printf("\n"); drop(c);
}
static void makes()
{
    DXGI_SWAP_CHAIN_DESC1 d; DXGI_SWAP_CHAIN_DESC1 p = plain; if (windowed) p.AlphaMode = DXGI_ALPHA_MODE_IGNORE;
    for (UINT n : {0u, 1u, 2u, 3u, 16u, 17u}) { d = p; d.BufferCount = n; tried("buffers", n, &d); }
    for (int f : {0, 1, 3, 4}) { d = p; d.SwapEffect = (DXGI_SWAP_EFFECT)f; tried("effect", f, &d); }
    for (int f : {0, 1, 2, 3}) { d = p; d.Scaling = (DXGI_SCALING)f; tried("scaling", f, &d); }
    for (int f : {0, 1, 2, 3, 4}) { d = p; d.AlphaMode = (DXGI_ALPHA_MODE)f; tried("alpha", f, &d); }
    for (int f : {0, 2, 10, 24, 28, 29, 87, 88, 90, 91, 61, 85}) { d = p; d.Format = (DXGI_FORMAT)f; tried("format", f, &d); }
    for (UINT f = 1; f <= 0x1000; f <<= 1) if (f != 8 && f != 0x400) { d = p; d.Flags = f; tried("flag", f, &d); }
    for (UINT f : {0u, 0x10u, 0x20u, 0x30u, 0x40u, 0x70u, 0x100u, 0x200u, 0x400u}) { d = p; d.BufferUsage = f; tried("usage", f, &d); }
    d = p; d.SampleDesc.Count = 4; tried("samples", 4, &d); d = p; d.SampleDesc.Count = 0; tried("samples", 0, &d); d = p; d.SampleDesc.Quality = 1; tried("quality", 1, &d);
    d = p; d.Stereo = TRUE; tried("stereo", 1, &d);
    d = p; d.Width = 0; tried("no width", 0, &d); d = p; d.Height = 0; tried("no height", 0, &d); d = p; d.Width = d.Height = 0; tried("no size", 0, &d);
    d = p; d.Width = 16384; d.Height = 1; tried("wide", 1, &d); d = p; d.Width = 16385; d.Height = 1; tried("too wide", 1, &d);
    if (!windowed) {
        IDXGISwapChain1 *c = (IDXGISwapChain1 *)1; HRESULT hr = fac->CreateSwapChainForComposition(dev, NULL, NULL, &c); printf("no desc %08lx %d\n", hr, c == NULL);
        c = (IDXGISwapChain1 *)1; hr = fac->CreateSwapChainForComposition(NULL, &plain, NULL, &c); printf("no device %08lx %d\n", hr, c == NULL);
        hr = fac->CreateSwapChainForComposition(dev, &plain, NULL, NULL); printf("no out %08lx\n", hr);
        c = (IDXGISwapChain1 *)1; hr = fac->CreateSwapChainForComposition(ctx, &plain, NULL, &c); printf("not a device %08lx %d\n", hr, c == NULL);
        if (screen) { c = NULL; hr = fac->CreateSwapChainForComposition(dev, &plain, screen, &c); printf("one screen %08lx\n", hr); if (c) { IDXGIOutput *o = NULL; hr = c->GetRestrictToOutput(&o); printf("restricted to %08lx %d\n", hr, o != NULL); if (o) o->Release(); drop(c); } }
    }
}
static void asks()
{
    for (UINT flags : {0u, 0x40u}) {
        IDXGISwapChain1 *c = one(2, flags); if (!c) continue; IDXGISwapChain4 *s = NULL; HRESULT hr = c->QueryInterface(__uuidof(IDXGISwapChain4), (void **)&s); printf("flags %x newest %08lx\n", flags, hr); desc(c);
        DXGI_SWAP_CHAIN_DESC o; memset(&o, 0xcc, sizeof o); hr = c->GetDesc(&o); printf("old desc %08lx %ux%u rate %u/%u fmt %d line %d scale %d ms %u use %x n %u win %d in %d fx %d flags %x\n", hr, o.BufferDesc.Width, o.BufferDesc.Height, o.BufferDesc.RefreshRate.Numerator, o.BufferDesc.RefreshRate.Denominator, o.BufferDesc.Format, o.BufferDesc.ScanlineOrdering, o.BufferDesc.Scaling, o.SampleDesc.Count, (unsigned)o.BufferUsage, o.BufferCount, o.OutputWindow == win ? 1 : o.OutputWindow ? 2 : 0, o.Windowed, o.SwapEffect, o.Flags);
        printf("null desc %08lx %08lx\n", c->GetDesc(NULL), c->GetDesc1(NULL));
        HWND h = (HWND)1; hr = c->GetHwnd(&h); printf("hwnd %08lx %d null %08lx\n", hr, h == win ? 1 : h ? 2 : 0, c->GetHwnd(NULL));
        void *v = (void *)1; hr = c->GetCoreWindow(__uuidof(IUnknown), &v); printf("core window %08lx %d\n", hr, v == NULL);
        IDXGIOutput *out = (IDXGIOutput *)1; hr = c->GetContainingOutput(&out); printf("containing %08lx %d null %08lx\n", hr, out == NULL, c->GetContainingOutput(NULL)); if (out && out != (IDXGIOutput *)1) out->Release();
        BOOL full = 7; out = (IDXGIOutput *)1; hr = c->GetFullscreenState(&full, &out); printf("full state %08lx %d %d nulls %08lx\n", hr, full, out == NULL, c->GetFullscreenState(NULL, NULL)); if (out && out != (IDXGIOutput *)1) out->Release();
        DXGI_SWAP_CHAIN_FULLSCREEN_DESC fd; memset(&fd, 0xcc, sizeof fd); hr = c->GetFullscreenDesc(&fd); printf("full desc %08lx %u/%u %d %d %d null %08lx\n", hr, fd.RefreshRate.Numerator, fd.RefreshRate.Denominator, fd.ScanlineOrdering, fd.Scaling, fd.Windowed, c->GetFullscreenDesc(NULL));
        if (!windowed) { printf("full screen %08lx off %08lx\n", c->SetFullscreenState(TRUE, NULL), c->SetFullscreenState(FALSE, NULL)); DXGI_MODE_DESC m = {}; m.Width = 100; m.Height = 100; printf("target %08lx null %08lx\n", c->ResizeTarget(&m), c->ResizeTarget(NULL)); }
        UINT n = 77; hr = c->GetLastPresentCount(&n); printf("count %08lx %u null %08lx\n", hr, n, c->GetLastPresentCount(NULL));
        DXGI_FRAME_STATISTICS st; memset(&st, 0xcc, sizeof st); hr = c->GetFrameStatistics(&st); printf("statistics %08lx %x null %08lx\n", hr, st.PresentCount, c->GetFrameStatistics(NULL));
        printf("mono %d\n", c->IsTemporaryMonoSupported());
        out = (IDXGIOutput *)1; hr = c->GetRestrictToOutput(&out); printf("restricted %08lx %d null %08lx\n", hr, out == NULL, c->GetRestrictToOutput(NULL)); if (out && out != (IDXGIOutput *)1) out->Release();
        DXGI_RGBA q = {9, 9, 9, 9}; hr = c->GetBackgroundColor(&q); printf("background %08lx %.2f %.2f %.2f %.2f null %08lx\n", hr, q.r, q.g, q.b, q.a, c->GetBackgroundColor(NULL));
        DXGI_RGBA z = {0.25f, 0.5f, 0.75f, 1}; hr = c->SetBackgroundColor(&z); HRESULT h2 = c->GetBackgroundColor(&q); printf("set background %08lx then %08lx %.2f %.2f %.2f %.2f null %08lx\n", hr, h2, q.r, q.g, q.b, q.a, c->SetBackgroundColor(NULL));
        DXGI_MODE_ROTATION r = (DXGI_MODE_ROTATION)9; hr = c->GetRotation(&r); printf("rotation %08lx %d null %08lx\n", hr, r, c->GetRotation(NULL));
        for (int i = 0; i <= 5; i++) { hr = c->SetRotation((DXGI_MODE_ROTATION)i); r = (DXGI_MODE_ROTATION)9; h2 = c->GetRotation(&r); printf("rotate %d %08lx then %08lx %d\n", i, hr, h2, r); }
        for (UINT i : {0u, 1u, 2u}) { ID3D11Texture2D *t = NULL; hr = c->GetBuffer(i, __uuidof(ID3D11Texture2D), (void **)&t); printf("buffer %u %08lx", i, hr); if (t) { D3D11_TEXTURE2D_DESC d; t->GetDesc(&d); printf(" %ux%u mips %u arr %u fmt %d use %d bind %x cpu %x misc %x", d.Width, d.Height, d.MipLevels, d.ArraySize, d.Format, d.Usage, d.BindFlags, d.CPUAccessFlags, d.MiscFlags); t->Release(); } printf("\n"); }
        IDXGISurface *su = NULL; hr = c->GetBuffer(0, __uuidof(IDXGISurface), (void **)&su); printf("surface %08lx\n", hr); if (su) su->Release();
        if (s) {
            UINT a = 7, b = 7; hr = s->GetSourceSize(&a, &b); printf("source %08lx %u %u\n", hr, a, b); a = b = 7; hr = s->GetSourceSize(NULL, &b); h2 = s->GetSourceSize(&a, NULL); printf("source half null %08lx %u %08lx %u\n", hr, b, h2, a);
            a = 7; hr = s->GetMaximumFrameLatency(&a); printf("latency %08lx %u\n", hr, a); printf("latency null %08lx\n", s->GetMaximumFrameLatency(NULL));
            HANDLE w = s->GetFrameLatencyWaitableObject(); HANDLE w2 = s->GetFrameLatencyWaitableObject(); printf("waitable %d again %d same %d\n", w != NULL, w2 != NULL, w == w2);
            DXGI_MATRIX_3X2_F m = {9, 9, 9, 9, 9, 9}; hr = s->GetMatrixTransform(&m); printf("matrix %08lx %g %g %g %g %g %g null %08lx\n", hr, m._11, m._12, m._21, m._22, m._31, m._32, s->GetMatrixTransform(NULL));
            printf("index %u\n", s->GetCurrentBackBufferIndex());
        }
        if (s) s->Release(); drop(c);
    }
}
static void sets()
{
    for (UINT flags : {0u, 0x40u}) {
        IDXGISwapChain1 *c = one(2, flags); if (!c) continue; IDXGISwapChain4 *s = NULL; c->QueryInterface(__uuidof(IDXGISwapChain4), (void **)&s); printf("flags %x\n", flags); if (!s) { drop(c); continue; } HRESULT hr, h2;
        struct { UINT w, h; } z[] = {{64, 48}, {32, 24}, {1, 1}, {0, 24}, {32, 0}, {0, 0}, {65, 48}, {64, 49}, {10, 48}};
        for (auto &x : z) { UINT a = 7, b = 7; hr = s->SetSourceSize(x.w, x.h); h2 = s->GetSourceSize(&a, &b); printf("source %ux%u %08lx then %08lx %ux%u", x.w, x.h, hr, h2, a, b); DXGI_SWAP_CHAIN_DESC1 d; s->GetDesc1(&d); printf(" desc %ux%u\n", d.Width, d.Height); }
        for (UINT l : {1u, 2u, 3u, 16u, 17u, 0u, 1000u}) { UINT a = 77; hr = s->SetMaximumFrameLatency(l); h2 = s->GetMaximumFrameLatency(&a); printf("latency %u %08lx then %08lx %u\n", l, hr, h2, a); }
        float nan = 0; nan = nan / nan; float big = 3e38f; big *= 10;
        DXGI_MATRIX_3X2_F t[] = {{1, 0, 0, 1, 0, 0}, {0.5f, 0, 0, 0.5f, 0, 0}, {2, 0, 0, 2, 10, -20}, {0.5f, 0, 0, 2, 3, 4}, {0, 1, -1, 0, 0, 0}, {1, 0.1f, 0, 1, 0, 0}, {1, 0, 0.1f, 1, 0, 0}, {-1, 0, 0, 1, 0, 0}, {1, 0, 0, -1, 0, 0}, {0, 0, 0, 0, 0, 0}, {1, 0, 0, 0, 0, 0}, {nan, 0, 0, 1, 0, 0}, {1, 0, 0, 1, nan, 0}, {1, 0, 0, 1, big, 0}, {big, 0, 0, 1, 0, 0}, {1, 0, 0, 1, 0.5f, 0.25f}};
        int i = 0; for (auto &m : t) { DXGI_MATRIX_3X2_F g = {9, 9, 9, 9, 9, 9}; hr = s->SetMatrixTransform(&m); h2 = s->GetMatrixTransform(&g); printf("matrix %d %08lx then %08lx %d %d %d %d %d %d\n", i++, hr, h2, g._11 != g._11 ? -99 : (int)(g._11 * 4), (int)(g._12 * 4), (int)(g._21 * 4), (int)(g._22 * 4), g._31 != g._31 ? -99 : g._31 > 1e9f ? 99 : (int)(g._31 * 4), (int)(g._32 * 4)); }
        printf("matrix null %08lx\n", s->SetMatrixTransform(NULL));
        for (int k : {0, 1, 2, 5, 7, 12, 14, 17, 20, 24, 99}) { UINT u = 77; hr = s->CheckColorSpaceSupport((DXGI_COLOR_SPACE_TYPE)k, &u); h2 = s->SetColorSpace1((DXGI_COLOR_SPACE_TYPE)k); printf("colours %d %08lx %u set %08lx\n", k, hr, u, h2); }
        printf("colours null %08lx\n", s->CheckColorSpaceSupport((DXGI_COLOR_SPACE_TYPE)0, NULL));
        DXGI_HDR_METADATA_HDR10 m = {}; printf("hdr none %08lx none+size %08lx ten %08lx short %08lx null %08lx plus %08lx odd %08lx\n", s->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_NONE, 0, NULL), s->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_NONE, 4, &m), s->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_HDR10, sizeof m, &m), s->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_HDR10, 4, &m), s->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_HDR10, sizeof m, NULL), s->SetHDRMetaData(DXGI_HDR_METADATA_TYPE_HDR10PLUS, sizeof m, &m), s->SetHDRMetaData((DXGI_HDR_METADATA_TYPE)9, sizeof m, &m));
        s->Release(); drop(c);
    }
}
static void sizes()
{
    struct { const char *n; UINT c, w, h; int f; UINT flags; } t[] = {{"same", 0, 0, 0, 0, 0}, {"bigger", 0, 100, 80, 0, 0}, {"three", 3, 100, 80, 0, 0}, {"one", 1, 100, 80, 0, 0}, {"seventeen", 17, 100, 80, 0, 0}, {"rgba", 0, 50, 40, 28, 0}, {"srgb", 0, 50, 40, 91, 0}, {"float", 0, 50, 40, 10, 0}, {"bad format", 0, 50, 40, 61, 0}, {"no width", 0, 0, 40, 0, 0}, {"no height", 0, 50, 0, 0, 0}, {"wide", 0, 16385, 1, 0, 0}, {"waitable", 0, 50, 40, 0, 0x40}, {"tearing", 0, 50, 40, 0, 0x800}, {"gdi", 0, 50, 40, 0, 4}, {"mode switch", 0, 50, 40, 0, 2}, {"back", 2, 64, 48, 87, 0}};
    for (UINT flags : {0u, 0x40u}) {
        IDXGISwapChain1 *c = one(2, flags); if (!c) continue; printf("flags %x\n", flags); IDXGISwapChain3 *s = NULL; c->QueryInterface(__uuidof(IDXGISwapChain3), (void **)&s);
        for (auto &x : t) { HRESULT hr = c->ResizeBuffers(x.c, x.w, x.h, (DXGI_FORMAT)x.f, x.flags); printf("%s %08lx", x.n, hr); desc(c); }
        ID3D11Texture2D *b = NULL; c->GetBuffer(0, __uuidof(ID3D11Texture2D), (void **)&b); HRESULT hr = c->ResizeBuffers(0, 30, 30, DXGI_FORMAT_UNKNOWN, flags); printf("held %08lx", hr); desc(c); if (b) b->Release(); ctx->ClearState(); ctx->Flush(); hr = c->ResizeBuffers(0, 30, 30, DXGI_FORMAT_UNKNOWN, flags); printf("let go %08lx", hr); desc(c);
        if (s) {
            s->SetSourceSize(20, 20); UINT a = 0, e = 0; s->GetSourceSize(&a, &e); printf("source %ux%u", a, e); hr = s->ResizeBuffers(0, 40, 40, DXGI_FORMAT_UNKNOWN, flags); s->GetSourceSize(&a, &e); printf(" after resize %08lx %ux%u\n", hr, a, e);
            DXGI_MATRIX_3X2_F m = {2, 0, 0, 2, 0, 0}; s->SetMatrixTransform(&m); hr = s->ResizeBuffers(0, 44, 44, DXGI_FORMAT_UNKNOWN, flags); s->GetMatrixTransform(&m); printf("matrix after resize %08lx %g\n", hr, m._11);
            IUnknown *q[2] = {dev, dev}; UINT nodes[2] = {1, 1}; hr = s->ResizeBuffers1(2, 20, 20, DXGI_FORMAT_UNKNOWN, flags, nodes, q); printf("resize1 %08lx", hr); desc(c); hr = s->ResizeBuffers1(0, 24, 24, DXGI_FORMAT_UNKNOWN, flags, NULL, NULL); printf("resize1 nulls %08lx", hr); desc(c); s->Release();
        }
        drop(c);
    }
}
static void paint(IDXGISwapChain1 *c, float r)
{
    ID3D11Texture2D *t = NULL; ID3D11RenderTargetView *v = NULL; c->GetBuffer(0, __uuidof(ID3D11Texture2D), (void **)&t); if (!t) return; dev->CreateRenderTargetView(t, NULL, &v); float k[4] = {r, 0, 0, 1}; if (v) { ctx->ClearRenderTargetView(v, k); v->Release(); } t->Release();
}
static int holds(IDXGISwapChain1 *c, UINT i)
{
    ID3D11Texture2D *t = NULL, *s = NULL; c->GetBuffer(i, __uuidof(ID3D11Texture2D), (void **)&t); if (!t) return -1; D3D11_TEXTURE2D_DESC d; t->GetDesc(&d); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.MiscFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; dev->CreateTexture2D(&d, NULL, &s); int x = -2;
    if (s) { D3D11_MAPPED_SUBRESOURCE m; ctx->CopyResource(s, t); if (SUCCEEDED(ctx->Map(s, 0, D3D11_MAP_READ, 0, &m))) { x = ((BYTE *)m.pData)[2]; ctx->Unmap(s, 0); } s->Release(); } t->Release(); return x;
}
static HRESULT timed(IDXGISwapChain1 *c, UINT sync, UINT flags, int *slow) { DWORD t = GetTickCount(); HRESULT hr = c->Present(sync, flags); *slow = GetTickCount() - t > 900; return hr; }
static void presents()
{
    int slow; HRESULT hr; UINT n;
    for (auto fx : {DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_SWAP_EFFECT_FLIP_DISCARD}) for (UINT bufs : {2u, 3u}) {
        IDXGISwapChain1 *c = one(bufs, 0, fx); if (!c) continue; IDXGISwapChain3 *s = NULL; c->QueryInterface(__uuidof(IDXGISwapChain3), (void **)&s); printf("effect %d buffers %u first [%d %d]\n", fx, bufs, holds(c, 0), holds(c, 1));
        for (int i = 1; i <= 5; i++) { paint(c, i * 40 / 255.0f); hr = timed(c, 0, 0, &slow); n = 99; c->GetLastPresentCount(&n); printf("present %d %08lx slow %d count %u index %u", i, hr, slow, n, s ? s->GetCurrentBackBufferIndex() : 99); if (fx == DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL) { printf(" holds"); for (UINT b = 0; b < bufs; b++) printf(" %d", holds(c, b)); } printf("\n"); }
        if (s) s->Release(); drop(c);
    }
    IDXGISwapChain1 *c = one(3); if (!c) return;
    for (UINT i : {0u, 1u, 2u, 4u, 5u}) { hr = timed(c, i, 0, &slow); n = 99; c->GetLastPresentCount(&n); printf("interval %u %08lx slow %d count %u\n", i, hr, slow, n); }
    for (UINT f = 1; f <= 0x400; f <<= 1) { hr = timed(c, 0, f, &slow); n = 99; c->GetLastPresentCount(&n); printf("flag %x %08lx slow %d count %u\n", f, hr, slow, n); }
    hr = timed(c, 1, 0x200, &slow); printf("tearing with interval %08lx\n", hr); hr = timed(c, 5, 1, &slow); printf("test interval 5 %08lx\n", hr);
    DXGI_PRESENT_PARAMETERS p = {}; RECT r[2] = {{0, 0, 10, 10}, {20, 20, 30, 30}}; POINT o = {5, 5}; RECT sc = {0, 0, 20, 20};
    hr = c->Present1(0, 0, &p); printf("params empty %08lx\n", hr);
    p.DirtyRectsCount = 2; p.pDirtyRects = r; printf("dirty %08lx\n", c->Present1(0, 0, &p));
    r[1].right = 100; printf("dirty outside %08lx\n", c->Present1(0, 0, &p)); r[1].right = 20; printf("dirty empty %08lx\n", c->Present1(0, 0, &p)); r[1].right = 10; printf("dirty backwards %08lx\n", c->Present1(0, 0, &p)); r[1].right = 30;
    p.DirtyRectsCount = 1; p.pDirtyRects = r; p.pScrollRect = &sc; p.pScrollOffset = &o; printf("scroll %08lx\n", c->Present1(0, 0, &p)); p.DirtyRectsCount = 0; printf("scroll no dirty %08lx\n", c->Present1(0, 0, &p)); sc.right = 100; printf("scroll outside %08lx\n", c->Present1(0, 0, &p));
    n = 99; c->GetLastPresentCount(&n); printf("count %u\n", n); drop(c);
}
static void waits()
{
    for (UINT l : {1u, 2u, 3u}) {
        IDXGISwapChain1 *c = one(3, 0x40); if (!c) return; IDXGISwapChain2 *s = NULL; c->QueryInterface(__uuidof(IDXGISwapChain2), (void **)&s); if (!s) { printf("no chain2\n"); drop(c); return; }
        HANDLE w = s->GetFrameLatencyWaitableObject(); DWORD g[3]; for (auto &x : g) x = WaitForSingleObject(w, 0); printf("first %lu %lu %lu\n", g[0], g[1], g[2]);
        HRESULT hr = s->SetMaximumFrameLatency(l); printf("latency %u %08lx:", l, hr); for (int i = 0; i < 4; i++) printf(" %lu", WaitForSingleObject(w, 0)); printf("\n");
        int slow; for (int i = 0; i < 3; i++) { paint(c, 0.3f); hr = timed(c, 0, 0, &slow); DWORD a = WaitForSingleObject(w, 1000), b = WaitForSingleObject(w, 100); printf("present %08lx slow %d then %lu %lu\n", hr, slow, a, b); }
        hr = s->SetMaximumFrameLatency(1); printf("down %08lx %lu\n", hr, WaitForSingleObject(w, 50)); hr = s->SetMaximumFrameLatency(4); HRESULT h2 = s->SetMaximumFrameLatency(2); printf("up and down %08lx %08lx", hr, h2); for (int i = 0; i < 5; i++) printf(" %lu", WaitForSingleObject(w, 50)); printf("\n"); s->SetMaximumFrameLatency(1); hr = s->SetMaximumFrameLatency(3); printf("up %08lx", hr); for (int i = 0; i < 4; i++) printf(" %lu", WaitForSingleObject(w, 50)); printf("\n");
        s->Release(); drop(c); SetLastError(0); g[0] = WaitForSingleObject(w, 0); g[1] = GetLastError(); g[2] = CloseHandle(w); printf("handle after %lu %lu closes %lu\n", g[0], g[1], g[2]);
    }
}
static void quarters(IDXGISwapChain1 *c)
{
    ID3D11Texture2D *t = NULL; c->GetBuffer(0, __uuidof(ID3D11Texture2D), (void **)&t); if (!t) return; static DWORD px[48][64]; for (int y = 0; y < 48; y++) for (int x = 0; x < 64; x++) px[y][x] = y < 24 ? x < 32 ? 0xffff0000 : 0xff00ff00 : x < 32 ? 0xff0000ff : 0xffffffff; ctx->UpdateSubresource(t, 0, NULL, px, 64 * 4, 0); t->Release();
}
static void look()
{
    HDC h = GetDC(0), m = CreateCompatibleDC(h); HBITMAP b = CreateCompatibleBitmap(h, 176, 120); SelectObject(m, b); BitBlt(m, 0, 0, 176, 120, h, 100, 100, SRCCOPY); for (int y = 0; y < 15; y++) { printf("  "); for (int x = 0; x < 22; x++) { COLORREF p = GetPixel(m, x * 8 + 4, y * 8 + 4); int r = GetRValue(p) > 127, g = GetGValue(p) > 127, b = GetBValue(p) > 127; putchar(".BGCRPYW"[r * 4 + g * 2 + b]); } printf("\n"); } DeleteDC(m); DeleteObject(b); ReleaseDC(0, h);
}
static void shows()
{
    IDXGIDevice *x = NULL; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&x); IDCompositionDevice *d = NULL; HRESULT hr = DCompositionCreateDevice(x, __uuidof(IDCompositionDevice), (void **)&d); x->Release(); if (!d) { printf("no composer %08lx\n", hr); return; }
    HWND w = CreateWindowExA(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST, "chain", "", WS_POPUP | WS_VISIBLE, 100, 100, 176, 120, NULL, NULL, GetModuleHandleA(NULL), NULL); HWND back = CreateWindowExA(WS_EX_TOPMOST, "STATIC", "", WS_POPUP | WS_VISIBLE | SS_BLACKRECT, 90, 90, 200, 150, NULL, NULL, NULL, NULL); SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); UpdateWindow(back);
    IDCompositionTarget *t = NULL; IDCompositionVisual *v = NULL; d->CreateTargetForHwnd(w, TRUE, &t); d->CreateVisual(&v); t->SetRoot(v);
    struct { const char *n; int source; float m[6]; int turn, again, visual, back; } k[] = {{"plain", 0, {1, 0, 0, 1, 0, 0}, 1, 1, 0, 0}, {"source", 1, {1, 0, 0, 1, 0, 0}, 1, 1, 0, 0}, {"source late", 1, {1, 0, 0, 1, 0, 0}, 1, 0, 0, 0}, {"twice", 0, {2, 0, 0, 2, 0, 0}, 1, 1, 0, 0}, {"twice late", 0, {2, 0, 0, 2, 0, 0}, 1, 0, 0, 0}, {"twice moved", 0, {2, 0, 0, 2, 16, 8}, 1, 1, 0, 0},
        {"half", 0, {0.5f, 0, 0, 0.5f, 0, 0}, 1, 1, 0, 0}, {"mirrored", 0, {-1, 0, 0, 1, 64, 0}, 1, 1, 0, 0}, {"source twice", 1, {2, 0, 0, 2, 0, 0}, 1, 1, 0, 0}, {"source twice moved", 1, {2, 0, 0, 2, 16, 8}, 1, 1, 0, 0}, {"turned", 0, {1, 0, 0, 1, 0, 0}, 2, 1, 0, 0}, {"turned over", 0, {1, 0, 0, 1, 0, 0}, 3, 1, 0, 0}, {"nothing", 0, {0, 0, 0, 0, 0, 0}, 1, 1, 0, 0}, {"both", 0, {2, 0, 0, 2, 8, 0}, 1, 1, 1, 0}, {"background", 0, {1, 0, 0, 1, 16, 8}, 1, 1, 0, 1}, {"moved out", 0, {1, 0, 0, 1, -32, -24}, 1, 1, 0, 0}};
    for (auto &q : k) {
        IDXGISwapChain1 *c = one(); if (!c) return; IDXGISwapChain2 *s = NULL; c->QueryInterface(__uuidof(IDXGISwapChain2), (void **)&s); if (!s) { printf("no chain2\n"); return; }
        quarters(c); if (!q.again) c->Present(0, 0); v->SetContent(c); if (q.visual) { v->SetTransform(D2D1::Matrix3x2F(1.5f, 0, 0, 1.5f, 8, 8)); } else v->SetTransform(D2D1::Matrix3x2F(1, 0, 0, 1, 0, 0)); d->Commit(); if (!q.again) Sleep(150);
        if (q.source) s->SetSourceSize(32, 24); s->SetMatrixTransform((DXGI_MATRIX_3X2_F *)q.m); s->SetRotation((DXGI_MODE_ROTATION)q.turn); DXGI_RGBA z = {1, 0, 1, 1}; if (q.back) s->SetBackgroundColor(&z); if (q.again) c->Present(0, 0); d->Commit(); Sleep(250); printf("%s\n", q.n); look(); s->Release(); c->Release();
    }
}
static void colours()
{
    for (int f : {10, 24, 28, 87}) {
        DXGI_SWAP_CHAIN_DESC1 d = plain; d.Format = (DXGI_FORMAT)f; if (windowed) d.AlphaMode = DXGI_ALPHA_MODE_IGNORE; IDXGISwapChain1 *c; if (FAILED(make(&d, &c))) continue; IDXGISwapChain3 *s = NULL; c->QueryInterface(__uuidof(IDXGISwapChain3), (void **)&s); if (!s) { drop(c); continue; }
        printf("format %d ask", f); for (int k = 0; k <= 25; k++) { UINT u = 7; s->CheckColorSpaceSupport((DXGI_COLOR_SPACE_TYPE)k, &u); printf(" %u", u); } printf("\nformat %d set", f); for (int k = 0; k <= 25; k++) printf(" %d", s->SetColorSpace1((DXGI_COLOR_SPACE_TYPE)k) == S_OK); printf("\n"); s->Release(); drop(c);
    }
}
static void flood(IDXGISwapChain1 *c, DWORD k)
{
    ID3D11Texture2D *t = NULL; c->GetBuffer(0, __uuidof(ID3D11Texture2D), (void **)&t); if (!t) return; static DWORD px[48][64]; for (auto &y : px) for (auto &x : y) x = k; ctx->UpdateSubresource(t, 0, NULL, px, 64 * 4, 0); t->Release();
}
struct stage { HWND w; IDCompositionDevice *d; IDCompositionTarget *t; IDCompositionVisual *v; };
static int set_up(stage *g)
{
    IDXGIDevice *x = NULL; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&x); HRESULT hr = DCompositionCreateDevice(x, __uuidof(IDCompositionDevice), (void **)&g->d); x->Release(); if (FAILED(hr)) { printf("no composer %08lx\n", hr); return 0; }
    HWND back = CreateWindowExA(WS_EX_TOPMOST, "STATIC", "", WS_POPUP | WS_VISIBLE | SS_BLACKRECT, 90, 90, 200, 150, NULL, NULL, NULL, NULL); UpdateWindow(back); g->w = CreateWindowExA(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST, "chain", "", WS_POPUP | WS_VISIBLE, 100, 100, 176, 120, NULL, NULL, GetModuleHandleA(NULL), NULL); SetWindowPos(g->w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    g->d->CreateTargetForHwnd(g->w, TRUE, &g->t); g->d->CreateVisual(&g->v); g->t->SetRoot(g->v); return 1;
}
static void parts()
{
    stage g; if (!set_up(&g)) return; RECT bit = {8, 8, 24, 24}, move = {32, 8, 48, 24}, edge = {0, 0, 16, 16}; POINT by = {24, 0}, outer = {40, 0}, back = {-16, 0};
    struct { const char *n; RECT *dirty, *scroll; POINT *by; } k[] = {{"all", NULL, NULL, NULL}, {"dirty", &bit, NULL, NULL}, {"scroll", &bit, &move, &by}, {"scroll alone", NULL, &move, &by}, {"scroll from outside", &bit, &move, &outer}, {"scroll back", &bit, &edge, &back}};
    for (UINT n : {2u, 3u}) for (auto &q : k) {
        IDXGISwapChain1 *c = one(n); if (!c) return; for (UINT i = 0; i < n + 1; i++) { quarters(c); c->Present(0, 0); } g.v->SetContent(c); g.d->Commit(); Sleep(120);
        flood(c, 0xffff00ff); DXGI_PRESENT_PARAMETERS p = {}; if (q.dirty) p.DirtyRectsCount = 1, p.pDirtyRects = q.dirty; p.pScrollRect = q.scroll; p.pScrollOffset = q.by; HRESULT hr = c->Present1(1, 0, &p); Sleep(150); printf("%s of %u %08lx\n", q.n, n, hr); look();
        hr = c->Present(1, 0); Sleep(150); printf("and again %08lx\n", hr); look(); g.v->SetContent(NULL); g.d->Commit(); drop(c);
    }
}
static void pace()
{
    stage g; if (!set_up(&g)) return; LARGE_INTEGER f, a, b; QueryPerformanceFrequency(&f); DCOMPOSITION_FRAME_STATISTICS fs; g.d->GetFrameStatistics(&fs); printf("rate %u/%u\n", fs.currentCompositionRate.Numerator, fs.currentCompositionRate.Denominator); printf("loops of 60:\n");
    for (int shown : {0, 1}) for (UINT flags : {0u, 0x40u}) for (UINT sync : {0u, 1u, 2u}) {
        IDXGISwapChain1 *c = one(3, flags); if (!c) return; IDXGISwapChain2 *s = NULL; c->QueryInterface(__uuidof(IDXGISwapChain2), (void **)&s); HANDLE w = s && flags ? s->GetFrameLatencyWaitableObject() : NULL; if (shown) { g.v->SetContent(c); g.d->Commit(); }
        QueryPerformanceCounter(&a); int first = 0; for (int i = 0; i < 60; i++) { if (w) WaitForSingleObject(w, 1000); paint(c, 0.5f); c->Present(sync, 0); QueryPerformanceCounter(&b); if ((b.QuadPart - a.QuadPart) * 1000 / f.QuadPart < 8) first = i + 1; }
        printf("shown %d waitable %d sync %u: %lld ms, before blocking %d\n", shown, !!w, sync, (b.QuadPart - a.QuadPart) * 1000 / f.QuadPart, first); if (s) s->Release(); drop(c);
    }
}
int main(int argc, char **argv)
{
    const char *p = argc > 1 ? argv[1] : "who"; setvbuf(stdout, NULL, _IONBF, 0); CoInitialize(NULL); CreateThread(NULL, 0, dog, NULL, 0, NULL);
    if (*p == 'w' && p[1] != 'h' && p[1] != 'a') windowed = 1, p++; else if (!strcmp(p, "wwho") || !strcmp(p, "wwait") || !strcmp(p, "wask")) windowed = 1, p++;
    HRESULT hr = E_FAIL; for (auto k : {D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP}) if (FAILED(hr)) hr = D3D11CreateDevice(NULL, k, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &dev, NULL, &ctx);
    if (FAILED(hr)) { printf("no device %08lx\n", hr); return 1; }
    IDXGIDevice *x = NULL; IDXGIAdapter *a = NULL; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&x); x->GetAdapter(&a); a->GetParent(__uuidof(IDXGIFactory2), (void **)&fac); a->EnumOutputs(0, &screen); x->Release(); a->Release();
    WNDCLASSA wc = {}; wc.lpfnWndProc = DefWindowProcA; wc.lpszClassName = "chain"; wc.hInstance = GetModuleHandleA(NULL); RegisterClassA(&wc); win = CreateWindowA("chain", "", WS_POPUP | WS_VISIBLE, 100, 100, 64, 48, NULL, NULL, wc.hInstance, NULL);
    if (!strcmp(p, "who")) who(); else if (!strcmp(p, "make")) makes(); else if (!strcmp(p, "ask")) asks(); else if (!strcmp(p, "set")) sets(); else if (!strcmp(p, "size")) sizes(); else if (!strcmp(p, "present")) presents(); else if (!strcmp(p, "wait")) waits(); else if (!strcmp(p, "show")) shows(); else if (!strcmp(p, "colour")) colours(); else if (!strcmp(p, "part")) parts(); else if (!strcmp(p, "pace")) pace(); else printf("?\n");
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
