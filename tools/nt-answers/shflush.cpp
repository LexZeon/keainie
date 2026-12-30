// SPDX-License-Identifier: MIT
// 两个设备共用一张不带互斥的贴图，画的一头画完只叫 Flush（文档「ID3D11Device::OpenSharedResource」：改的一方要叫它），
// 读的一头拿来当纹理画。Qt WebEngine 把画好的页面交给 Qt Quick 就是这么走的（native_skia_output_device_direct3d11.cpp）：
// 每一张都重新开一回 NT 句柄，两头都不等。静止的画面只交一次，这一次读早了就一直是空的。
//   不带参数：等做完了再读、隔一会儿再读、画的设备 Flush 完就放掉、栅栏先等后放，读错几回一种一行；
//   flush：不等，马上读；读的一头还没画完，画的一头就盖上新的。真 Windows 2025 的软件画图排不住，30 回里错 0 到 30 回，每次跑都不一样。
//   答案 flush.expected.txt 不是真 Windows 的，是我们自己要做到的：有显卡的机器上那些软件不等也画得对。
#include <windows.h>
#include <d3d11_4.h>
#include <d3dcompiler.h>
#include <dxgi1_2.h>
#include <stdio.h>
#include <string.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")
#pragma comment(lib, "d3dcompiler.lib")
typedef ID3D11Texture2D Tex;
struct Side { ID3D11Device *d; ID3D11Device1 *d1; ID3D11DeviceContext *c; ID3D11VertexShader *vs; ID3D11PixelShader *heavy, *copy; ID3D11Buffer *cb; ID3D11Query *q; Tex *mid, *g; ID3D11RenderTargetView *mv; } a, b;
static UINT S; static bool slow; enum { LIGHT, HEAVY, FRESH };
static const char *source =
    "cbuffer C : register(b0) { float4 k; int4 n; }\n"
    "Texture2D<float4> T : register(t0);\n"
    "float4 vs(uint i : SV_VertexID) : SV_Position { return float4(i == 2 ? 3 : -1, i == 1 ? 3 : -1, 0, 1); }\n"
    "float4 heavy(float4 p : SV_Position) : SV_Target { float x = p.x * 0.001; [loop] for (int i = 0; i < n.x; i++) x = frac(sin(x * 12.9898 + p.y) * 43758.5); return x > 2 ? 0 : k; }\n" // 画得慢，读得早的就看得出来
    "float4 fresh(float4 p : SV_Position) : SV_Target { return p.x < -1 ? NEVER : k; }\n"
    "float4 copy(float4 p : SV_Position) : SV_Target { return T.Load(int3(p.xy, 0)); }\n";
static ID3DBlob *compiled(const char *e, const char *t) {
    char never[32]; static UINT n; sprintf(never, "%u", (GetTickCount() ^ GetCurrentProcessId() << 12) + n++); D3D_SHADER_MACRO m[] = { { "NEVER", never }, { 0, 0 } }; // 每回都是没见过的，哪里的缓存都帮不上
    ID3DBlob *o = 0, *x = 0; HRESULT h = D3DCompile(source, strlen(source), 0, m, 0, e, t, 0, 0, &o, &x); if (h) { printf("compile %s %08lx\n", e, (unsigned long)h); ExitProcess(9); } return o;
}
static HRESULT make(Side *s) {
    D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL;
    for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, 0, 0, 0, D3D11_SDK_VERSION, &s->d, &l, &s->c);
    if (h) return h;
    IDXGIDevice *x; IDXGIAdapter *p; DXGI_ADAPTER_DESC e; s->d->QueryInterface(__uuidof(IDXGIDevice), (void **)&x); x->GetAdapter(&p); p->GetDesc(&e); p->Release(); x->Release(); slow = e.VendorId == 0x1414; S = slow ? 128 : 1024;
    s->d->QueryInterface(__uuidof(ID3D11Device1), (void **)&s->d1);
    ID3DBlob *o = compiled("vs", "vs_5_0"); s->d->CreateVertexShader(o->GetBufferPointer(), o->GetBufferSize(), 0, &s->vs); o = compiled("heavy", "ps_5_0"); s->d->CreatePixelShader(o->GetBufferPointer(), o->GetBufferSize(), 0, &s->heavy); o = compiled("copy", "ps_5_0"); s->d->CreatePixelShader(o->GetBufferPointer(), o->GetBufferSize(), 0, &s->copy);
    D3D11_BUFFER_DESC bd = { 32, D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER }; s->d->CreateBuffer(&bd, 0, &s->cb); D3D11_QUERY_DESC qd = { D3D11_QUERY_EVENT, 0 }; s->d->CreateQuery(&qd, &s->q);
    s->c->VSSetShader(s->vs, 0, 0); s->c->PSSetConstantBuffers(0, 1, &s->cb); s->c->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST); D3D11_VIEWPORT vp = { 0, 0, (float)S, (float)S, 0, 1 }; s->c->RSSetViewports(1, &vp);
    D3D11_TEXTURE2D_DESC z = { S, S, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, 32, 0, 0 }; s->d->CreateTexture2D(&z, 0, &s->mid); s->d->CreateRenderTargetView(s->mid, 0, &s->mv); z.BindFlags = 0; z.Usage = D3D11_USAGE_STAGING; z.CPUAccessFlags = D3D11_CPU_ACCESS_READ; return s->d->CreateTexture2D(&z, 0, &s->g);
}
static HRESULT open(HANDLE s, bool nt, Tex **o) { return nt ? b.d1->OpenSharedResource1(s, __uuidof(Tex), (void **)o) : b.d->OpenSharedResource(s, __uuidof(Tex), (void **)o); }
static HANDLE handle(Tex *t, bool nt) { IDXGIResource1 *r; HANDLE s = 0; t->QueryInterface(__uuidof(IDXGIResource1), (void **)&r); if (nt) r->CreateSharedHandle(0, DXGI_SHARED_RESOURCE_READ, 0, &s); else r->GetSharedHandle(&s); r->Release(); return s; }
static HRESULT texture(Side *s, bool nt, Tex **t, ID3D11RenderTargetView **v) { D3D11_TEXTURE2D_DESC z = { S, S, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, 8 | 32, 0, nt ? 0x802u : 2u }; HRESULT h = s->d->CreateTexture2D(&z, 0, t); return h ? h : s->d->CreateRenderTargetView(*t, 0, v); }
static void draw(Side *s, ID3D11RenderTargetView *v, UINT i, int load) {
    struct { float k[4]; int n[4]; } c = { { (i & 255) / 255.f, 0, 1, 1 }, { load == HEAVY ? slow ? 20 : 400 : 0 } }; s->c->UpdateSubresource(s->cb, 0, 0, &c, 0, 0); s->c->OMSetRenderTargets(1, &v, 0);
    if (load == FRESH) { ID3DBlob *o = compiled("fresh", "ps_5_0"); ID3D11PixelShader *p; s->d->CreatePixelShader(o->GetBufferPointer(), o->GetBufferSize(), 0, &p); s->c->PSSetShader(p, 0, 0); p->Release(); o->Release(); } else s->c->PSSetShader(s->heavy, 0, 0);
    s->c->Draw(3, 0);
}
static void finish(Side *s) { s->c->End(s->q); BOOL ok = 0; while (s->c->GetData(s->q, &ok, sizeof ok, 0) == S_FALSE) Sleep(0); }
static void sample(Tex *o) { ID3D11ShaderResourceView *w = 0, *none = 0; b.d->CreateShaderResourceView(o, 0, &w); b.c->OMSetRenderTargets(1, &b.mv, 0); b.c->PSSetShaderResources(0, 1, &w); b.c->PSSetShader(b.copy, 0, 0); b.c->Draw(3, 0); b.c->PSSetShaderResources(0, 1, &none); if (w) w->Release(); }
static bool right(UINT i) { b.c->CopyResource(b.g, b.mid); D3D11_MAPPED_SUBRESOURCE m; if (b.c->Map(b.g, 0, D3D11_MAP_READ, 0, &m)) return false; bool ok = true; for (UINT y = 0; y < S; y += 31) for (UINT x = 0; x < S; x += 37) ok = ok && ((UINT *)((char *)m.pData + y * m.RowPitch))[x] == (0xffff0000u | (i & 255)); b.c->Unmap(b.g, 0); return ok; }
static void drop(Side *s) { s->c->ClearState(); IUnknown *gone[] = { s->vs, s->heavy, s->copy, s->cb, s->q, s->mid, s->g, s->mv, s->d1, s->c, s->d }; for (IUnknown *x : gone) x->Release(); }
static void leave() { // 画的设备 Flush 完就放掉
    for (int nt = 0; nt < 2; nt++) {
        int wrong = 0; HRESULT bad = 0;
        for (UINT i = 1; i <= 3; i++) {
            Side c = {}; bad |= make(&c); Tex *t = 0, *o = 0; ID3D11RenderTargetView *v = 0; bad |= texture(&c, nt, &t, &v); HANDLE s = handle(t, nt); bad |= open(s, nt, &o); if (bad) break;
            draw(&c, v, i, FRESH); c.c->Flush(); v->Release(); t->Release(); drop(&c); Sleep(300); sample(o); wrong += !right(i); o->Release(); if (nt) CloseHandle(s);
        }
        printf("%s, painter gone after flush, later: %08lx %d wrong\n", nt ? "nt handle" : "old handle", (unsigned long)bad, wrong);
    }
}
static void fence() { // 读的一头先排上等待和画，画的一头后画、后放：排先后的不能让两头互相等
    ID3D11Device5 *d; ID3D11DeviceContext4 *ca, *cb; ID3D11Fence *f = 0, *g = 0; HANDLE s = 0; HRESULT h = a.d->QueryInterface(__uuidof(ID3D11Device5), (void **)&d); if (!h) h = d->CreateFence(0, D3D11_FENCE_FLAG_SHARED, __uuidof(ID3D11Fence), (void **)&f); if (!h) h = f->CreateSharedHandle(0, GENERIC_ALL, 0, &s); if (!h) h = b.d->QueryInterface(__uuidof(ID3D11Device5), (void **)&d); if (!h) h = d->OpenSharedFence(s, __uuidof(ID3D11Fence), (void **)&g);
    if (h) { printf("fence %08lx\n", (unsigned long)h); return; }
    a.c->QueryInterface(__uuidof(ID3D11DeviceContext4), (void **)&ca); b.c->QueryInterface(__uuidof(ID3D11DeviceContext4), (void **)&cb); Tex *t = 0, *o = 0; ID3D11RenderTargetView *v = 0; h = texture(&a, true, &t, &v); if (!h) h = open(handle(t, true), true, &o); int wrong = 0;
    for (UINT i = 1; !h && i <= 30; i++) { cb->Wait(g, i); sample(o); b.c->Flush(); draw(&a, v, i, i % 3); ca->Signal(f, i); a.c->Flush(); wrong += !right(i); }
    printf("fence waited first: %08lx %d wrong\n", (unsigned long)h, wrong);
}
int main(int argc, char **) {
    setvbuf(stdout, 0, _IONBF, 0); HRESULT h = make(&a); if (!h) h = make(&b); if (h) { printf("no device %08lx\n", (unsigned long)h); return 1; }
    bool now = argc > 1; const char *between[2][2] = { { "waited", "later" }, { "at once", "painted over" } }; const char *loads[] = { "light", "heavy", "fresh shader" };
    for (int nt = 0; nt < 2; nt++) for (int each = 0; each < 2; each++) for (int way = 0; way < 2; way++) for (int l = !now && way ? FRESH : LIGHT; l <= FRESH; l++) {
        Tex *t = 0, *o = 0; ID3D11RenderTargetView *v = 0; HRESULT bad = texture(&a, nt, &t, &v); HANDLE s = handle(t, nt); if (!each) bad |= open(s, nt, &o); int wrong = 0; bool over = now && way;
        for (UINT i = 1; i <= (now ? 30u : way ? 3u : 10u); i++) {
            draw(&a, v, i, over ? LIGHT : l); a.c->Flush(); if (!now && way) Sleep(300); else if (!now || over) finish(&a);
            if (each) { if (nt) { CloseHandle(s); s = handle(t, nt); } bad |= open(s, nt, &o); }
            if (over && l) draw(&b, b.mv, 200, l); // 前面压着活，读的那一笔就晚
            sample(o); if (over) { b.c->Flush(); draw(&a, v, i + 100, LIGHT); a.c->Flush(); }
            wrong += !right(i); if (each) { o->Release(); o = 0; }
        }
        printf("%s, %s, %s, %s: %08lx %d wrong\n", nt ? "nt handle" : "old handle", each ? "opened each time" : "kept open", loads[l], between[now][way], (unsigned long)bad, wrong);
        if (nt) CloseHandle(s); if (o) o->Release(); a.c->OMSetRenderTargets(0, 0, 0); v->Release(); t->Release();
    }
    if (!now) { leave(); fence(); }
    return 0;
}
