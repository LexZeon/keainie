// SPDX-License-Identifier: MIT
// tilekeep.cpp：tiling.cpp 的下半。Direct3D 11 设备那一面第 6 格说了「只画这一块」以后，画到外面的算不算、外面旧的还在不在，
// 各种画法（清画布、三角形、抄、写、Direct2D）各问一次；第 7、8 格说了以后又怎样。WinUI 3 把许多小图形放在一张大图里，靠它不互相盖。
#include <initguid.h>
#include <windows.h>
#include <d3d11_4.h>
#include <d2d1_1.h>
#include <d3dcompiler.h>
#include <stdio.h>
static const GUID TWO = {0x26c5dc23, 0xe49c, 0x4b0a, {0x8f, 0x79, 0xe7, 0xb1, 0xac, 0x80, 0x4d, 0x32}};
#define SLOT(u, k, ...) ((HRESULT(__stdcall *)(void *, __VA_ARGS__))(*(void ***)(u))[k])
static ID3D11Device *dev; static ID3D11DeviceContext *imm; static ID3D11DeviceContext1 *imm1; static IUnknown *two; static ID2D1Factory1 *factory; static ID2D1Device *d2; static ID2D1DeviceContext *dc; static ID3D11VertexShader *vs; static ID3D11PixelShader *ps;
static ID3D11Texture2D *tex(DXGI_FORMAT f, UINT misc = 0, UINT bind = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE) { D3D11_TEXTURE2D_DESC d = {64, 32, 1, 1, f, {1, 0}, D3D11_USAGE_DEFAULT, bind, 0, misc}; ID3D11Texture2D *t = 0; HRESULT hr = dev->CreateTexture2D(&d, 0, &t); if (FAILED(hr)) printf("  texture %08lx\n", hr); return t; }
static void look(const char *what, ID3D11Texture2D *t)
{
    D3D11_TEXTURE2D_DESC d; t->GetDesc(&d); int bpp = d.Format == DXGI_FORMAT_A8_UNORM ? 1 : 4; d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.MiscFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; ID3D11Texture2D *s; dev->CreateTexture2D(&d, 0, &s); imm->CopyResource(s, t); D3D11_MAPPED_SUBRESOURCE m; imm->Map(s, 0, D3D11_MAP_READ, 0, &m);
    DWORD seen[12]; int box[12][4], many[12], n = 0; for (int y = 0; y < 32; y++) for (int x = 0; x < 64; x++) { BYTE *q = (BYTE *)m.pData + y * m.RowPitch + x * bpp; DWORD v = bpp == 1 ? *q : *(DWORD *)q; int i = 0; while (i < n && seen[i] != v) i++; if (i == n) { if (n == 12) continue; seen[n] = v; box[n][0] = box[n][2] = x; box[n][1] = box[n][3] = y; many[n++] = 0; } many[i]++; if (x < box[i][0]) box[i][0] = x; if (x > box[i][2]) box[i][2] = x; if (y > box[i][3]) box[i][3] = y; }
    printf("    %s:", what); for (int i = 0; i < n; i++) printf(" [%lx %d..%d %d..%d n%d]", seen[i], box[i][0], box[i][2] + 1, box[i][1], box[i][3] + 1, many[i]); printf("\n"); imm->Unmap(s, 0); s->Release();
}
static void wipe(ID3D11Texture2D *t, float v) { ID3D11RenderTargetView *r; dev->CreateRenderTargetView(t, 0, &r); float c[4] = {v, v, v, v}; imm->ClearRenderTargetView(r, c); r->Release(); }
static const char *ways[] = {"ClearRenderTargetView", "ClearView with a rectangle", "a triangle", "CopyResource", "CopySubresourceRegion", "UpdateSubresource", "Direct2D Clear", "Direct2D fill", "Direct2D clip and Clear"};
static void way(int k, ID3D11Texture2D *t)
{
    D3D11_TEXTURE2D_DESC d; t->GetDesc(&d); ID3D11RenderTargetView *r = 0; dev->CreateRenderTargetView(t, 0, &r); const float c[4] = {1, 1, 1, 1};
    if (k == 0) imm->ClearRenderTargetView(r, c);
    if (k == 1) { D3D11_RECT q = {2, 2, 40, 30}; imm1->ClearView(r, c, &q, 1); }
    if (k == 2) { D3D11_VIEWPORT vp = {0, 0, 64, 32, 0, 1}; imm->OMSetRenderTargets(1, &r, 0); imm->RSSetViewports(1, &vp); imm->VSSetShader(vs, 0, 0); imm->PSSetShader(ps, 0, 0); imm->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST); imm->Draw(3, 0); imm->OMSetRenderTargets(0, 0, 0); }
    if (k == 3 || k == 4) { ID3D11Texture2D *s = tex(d.Format); wipe(s, 1); if (k == 3) imm->CopyResource(t, s); else { D3D11_BOX b = {0, 0, 0, 40, 30, 1}; imm->CopySubresourceRegion(t, 0, 2, 2, 0, s, 0, &b); } s->Release(); }
    if (k == 5) { static BYTE w[64 * 32 * 4]; memset(w, 0xff, sizeof w); imm->UpdateSubresource(t, 0, 0, w, d.Format == DXGI_FORMAT_A8_UNORM ? 64 : 256, 0); }
    if (k > 5) { IDXGISurface *s; t->QueryInterface(__uuidof(IDXGISurface), (void **)&s); ID2D1Bitmap1 *b = 0; HRESULT hr = dc->CreateBitmapFromDxgiSurface(s, 0, &b); if (FAILED(hr)) printf("  bitmap %08lx\n", hr); else { D2D1_COLOR_F w = {1, 1, 1, 1}; ID2D1SolidColorBrush *h; dc->CreateSolidColorBrush(w, &h); dc->SetTarget(b); dc->BeginDraw(); if (k == 8) dc->PushAxisAlignedClip(D2D1::RectF(2, 2, 40, 30), D2D1_ANTIALIAS_MODE_ALIASED); if (k != 7) dc->Clear(&w); else dc->FillRectangle(D2D1::RectF(0, 0, 64, 32), h); if (k == 8) dc->PopAxisAlignedClip(); hr = dc->EndDraw(); if (hr) printf("  end %08lx\n", hr); dc->SetTarget(0); h->Release(); b->Release(); } s->Release(); }
    r->Release();
}
int main()
{
    setvbuf(stdout, 0, _IONBF, 0); if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm);
    imm->QueryInterface(__uuidof(ID3D11DeviceContext1), (void **)&imm1); IDXGIDevice *gx; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&gx); D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&factory); factory->CreateDevice(gx, &d2); d2->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc); printf("%08lx\n", dev->QueryInterface(TWO, (void **)&two));
    static const char hlsl[] = "float4 v(uint i : SV_VertexID) : SV_Position { return float4(i == 1 ? 3 : -1, i == 2 ? -3 : 1, 0, 1); } float4 p() : SV_Target { return 1; }"; ID3DBlob *k = 0, *e = 0; D3DCompile(hlsl, sizeof hlsl - 1, 0, 0, 0, "v", "vs_4_0", 0, 0, &k, &e); dev->CreateVertexShader(k->GetBufferPointer(), k->GetBufferSize(), 0, &vs); D3DCompile(hlsl, sizeof hlsl - 1, 0, 0, 0, "p", "ps_4_0", 0, 0, &k, &e); dev->CreatePixelShader(k->GetBufferPointer(), k->GetBufferSize(), 0, &ps);
    struct { const char *n; DXGI_FORMAT f; UINT misc; } kinds[] = {{"BGRA", DXGI_FORMAT_B8G8R8A8_UNORM, 0}, {"A8", DXGI_FORMAT_A8_UNORM, 0}, {"BGRA, shared", DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX}}; RECT in = {8, 4, 24, 20};
    for (auto &q : kinds) { printf("%s\n", q.n); for (int w = 0; w < 9; w++) { ID3D11Texture2D *t = tex(q.f, q.misc); if (!t) continue; IDXGIKeyedMutex *km = 0; t->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&km); if (km) km->AcquireSync(0, 1000); wipe(t, .2f); HRESULT hr = SLOT(two, 6, ID3D11Texture2D *, RECT)(two, t, in); printf("  %s: %08lx\n", ways[w], hr); way(w, t); SLOT(two, 8, ID3D11Texture2D *)(two, t); look("seen", t); if (km) { km->ReleaseSync(0); km->Release(); } t->Release(); } }
    ID3D11Texture2D *t = tex(DXGI_FORMAT_B8G8R8A8_UNORM); wipe(t, .2f); printf("nothing said\n"); way(6, t); look("seen", t);
#define ONLY(t, r) SLOT(two, 6, ID3D11Texture2D *, RECT)(two, t, r)
#define DROP(t) SLOT(two, 7, ID3D11Texture2D *)(two, t)
#define ALL(t) SLOT(two, 8, ID3D11Texture2D *)(two, t)
    RECT r2 = {30, 10, 50, 28}; HRESULT hr;
    /* 收住的时候读出来是什么：真 Windows 外面是 0，我们照旧读得到。放在最后一段，别处都先放开再看。 */
    printf("only, then all\n"); wipe(t, .2f); ONLY(t, in); wipe(t, .4f); hr = ALL(t); printf("  %08lx\n", hr); look("all", t); wipe(t, .8f); look("painted", t);
    printf("only twice, then all\n"); wipe(t, .2f); ONLY(t, in); wipe(t, .4f); ONLY(t, r2); wipe(t, .6f); ALL(t); look("all", t);
    printf("only, all, only, all\n"); wipe(t, .2f); ONLY(t, in); wipe(t, .4f); ALL(t); ONLY(t, r2); wipe(t, .6f); ALL(t); look("seen", t);
    printf("the same place twice\n"); wipe(t, .2f); ONLY(t, in); wipe(t, .4f); ONLY(t, in); ALL(t); look("all", t);
    printf("drop\n"); wipe(t, .2f); hr = DROP(t); printf("  %08lx\n", hr); wipe(t, .4f); ALL(t); look("all", t); wipe(t, .6f); look("painted", t);
    printf("only, then drop\n"); wipe(t, .2f); ONLY(t, in); wipe(t, .4f); DROP(t); wipe(t, .6f); ALL(t); look("all", t); wipe(t, .8f); look("painted", t);
    printf("drop, then only\n"); wipe(t, .2f); DROP(t); ONLY(t, in); wipe(t, .4f); ALL(t); look("all", t);
    printf("a scissor besides\n"); { wipe(t, .2f); ONLY(t, in); D3D11_RASTERIZER_DESC rd = {D3D11_FILL_SOLID, D3D11_CULL_NONE}; rd.ScissorEnable = 1; rd.DepthClipEnable = 1; ID3D11RasterizerState *rs; dev->CreateRasterizerState(&rd, &rs); imm->RSSetState(rs); D3D11_RECT sc = {0, 0, 16, 32}; imm->RSSetScissorRects(1, &sc); way(2, t); ONLY(t, r2); sc = {40, 0, 64, 32}; imm->RSSetScissorRects(1, &sc); way(2, t); ONLY(t, in); way(2, t); imm->RSSetState(0); ALL(t); look("all", t); way(2, t); look("free", t); }
    printf("two at once\n"); { ID3D11Texture2D *u = tex(DXGI_FORMAT_B8G8R8A8_UNORM); wipe(t, .2f); wipe(u, .2f); ONLY(t, in); ID3D11RenderTargetView *v[2]; dev->CreateRenderTargetView(t, 0, &v[0]); dev->CreateRenderTargetView(u, 0, &v[1]); D3D11_VIEWPORT vp = {0, 0, 64, 32, 0, 1}; imm->OMSetRenderTargets(2, v, 0); imm->RSSetViewports(1, &vp); imm->VSSetShader(vs, 0, 0); imm->PSSetShader(ps, 0, 0); imm->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST); imm->Draw(3, 0); imm->OMSetRenderTargets(0, 0, 0); ALL(t); look("held", t); }
    printf("said while it is bound\n"); { ID3D11RenderTargetView *v; dev->CreateRenderTargetView(t, 0, &v); wipe(t, .2f); D3D11_VIEWPORT vp = {0, 0, 64, 32, 0, 1}; imm->OMSetRenderTargets(1, &v, 0); imm->RSSetViewports(1, &vp); imm->VSSetShader(vs, 0, 0); imm->PSSetShader(ps, 0, 0); imm->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST); ONLY(t, in); imm->Draw(3, 0); ONLY(t, r2); imm->Draw(3, 0); DROP(t); imm->Draw(3, 0); imm->OMSetRenderTargets(0, 0, 0); ALL(t); look("all", t); }
    printf("odd rectangles\n"); struct { const char *n; RECT r; } odd[] = {{"empty", {8, 8, 8, 8}}, {"to the edge", {0, 0, 64, 32}}, {"one point", {63, 31, 64, 32}}}; for (auto &o : odd) { ID3D11Texture2D *u = tex(DXGI_FORMAT_B8G8R8A8_UNORM); wipe(u, .2f); hr = ONLY(u, o.r); wipe(u, 1); printf("  %s: %08lx\n", o.n, hr); ALL(u); look("all", u); }
    { ID3D11Texture2D *u = tex(DXGI_FORMAT_B8G8R8A8_UNORM); wipe(u, .2f); ONLY(u, in); ID3D11Texture2D *v = tex(DXGI_FORMAT_B8G8R8A8_UNORM); wipe(v, 1); printf("another texture\n"); look("seen", v); }
    { ID3D11Texture2D *u = tex(DXGI_FORMAT_B8G8R8A8_UNORM, 0, D3D11_BIND_SHADER_RESOURCE), *v; printf("not a target\n"); hr = ONLY(u, in); printf("  %08lx\n", hr); D3D11_TEXTURE2D_DESC d = {64, 32, 2, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET}; dev->CreateTexture2D(&d, 0, &v); hr = ONLY(v, in); printf("  two levels %08lx\n", hr); }
    printf("read while held\n"); wipe(t, .2f); ONLY(t, in); look("only", t); DROP(t); look("dropped", t); ALL(t); look("all", t);
    printf("device %08lx\ndone\n", dev->GetDeviceRemovedReason()); return 0;
}
