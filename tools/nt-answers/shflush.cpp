// SPDX-License-Identifier: MIT
// 两个设备共用一张不带互斥的贴图，画的一头画完只叫 Flush（文档「ID3D11Device::OpenSharedResource」：改的一方要叫它），
// 读的一头拿来当纹理画。Qt WebEngine 把画好的页面交给 Qt Quick 就是这么走的（native_skia_output_device_direct3d11.cpp）：
// 每一张都重新开一回 NT 句柄，两头都不等。静止的画面只交一次，这一次读早了就一直是空的。
//   不带参数：等做完了再读、隔一会儿再读、画的设备 Flush 完就放掉、栅栏先等后放、三个设备经栅栏和互斥连成一圈、
//   三条线程同时交，读错几回一种一行；
//   flush：不等，马上读；读的一头还没画完，画的一头就盖上新的；画以前等过一个已经交出去的栅栏。
//   真 Windows 2025 的软件画图排不住，30 回里错 0 到 30 回，每次跑都不一样。
//   答案 flush.expected.txt 不是真 Windows 的，是我们自己要做到的：有显卡的机器上那些软件不等也画得对。
//   long：画的一头排着六秒多的活，读的一头马上读。读到新旧不管，和它同一批的别的画、以后的画都不许丢。
//     再一行：等一个七秒以后才放的栅栏，等着它的画、以后的画也都不许丢。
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
static UINT S; static bool slow; static int loops = 400; enum { LIGHT, HEAVY, FRESH };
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
    struct { float k[4]; int n[4]; } c = { { (i & 255) / 255.f, 0, 1, 1 }, { load == HEAVY ? slow ? 20 : loops : 0 } }; s->c->UpdateSubresource(s->cb, 0, 0, &c, 0, 0); s->c->OMSetRenderTargets(1, &v, 0);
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
static ID3D11Fence *fences(Side *from, Side *to, ID3D11Fence **theirs, ID3D11DeviceContext4 **cf, ID3D11DeviceContext4 **ct) {
    ID3D11Device5 *d; ID3D11Fence *f = 0; HANDLE s = 0; from->d->QueryInterface(__uuidof(ID3D11Device5), (void **)&d); d->CreateFence(0, D3D11_FENCE_FLAG_SHARED, __uuidof(ID3D11Fence), (void **)&f); f->CreateSharedHandle(0, GENERIC_ALL, 0, &s); to->d->QueryInterface(__uuidof(ID3D11Device5), (void **)&d); d->OpenSharedFence(s, __uuidof(ID3D11Fence), (void **)theirs);
    from->c->QueryInterface(__uuidof(ID3D11DeviceContext4), (void **)cf); to->c->QueryInterface(__uuidof(ID3D11DeviceContext4), (void **)ct); return f;
}
static void sent() { // 画以前等一个已经交出去、还没做完的栅栏：一定等得到，后面画的照样要排
    ID3D11Fence *g; ID3D11DeviceContext4 *cb, *ca; ID3D11Fence *f = fences(&b, &a, &g, &cb, &ca); Tex *t = 0, *o = 0; ID3D11RenderTargetView *v = 0; HRESULT h = texture(&a, true, &t, &v); if (!h) h = open(handle(t, true), true, &o); int wrong = 0;
    for (UINT i = 1; !h && i <= 30; i++) { draw(&b, b.mv, 200, HEAVY); cb->Signal(f, i); ca->Wait(g, i); draw(&a, v, i, i % 3); a.c->Flush(); sample(o); wrong += !right(i); }
    printf("fence already sent, at once: %08lx %d wrong\n", (unsigned long)h, wrong);
}
static void circle() { // c 等着栅栏才放互斥，a 拿到互斥才画，b 先读 a 画的、再放那个栅栏：b 要是等 a，就谁也走不了
    Side c = {}; HRESULT h = make(&c); ID3D11Fence *g; ID3D11DeviceContext4 *cb, *cc; ID3D11Fence *f = fences(&b, &c, &g, &cb, &cc); Tex *t = 0, *o = 0, *k = 0, *l = 0; ID3D11RenderTargetView *v = 0, *w = 0; IDXGIKeyedMutex *mc, *ma; h |= texture(&a, true, &t, &v); h |= open(handle(t, true), true, &o); int wrong = 0;
    D3D11_TEXTURE2D_DESC z = { S, S, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, 8 | 32, 0, D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX }; h |= c.d->CreateTexture2D(&z, 0, &k); h |= c.d->CreateRenderTargetView(k, 0, &w); h |= a.d->OpenSharedResource(handle(k, false), __uuidof(Tex), (void **)&l); if (!h) { k->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&mc); l->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&ma); }
    for (UINT i = 1; !h && i <= 3; i++) { mc->AcquireSync(0, INFINITE); cc->Wait(g, i); draw(&c, w, i, LIGHT); mc->ReleaseSync(1); ma->AcquireSync(1, INFINITE); a.c->CopyResource(t, l); ma->ReleaseSync(0); a.c->Flush(); sample(o); b.c->Flush(); cb->Signal(f, i); finish(&a); sample(o); wrong += !right(i); }
    printf("three in a circle: %08lx %d wrong\n", (unsigned long)h, wrong);
}
struct Duel { Side *s; Tex *mine, *next; };
static const UINT rounds = 2000;
static DWORD WINAPI duel(void *x) { // sample 只会用 b 的，这里各用各的
    Duel *q = (Duel *)x; Side *s = q->s; ID3D11RenderTargetView *v, *none = 0; ID3D11ShaderResourceView *w, *off = 0; s->d->CreateRenderTargetView(q->mine, 0, &v); s->d->CreateShaderResourceView(q->next, 0, &w);
    for (UINT i = 1; i <= rounds; i++) { s->c->PSSetShaderResources(0, 1, &off); draw(s, v, i, LIGHT); s->c->Flush(); s->c->OMSetRenderTargets(1, &s->mv, 0); s->c->PSSetShaderResources(0, 1, &w); s->c->PSSetShader(s->copy, 0, 0); s->c->Draw(3, 0); s->c->Flush(); }
    s->c->OMSetRenderTargets(1, &none, 0); s->c->PSSetShaderResources(0, 1, &off); finish(s); return 0;
}
static void threads() { // 三个设备三条线程，各画各的、读下一个的，几乎同时交：谁等谁要是能转成一圈，就全都停住
    Side c = {}; HRESULT h = make(&c); Side *s[3] = { &a, &b, &c }; Duel d[3] = {}; HANDLE t[3]; int wrong = 0; ID3D11RenderTargetView *v; for (int i = 0; i < 3; i++) { d[i].s = s[i]; h |= texture(s[i], false, &d[i].mine, &v); }
    for (int i = 0; i < 3; i++) h |= s[i]->d->OpenSharedResource(handle(d[(i + 1) % 3].mine, false), __uuidof(Tex), (void **)&d[i].next);
    for (int i = 0; !h && i < 3; i++) t[i] = CreateThread(0, 0, duel, &d[i], 0, 0); DWORD r = h ? 0 : WaitForMultipleObjects(3, t, TRUE, 30000); if (r) { printf("three at once: stuck\n"); ExitProcess(7); }
    sample(d[1].next); wrong += !right(rounds); printf("three at once: %08lx %d wrong\n", (unsigned long)h, wrong);
}
static void backlog() { // 显卡上的等待太久会被当成坏了，整批不画，两回以后这个设备交的都不画
    Tex *t = 0, *o = 0; ID3D11RenderTargetView *v = 0, *own = 0; HRESULT h = texture(&a, true, &t, &v); if (!h) h = open(handle(t, true), true, &o); Tex *mine = 0; D3D11_TEXTURE2D_DESC z; b.mid->GetDesc(&z); b.d->CreateTexture2D(&z, 0, &mine); b.d->CreateRenderTargetView(mine, 0, &own); LARGE_INTEGER p, q, r; QueryPerformanceFrequency(&r);
    for (int i = 0; i < 2 && !slow; i++) { loops = 4000; draw(&a, a.mv, 9, HEAVY); QueryPerformanceCounter(&p); finish(&a); QueryPerformanceCounter(&q); double most = 4000 * 0.23 * r.QuadPart / (q.QuadPart - p.QuadPart + 1); loops = most < 60000 ? (int)most : 60000; } // 一批约 0.23 秒，29 批
    for (int n = 0; n < 29; n++) { draw(&a, a.mv, 9, HEAVY); a.c->Flush(); }
    draw(&a, v, 1, LIGHT); a.c->Flush(); sample(o); draw(&b, own, 50, LIGHT); b.c->Flush(); finish(&a); b.c->CopyResource(b.mid, mine); bool kept = right(50); sample(o); bool fresh = right(1);
    printf("long queue: %08lx, own drawing %s, then %s\n", (unsigned long)h, kept ? "kept" : "lost", fresh ? "right" : "wrong");
}
static void late() {
    ID3D11Fence *g; ID3D11DeviceContext4 *ca, *cb; ID3D11Fence *f = fences(&a, &b, &g, &ca, &cb); cb->Wait(g, 1); draw(&b, b.mv, 60, LIGHT); b.c->Flush(); Sleep(7000); ca->Signal(f, 1); a.c->Flush(); bool kept = right(60); draw(&b, b.mv, 70, LIGHT);
    printf("late fence: drawing %s, then %s\n", kept ? "kept" : "lost", right(70) ? "right" : "wrong");
}
int main(int argc, char **argv) {
    setvbuf(stdout, 0, _IONBF, 0); HRESULT h = make(&a); if (!h) h = make(&b); if (h) { printf("no device %08lx\n", (unsigned long)h); return 1; }
    if (argc > 1 && !strcmp(argv[1], "long")) { backlog(); late(); return 0; }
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
    if (now) sent(); else { leave(); fence(); circle(); threads(); }
    return 0;
}
