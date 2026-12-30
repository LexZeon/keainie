// SPDX-License-Identifier: MIT
// 共享贴图的两种句柄（文档「IDXGIResource::GetSharedHandle」「IDXGIResource1::CreateSharedHandle」「ID3D11Device1::OpenSharedResource1」）：
// 老的那种全局的、NT 的那种带名字带权限的，各自谁开得了、开几次、先关谁后关谁、说明不对答什么；哪些贴图能共享。不打句柄的值，只打几个位。
#include <windows.h>
#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <stdio.h>
#include <string.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")
#pragma comment(lib, "uuid.lib")
#define SHARED 2
#define KEYED 0x100
#define NT 0x800
// 两种位数会同时跑，名字分开
#define EACH(a, b) (sizeof(void *) == 8 ? (a) : (b))
#define NAME(n) EACH(L"keainie" n, L"keainie32" n)
#define LOCAL(n) EACH(L"Local\\keainie" n, L"Local\\keainie32" n)
#define LOUD(n) EACH(L"Local\\KEAINIE" n, L"Local\\KEAINIE32" n)
typedef ID3D11Texture2D Tex;
static ID3D11Device *a, *b, *c; static ID3D11Device1 *b1, *c1; static ID3D11DeviceContext *ca, *cb, *cc;
static HRESULT device(ID3D11Device **d, ID3D11DeviceContext **x) {
    D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL;
    for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, d, &l, x);
    return h;
}
static D3D11_TEXTURE2D_DESC desc(UINT misc) { D3D11_TEXTURE2D_DESC s = { 64, 48, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET, 0, misc }; return s; }
static Tex *texture(UINT misc) { D3D11_TEXTURE2D_DESC s = desc(misc); Tex *t = 0; a->CreateTexture2D(&s, 0, &t); return t; }
static HRESULT old(Tex *t, HANDLE *h) { IDXGIResource *r; t->QueryInterface(__uuidof(IDXGIResource), (void **)&r); HRESULT s = r->GetSharedHandle(h); r->Release(); return s; }
static HRESULT made(Tex *t, const wchar_t *name, DWORD access, HANDLE *h) { IDXGIResource1 *r; t->QueryInterface(__uuidof(IDXGIResource1), (void **)&r); HRESULT s = r->CreateSharedHandle(0, access, name, h); r->Release(); return s; }
static void paint(Tex *t, float g) { float k[4] = { 1, g, 0, 1 }; ID3D11RenderTargetView *v = 0; if (a->CreateRenderTargetView(t, 0, &v)) return; ca->ClearRenderTargetView(v, k); v->Release(); D3D11_QUERY_DESC qd = { D3D11_QUERY_EVENT, 0 }; ID3D11Query *q; a->CreateQuery(&qd, &q); ca->End(q); BOOL ok = 0; while (ca->GetData(q, &ok, sizeof ok, 0) == S_FALSE) Sleep(1); q->Release(); }
static UINT look(ID3D11Device *d, ID3D11DeviceContext *x, Tex *t) { D3D11_TEXTURE2D_DESC z; t->GetDesc(&z); z.MiscFlags = z.BindFlags = 0; z.Usage = D3D11_USAGE_STAGING; z.CPUAccessFlags = D3D11_CPU_ACCESS_READ; Tex *g = 0; UINT v = 0; if (d->CreateTexture2D(&z, 0, &g)) return 1; x->CopyResource(g, t); D3D11_MAPPED_SUBRESOURCE m; if (!x->Map(g, 0, D3D11_MAP_READ, 0, &m)) { v = *(UINT *)m.pData; x->Unmap(g, 0); } g->Release(); return v; }
static Tex *open(const char *n, ID3D11Device *d, HANDLE h) { Tex *t = 0; HRESULT s = d->OpenSharedResource(h, __uuidof(ID3D11Texture2D), (void **)&t); printf("%s %08lx %d\n", n, s, !!t); return t; }
static Tex *open1(const char *n, ID3D11Device1 *d, HANDLE h) { Tex *t = 0; HRESULT s = d->OpenSharedResource1(h, __uuidof(ID3D11Texture2D), (void **)&t); printf("%s %08lx %d\n", n, s, !!t); return t; }
static void drop(IUnknown *u) { if (u) u->Release(); }
static void flushed() { ca->ClearState(); ca->Flush(); cb->Flush(); Sleep(60); }
int main() {
    setvbuf(stdout, 0, _IONBF, 0);
    HRESULT h = device(&a, &ca); if (!h) h = device(&b, &cb); if (!h) h = device(&c, &cc); printf("devices %08lx\n", h); if (h) return 1;
    b->QueryInterface(__uuidof(ID3D11Device1), (void **)&b1); c->QueryInterface(__uuidof(ID3D11Device1), (void **)&c1);
    printf("-- old handles\n");
    Tex *t = texture(SHARED), *o, *p; HANDLE s = 0, s2 = 0, n = 0, n2 = 0; DWORD bits = 0;
    h = old(t, &s); old(t, &s2); printf("get %08lx same twice %d top bits %d low bits %d\n", h, s == s2, ((UINT_PTR)s & 0xc0000000) != 0, (int)((UINT_PTR)s & 0x3f));
    SetLastError(0); BOOL y = GetHandleInformation(s, &bits); DWORD l = GetLastError(); printf("handle info %d %lu\n", y, l); SetLastError(0); y = CloseHandle(s); l = GetLastError(); printf("close %d %lu\n", y, l);
    paint(t, 0.5f); o = open("open", b, s); printf("pixel %08x\n", look(b, cb, o)); p = open("open again", b, s); printf("another object %d\n", p != o);
    old(o, &s2); printf("its handle is the same %d\n", s == s2);
    D3D11_TEXTURE2D_DESC z; o->GetDesc(&z); printf("desc %ux%u mips %u array %u format %d samples %u usage %d bind %x cpu %x misc %x\n", z.Width, z.Height, z.MipLevels, z.ArraySize, z.Format, z.SampleDesc.Count, z.Usage, z.BindFlags, z.CPUAccessFlags, z.MiscFlags);
    open1("the NT way", b1, s); drop(open("on the maker", a, s));
    IUnknown *u = 0; printf("as a buffer %08lx %d\n", b->OpenSharedResource(s, __uuidof(ID3D11Buffer), (void **)&u), !!u); u = 0;
    h = b->OpenSharedResource(s, __uuidof(IDXGIResource), (void **)&u); printf("as a dxgi resource %08lx %d\n", h, !!u); drop(u); u = 0;
    h = b->OpenSharedResource(s, __uuidof(IDXGISurface), (void **)&u); printf("as a surface %08lx %d\n", h, !!u); drop(u); u = 0;
    h = b->OpenSharedResource(s, __uuidof(ID3D11Resource), (void **)&u); printf("as a resource %08lx %d\n", h, !!u); drop(u);
    printf("nowhere to put it %08lx\n", b->OpenSharedResource(s, __uuidof(ID3D11Texture2D), 0));
    open("null", b, 0); open("nonsense", b, (HANDLE)(UINT_PTR)0x1234); open("nonsense with top bits", b, (HANDLE)(UINT_PTR)0x4ffff002);
    paint(t, 0.25f); printf("painted later %08x\n", look(b, cb, o));
    drop(t); flushed(); p->Release(); p = open("maker's own is gone", c, s); printf("pixel %08x\n", p ? look(c, cc, p) : 0); drop(p); drop(o); cc->Flush(); flushed();
    open("everybody's is gone", c, s);
    printf("-- NT handles\n");
    t = texture(NT | SHARED); s = (HANDLE)1; h = old(t, &s); printf("old handle %08lx %d\n", h, s ? s == (HANDLE)1 ? 1 : 2 : 0);
    h = made(t, 0, DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE, &n); printf("make %08lx %d top bits %d\n", h, !!n, ((UINT_PTR)n & 0xc0000000) != 0);
    h = made(t, 0, DXGI_SHARED_RESOURCE_READ, &n2); printf("make read only %08lx different %d\n", h, n != n2);
    printf("handle info %d\n", GetHandleInformation(n, &bits)); printf("flags %lx\n", bits);
    HANDLE x = 0; h = made(t, 0, 0, &x); printf("make access 0 %08lx %d\n", h, !!x); if (x) CloseHandle(x); x = 0; h = made(t, 0, 2, &x); printf("make access 2 %08lx %d\n", h, !!x); if (x) CloseHandle(x); x = 0; h = made(t, 0, GENERIC_ALL, &x); printf("make access all %08lx %d\n", h, !!x); if (x) CloseHandle(x);
    x = 0; h = made(t, 0, DXGI_SHARED_RESOURCE_WRITE, &x); printf("make write only %08lx %d\n", h, !!x); open1("open write only", b1, x);
    if (x) CloseHandle(x);
    printf("nowhere to put it %08lx\n", made(t, 0, DXGI_SHARED_RESOURCE_READ, 0));
    paint(t, 0.5f); o = open1("open", b1, n); printf("pixel %08x\n", look(b, cb, o)); p = open1("open read only", b1, n2); drop(p); open("the old way", b, n);
    o->GetDesc(&z); printf("desc usage %d bind %x misc %x\n", z.Usage, z.BindFlags, z.MiscFlags);
    HANDLE again = 0; h = made(o, 0, DXGI_SHARED_RESOURCE_READ, &again); printf("made from the opened %08lx %d\n", h, !!again); if (again) { p = open1("open that", c1, again); drop(p); CloseHandle(again); }
    HANDLE dup = 0; printf("duplicate %d\n", DuplicateHandle(GetCurrentProcess(), n, GetCurrentProcess(), &dup, 0, FALSE, DUPLICATE_SAME_ACCESS));
    printf("close %d\n", CloseHandle(n)); open1("open the closed", b1, n); p = open1("open the duplicate", c1, dup); drop(p);
    HANDLE e = CreateEventW(0, 0, 0, 0); open1("an event", b1, e); open1("null", b1, 0); open1("nonsense", b1, (HANDLE)(UINT_PTR)0x4ffff002); WaitForSingleObject(dup, 0) == WAIT_FAILED ? printf("wait fails %lu\n", GetLastError()) : printf("wait works\n");
    drop(t); drop(o); flushed(); cc->Flush(); p = open1("only a handle left", c1, dup); printf("pixel %08x\n", p ? look(c, cc, p) : 0); drop(p); CloseHandle(n2); CloseHandle(dup); open1("nothing left", c1, dup);
    printf("-- names\n");
    t = texture(NT | KEYED); n = n2 = 0; h = made(t, LOCAL(L".share"), DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE, &n); printf("make %08lx %d\n", h, !!n);
    h = made(t, LOCAL(L".share"), DXGI_SHARED_RESOURCE_READ, &n2); printf("make the same %08lx %d\n", h, !!n2); n2 = 0; h = made(t, LOUD(L".SHARE"), DXGI_SHARED_RESOURCE_READ, &n2); printf("make in capitals %08lx %d\n", h, !!n2);
    if (n2) CloseHandle(n2); n2 = 0; h = made(t, NAME(L".other"), DXGI_SHARED_RESOURCE_READ, &n2); printf("make another %08lx %d\n", h, !!n2);
    for (int i = 0; i < 2; i++) { x = 0; h = made(t, L"", 0x80000001, &x); o = 0; HRESULT h2 = x ? b1->OpenSharedResource1(x, __uuidof(ID3D11Texture2D), (void **)&o) : 1; printf("empty name %08lx %d opens %08lx\n", h, !!x, h2); drop(o); if (x) CloseHandle(x); }
    o = 0; h = b1->OpenSharedResourceByName(L"", 0x80000001, __uuidof(ID3D11Texture2D), (void **)&o); printf("open the empty name %08lx %d\n", h, !!o); drop(o);
    struct { const char *n; const wchar_t *s; DWORD access; } by[] = { { "by name", LOCAL(L".share"), 0x80000001 }, { "read", LOCAL(L".share"), 0x80000000 }, { "access 0", LOCAL(L".share"), 0 }, { "bare name", NAME(L".share"), 0x80000000 }, { "in capitals", LOUD(L".SHARE"), 0x80000000 }, { "another", LOCAL(L".other"), 0x80000000 }, { "another for writing", NAME(L".other"), 0x80000001 }, { "no such", LOCAL(L".none"), 0x80000000 }, { "empty", L"", 0x80000000 } };
    for (int i = 0; i < 9; i++) { o = 0; h = b1->OpenSharedResourceByName(by[i].s, by[i].access, __uuidof(ID3D11Texture2D), (void **)&o); printf("%s %08lx %d\n", by[i].n, h, !!o); drop(o); }
    e = OpenEventW(SYNCHRONIZE, 0, LOCAL(L".share")); l = GetLastError(); printf("as an event %d %lu\n", !!e, l); e = CreateEventW(0, 0, 0, LOCAL(L".event")); x = 0; h = made(t, LOCAL(L".event"), DXGI_SHARED_RESOURCE_READ, &x); printf("a name an event has %08lx %d\n", h, !!x);
    o = 0; h = b1->OpenSharedResourceByName(LOCAL(L".event"), 0x80000000, __uuidof(ID3D11Texture2D), (void **)&o); printf("open an event by name %08lx %d\n", h, !!o);
    CloseHandle(n); h = b1->OpenSharedResourceByName(LOCAL(L".share"), 0x80000000, __uuidof(ID3D11Texture2D), (void **)&o); printf("handle closed %08lx %d\n", h, !!o); drop(o);
    printf("-- not shared\n"); t = texture(0); s = (HANDLE)1; h = old(t, &s); printf("old handle %08lx %d\n", h, s ? 1 : 0); n = 0; h = made(t, 0, DXGI_SHARED_RESOURCE_READ, &n); printf("make %08lx %d\n", h, !!n);
    printf("-- which may be shared\n");
    UINT ways[] = { SHARED, KEYED, SHARED | KEYED, NT | SHARED, NT | KEYED, NT | SHARED | KEYED }; for (int i = 0; i < 6; i++) { D3D11_TEXTURE2D_DESC q = desc(ways[i]); t = 0; h = a->CreateTexture2D(&q, 0, &t); printf("misc %x %08lx\n", ways[i], h); drop(t); }
    struct { const char *n; int what; UINT v; } odd[] = { { "mips 0", 0, 0 }, { "mips 2", 0, 2 }, { "array 2", 1, 2 }, { "samples 4", 2, 4 }, { "dynamic", 3, D3D11_USAGE_DYNAMIC }, { "staging", 3, D3D11_USAGE_STAGING }, { "immutable", 3, D3D11_USAGE_IMMUTABLE }, { "bind 0", 4, 0 }, { "bind sampler only", 4, 8 }, { "bind target only", 4, 32 }, { "bind unordered too", 4, 8 | 32 | 128 }, { "width 0", 5, 0 }, { "width 1", 5, 1 }, { "width 16384", 5, 16384 }, { "width 16385", 5, 16385 }, { "cube", 6, 6 }, { "gdi", 7, 0 }, { "auto mips", 8, 0 }, { "depth 24", 9, DXGI_FORMAT_D24_UNORM_S8_UINT }, { "depth 32", 9, DXGI_FORMAT_D32_FLOAT }, { "depth typeless", 9, DXGI_FORMAT_R32_TYPELESS } };
    for (size_t i = 0; i < sizeof odd / sizeof *odd; i++) for (int k = 0; k < 3; k++) {
        D3D11_TEXTURE2D_DESC q = desc(k == 0 ? SHARED : k == 1 ? KEYED : NT | KEYED); UINT v = odd[i].v; static UINT px[64 * 48]; D3D11_SUBRESOURCE_DATA init = { px, 64 * 4, 0 }; bool data = false;
        switch (odd[i].what) { case 0: q.MipLevels = v; break; case 1: q.ArraySize = v; break; case 2: q.SampleDesc.Count = v; break; case 3: q.Usage = (D3D11_USAGE)v; q.BindFlags = v == D3D11_USAGE_STAGING ? 0 : 8; q.CPUAccessFlags = v == D3D11_USAGE_DYNAMIC ? 0x10000 : v == D3D11_USAGE_STAGING ? 0x20000 : 0; data = v == D3D11_USAGE_IMMUTABLE; break; case 4: q.BindFlags = v; break; case 5: q.Width = v; break; case 6: q.ArraySize = v; q.Height = 64; q.MiscFlags |= 4; break; case 7: q.MiscFlags |= 0x200; break; case 8: q.MipLevels = 0; q.MiscFlags |= 1; break; case 9: q.Format = (DXGI_FORMAT)v; q.BindFlags = 64; break; }
        t = 0; h = a->CreateTexture2D(&q, data ? &init : 0, &t); printf("%s, misc %x: %08lx", odd[i].n, q.MiscFlags, h);
        if (t) { HANDLE g = 0; HRESULT hg = k < 2 ? old(t, &g) : made(t, 0, 0x80000001, &g); Tex *q2 = 0; HRESULT ho = !g ? E_FAIL : k < 2 ? b->OpenSharedResource(g, __uuidof(ID3D11Texture2D), (void **)&q2) : b1->OpenSharedResource1(g, __uuidof(ID3D11Texture2D), (void **)&q2); printf(" handle %08lx open %08lx", hg, ho); if (q2) { D3D11_TEXTURE2D_DESC r; q2->GetDesc(&r); printf(" mips %u array %u samples %u", r.MipLevels, r.ArraySize, r.SampleDesc.Count); } drop(q2); if (k == 2 && g) CloseHandle(g); }
        printf("\n"); drop(t); flushed(); }
    int fm[] = { DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM, DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16_FLOAT, DXGI_FORMAT_R16G16_UNORM, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R11G11B10_FLOAT, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_FORMAT_B8G8R8A8_TYPELESS, DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_B8G8R8X8_UNORM, DXGI_FORMAT_R16G16B16A16_UNORM, DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_R8G8B8A8_UINT, DXGI_FORMAT_BC1_UNORM, DXGI_FORMAT_BC3_UNORM, DXGI_FORMAT_BC7_UNORM, DXGI_FORMAT_P010, DXGI_FORMAT_YUY2, DXGI_FORMAT_AYUV, DXGI_FORMAT_B5G6R5_UNORM };
    for (size_t i = 0; i < sizeof fm / sizeof *fm; i++) { D3D11_TEXTURE2D_DESC q = desc(SHARED); q.Format = (DXGI_FORMAT)fm[i]; q.BindFlags = 8; t = 0; h = a->CreateTexture2D(&q, 0, &t); HANDLE g = 0; if (t) old(t, &g); Tex *q2 = 0; HRESULT ho = g ? b->OpenSharedResource(g, __uuidof(ID3D11Texture2D), (void **)&q2) : E_FAIL; printf("format %d %08lx open %08lx\n", fm[i], h, ho); drop(q2); drop(t); }
    { D3D11_BUFFER_DESC q = { 256, D3D11_USAGE_DEFAULT, D3D11_BIND_VERTEX_BUFFER, 0, SHARED, 0 }; ID3D11Buffer *f = 0, *g = 0; h = a->CreateBuffer(&q, 0, &f); HANDLE v = 0; if (f) { IDXGIResource *r; f->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetSharedHandle(&v); } printf("buffer %08lx handle %d open %08lx\n", h, !!v, v ? b->OpenSharedResource(v, __uuidof(ID3D11Buffer), (void **)&g) : E_FAIL); }
    { D3D11_TEXTURE1D_DESC q = { 64, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_USAGE_DEFAULT, 8, 0, SHARED }; ID3D11Texture1D *f = 0, *g = 0; h = a->CreateTexture1D(&q, 0, &f); HANDLE v = 0; if (f) { IDXGIResource *r; f->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetSharedHandle(&v); } printf("line %08lx handle %d open %08lx\n", h, !!v, v ? b->OpenSharedResource(v, __uuidof(ID3D11Texture1D), (void **)&g) : E_FAIL); }
    { D3D11_TEXTURE3D_DESC q = { 16, 16, 4, 1, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_USAGE_DEFAULT, 8, 0, SHARED }; ID3D11Texture3D *f = 0, *g = 0; h = a->CreateTexture3D(&q, 0, &f); HANDLE v = 0; if (f) { IDXGIResource *r; f->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetSharedHandle(&v); } printf("volume %08lx handle %d open %08lx\n", h, !!v, v ? b->OpenSharedResource(v, __uuidof(ID3D11Texture3D), (void **)&g) : E_FAIL); }
    return 0;
}
