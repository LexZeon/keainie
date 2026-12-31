// SPDX-License-Identifier: MIT
// 各种放法的二维贴图当 IDXGISurface 用：问多大、映射来读写、给 Direct2D 当图。只给处理器读的「暂存」贴图最要紧：
// WinUI 3 把界面单独画成一张图（RenderTargetBitmap）、很多软件截自己的界面，最后一步都是从它这里读回来。
#include <initguid.h>
#include <windows.h>
#include <d3d11_1.h>
#include <d2d1_1.h>
#include <dxgi1_2.h>
#include <stdio.h>
#include <string.h>
static ID3D11Device *dev; static ID3D11DeviceContext *ctx; static ID2D1DeviceContext *dc;
static void map(IDXGISurface *s, const char *n, UINT flags) { DXGI_MAPPED_RECT r = {7, (BYTE *)7}; HRESULT hr = s->Map(&r, flags); printf("  map %s %08lx", n, hr); if (SUCCEEDED(hr)) { printf(" pitch enough %d", r.Pitch >= 64); if (!(flags & DXGI_MAP_DISCARD)) printf(" first %02x%02x%02x%02x", r.pBits[0], r.pBits[1], r.pBits[2], r.pBits[3]); if (flags & DXGI_MAP_WRITE) memset(r.pBits, 0x5a, 4); DXGI_MAPPED_RECT q = {7, (BYTE *)7}; printf(", again %08lx", s->Map(&q, flags)); printf(", unmap %08lx", s->Unmap()); } else printf(" left %d %d", (int)r.Pitch, (int)(INT_PTR)r.pBits); printf("\n"); }
static void one(const char *what, D3D11_USAGE u, UINT bind, UINT cpu, UINT mips = 1, UINT layers = 1, DXGI_FORMAT f = DXGI_FORMAT_B8G8R8A8_UNORM, UINT samples = 1)
{
    static BYTE bits[4096]; memset(bits, 0x33, sizeof bits); D3D11_SUBRESOURCE_DATA d[4]; for (int i = 0; i < 4; i++) d[i] = {bits, 128, 0}; D3D11_TEXTURE2D_DESC t = {16, 8, mips, layers, f, {samples, 0}, u, bind, cpu}; ID3D11Texture2D *x = 0; HRESULT hr = dev->CreateTexture2D(&t, samples > 1 ? 0 : d, &x); printf("%s: made %08lx", what, hr); if (!x) { printf("\n"); return; }
    IDXGISurface *s = 0; hr = x->QueryInterface(__uuidof(IDXGISurface), (void **)&s); printf(", surface %08lx", hr); if (!s) { printf("\n"); x->Release(); return; }
    DXGI_SURFACE_DESC e = {7, 7}; hr = s->GetDesc(&e); printf(", desc %08lx %ux%u format %d x%u\n", hr, e.Width, e.Height, e.Format, e.SampleDesc.Count);
    map(s, "read", DXGI_MAP_READ); map(s, "write", DXGI_MAP_WRITE); map(s, "both", DXGI_MAP_READ | DXGI_MAP_WRITE); map(s, "discard", DXGI_MAP_WRITE | DXGI_MAP_DISCARD); map(s, "nothing", 0);
    static const D2D1_BITMAP_OPTIONS o[] = {D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW}; printf("  Direct2D:");
    { ID2D1Bitmap1 *b = 0; hr = dc->CreateBitmapFromDxgiSurface(s, (const D2D1_BITMAP_PROPERTIES1 *)0, &b); printf(" default %08lx", hr); if (b) { printf(" options %x", b->GetOptions()); b->Release(); } }
    for (int i = 0; i < 4; i++) { D2D1_BITMAP_PROPERTIES1 p = {{f, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, o[i]}; ID2D1Bitmap1 *b = 0; hr = dc->CreateBitmapFromDxgiSurface(s, &p, &b); printf(", %x %08lx", o[i], hr); if (b) b->Release(); } printf("\n");
    s->Release(); x->Release();
}
// 上下文自己的 Map：五种映射、三种读写权限，缓冲和贴图；再问越界的那一层
static void direct(ID3D11Resource *x, const char *what)
{
    for (int late = 0; late < 2; late++) { ID3D11DeviceContext *own = ::ctx, *ctx = own; if (late) dev->CreateDeferredContext(0, &ctx); printf("%s%s:", what, late ? ", deferred" : ""); for (int t = 0; t < 7; t++) { D3D11_MAPPED_SUBRESOURCE m = {(void *)7, 7, 7}; HRESULT hr = ctx->Map(x, 0, (D3D11_MAP)t, 0, &m); printf(" %d %08lx", t, hr); if (SUCCEEDED(hr)) ctx->Unmap(x, 0); else if (m.RowPitch != 7) printf(" (cleared)"); } D3D11_MAPPED_SUBRESOURCE m = {(void *)7, 7, 7}; HRESULT hr = ctx->Map(x, 1, D3D11_MAP_READ, 0, &m); printf(", layer 1 %08lx", hr); if (SUCCEEDED(hr)) ctx->Unmap(x, 1); printf("\n"); if (late) ctx->Release(); } x->Release();
}
int main()
{
    setvbuf(stdout, 0, _IONBF, 0); if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &ctx))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &ctx);
    IDXGIDevice *gx = 0; ID2D1Factory1 *f = 0; ID2D1Device *d2 = 0; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&gx); D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&f); f->CreateDevice(gx, &d2); d2->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
    const UINT rt = D3D11_BIND_RENDER_TARGET, sr = D3D11_BIND_SHADER_RESOURCE, r = D3D11_CPU_ACCESS_READ, w = D3D11_CPU_ACCESS_WRITE;
    one("drawn on and read", D3D11_USAGE_DEFAULT, rt | sr, 0); one("only read by shaders", D3D11_USAGE_DEFAULT, sr, 0); one("never changed", D3D11_USAGE_IMMUTABLE, sr, 0); one("dynamic", D3D11_USAGE_DYNAMIC, sr, w);
    one("staging, read", D3D11_USAGE_STAGING, 0, r); one("staging, written", D3D11_USAGE_STAGING, 0, w); one("staging, both", D3D11_USAGE_STAGING, 0, r | w); one("staging, half floats", D3D11_USAGE_STAGING, 0, r, 1, 1, DXGI_FORMAT_R16G16B16A16_FLOAT);
    one("staging, two levels", D3D11_USAGE_STAGING, 0, r, 2); one("staging, two layers", D3D11_USAGE_STAGING, 0, r, 1, 2); one("two levels", D3D11_USAGE_DEFAULT, rt | sr, 0, 2); one("four samples", D3D11_USAGE_DEFAULT, rt, 0, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, 4);
    static const struct { UINT cpu; const char *n; } c[] = {{r, "read"}, {w, "write"}, {r | w, "both"}}; for (auto &k : c) { char n[64]; D3D11_BUFFER_DESC b = {256, D3D11_USAGE_STAGING, 0, k.cpu}; ID3D11Buffer *p = 0; dev->CreateBuffer(&b, 0, &p); sprintf(n, "context, staging buffer, %s", k.n); if (p) direct(p, n); D3D11_TEXTURE2D_DESC t = {16, 8, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_STAGING, 0, k.cpu}; ID3D11Texture2D *x = 0; dev->CreateTexture2D(&t, 0, &x); sprintf(n, "context, staging texture, %s", k.n); if (x) direct(x, n); }
    { D3D11_BUFFER_DESC b = {256, D3D11_USAGE_DYNAMIC, D3D11_BIND_VERTEX_BUFFER, w}; ID3D11Buffer *p = 0; dev->CreateBuffer(&b, 0, &p); if (p) direct(p, "context, dynamic buffer"); D3D11_BUFFER_DESC d = {256, D3D11_USAGE_DEFAULT, D3D11_BIND_VERTEX_BUFFER}; dev->CreateBuffer(&d, 0, &p); if (p) direct(p, "context, default buffer"); D3D11_TEXTURE2D_DESC t = {16, 8, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DYNAMIC, sr, w}; ID3D11Texture2D *x = 0; dev->CreateTexture2D(&t, 0, &x); if (x) direct(x, "context, dynamic texture"); t.Usage = D3D11_USAGE_DEFAULT; t.CPUAccessFlags = 0; dev->CreateTexture2D(&t, 0, &x); if (x) direct(x, "context, default texture"); }
    // 复制时给的层越界：缓冲、贴图，来的一边和去的一边。目的地先填 11，来源是 33，看有没有变
    for (int tex = 0; tex < 2; tex++) for (int k = 0; k < 6; k++) { static BYTE a[512], z[512]; memset(a, 0x33, sizeof a); memset(z, 0x11, sizeof z); D3D11_SUBRESOURCE_DATA da = {a, 64}, dz = {z, 64}; ID3D11Resource *from = 0, *to = 0; UINT down = k < 3 ? 0 : 1; // 后三样来源在显卡上
        if (tex) { D3D11_TEXTURE2D_DESC t = {16, 8, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, down ? D3D11_USAGE_DEFAULT : D3D11_USAGE_STAGING, down ? sr : 0, down ? 0 : r | w}; dev->CreateTexture2D(&t, &da, (ID3D11Texture2D **)&from); t.Usage = D3D11_USAGE_STAGING; t.BindFlags = 0; t.CPUAccessFlags = r; dev->CreateTexture2D(&t, &dz, (ID3D11Texture2D **)&to); }
        else { D3D11_BUFFER_DESC b = {512, down ? D3D11_USAGE_DEFAULT : D3D11_USAGE_STAGING, down ? (UINT)D3D11_BIND_VERTEX_BUFFER : 0, down ? 0 : r | w}; dev->CreateBuffer(&b, &da, (ID3D11Buffer **)&from); b.Usage = D3D11_USAGE_STAGING; b.BindFlags = 0; b.CPUAccessFlags = r; dev->CreateBuffer(&b, &dz, (ID3D11Buffer **)&to); }
        ctx->CopySubresourceRegion(to, k % 3 == 1, 0, 0, 0, from, k % 3 == 2, 0); D3D11_MAPPED_SUBRESOURCE m = {}; HRESULT hr = ctx->Map(to, 0, D3D11_MAP_READ, 0, &m); printf("copy a %s%s, %s: %08lx %02x\n", tex ? "texture" : "buffer", down ? " from the card" : "", k % 3 == 0 ? "both 0" : k % 3 == 1 ? "to layer 1" : "from layer 1", hr, SUCCEEDED(hr) ? *(BYTE *)m.pData : 0); ctx->Unmap(to, 0); from->Release(); to->Release(); }
    { D3D11_TEXTURE2D_DESC t = {16, 8, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, sr, 0}; ID3D11Texture2D *x = 0; dev->CreateTexture2D(&t, 0, &x); printf("nowhere to put the answer, default texture %08lx\n", ctx->Map(x, 0, D3D11_MAP_WRITE, 0, 0)); x->Release(); }
    printf("done\n"); return 0;
}
