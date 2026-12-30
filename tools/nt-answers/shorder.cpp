// SPDX-License-Identifier: MIT
// 共享贴图上的先后（文档「IDXGIKeyedMutex::AcquireSync」）：一边压着重活再画，另一边拿到互斥马上去读，读到的是不是新的；
// 一条线程两头来回，再两条线程各管一头。读错几回、哪里先错都打出来。
// 参数 flush：没有互斥、只叫 Flush 的（文档「ID3D11Device::OpenSharedResource」只说改的一方要叫它）。每次跑都不一样，不登：
// 真 Windows 2025 的软件画图 100 回里错 13～100 回，先后排不住；有显卡的没问过。我们排得住的那份登在 shflush.cpp。
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <stdio.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")
#pragma comment(lib, "uuid.lib")
enum { SIDE = 256, HEAVY = 2048 };
struct Side { ID3D11Device *d; ID3D11DeviceContext *c; ID3D11Texture2D *t, *staging, *heavy[2]; ID3D11RenderTargetView *v; IDXGIKeyedMutex *m; } a, b;
static HRESULT device(Side *s) {
    D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL;
    for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, 0, 0, 0, D3D11_SDK_VERSION, &s->d, &l, &s->c);
    if (h) return h;
    D3D11_TEXTURE2D_DESC z = { HEAVY, HEAVY, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE, 0, 0 };
    for (int i = 0; i < 2; i++) s->d->CreateTexture2D(&z, 0, &s->heavy[i]);
    D3D11_TEXTURE2D_DESC g = { SIDE, SIDE, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ, 0 };
    return s->d->CreateTexture2D(&g, 0, &s->staging);
}
static void share(UINT misc) {
    D3D11_TEXTURE2D_DESC z = { SIDE, SIDE, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET, 0, misc };
    HANDLE h = 0; IDXGIResource *r = 0; a.t = b.t = 0; a.m = b.m = 0;
    HRESULT s = a.d->CreateTexture2D(&z, 0, &a.t); if (!s) { a.t->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetSharedHandle(&h); r->Release(); s = b.d->OpenSharedResource(h, __uuidof(ID3D11Texture2D), (void **)&b.t); }
    printf("share %08lx\n", s); if (s) exit(1);
    a.d->CreateRenderTargetView(a.t, 0, &a.v); b.d->CreateRenderTargetView(b.t, 0, &b.v);
    if (misc & 0x100) { a.t->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&a.m); b.t->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&b.m); }
}
static void paint(Side *s, UINT i, int load) { for (int k = 0; k < load; k++) s->c->CopyResource(s->heavy[k & 1], s->heavy[~k & 1]); float f[4] = { (i & 255) / 255.f, (i >> 8 & 255) / 255.f, 0, 1 }; s->c->ClearRenderTargetView(s->v, f); }
static UINT look(Side *s, UINT *last) { s->c->CopyResource(s->staging, s->t); D3D11_MAPPED_SUBRESOURCE m; if (s->c->Map(s->staging, 0, D3D11_MAP_READ, 0, &m)) return 0; UINT first = *(UINT *)m.pData & 0xffff; *last = *(UINT *)((BYTE *)m.pData + m.RowPitch * (SIDE - 1) + 4 * (SIDE - 1)) & 0xffff; s->c->Unmap(s->staging, 0); return first; }
static void check(const char *what, UINT got, UINT last, UINT want, int *wrong) { if (got != want || last != want) if (!(*wrong)++) printf("  %s wrong first at %u: %u %u\n", what, want, got, last); }
static int wrong[2]; static HRESULT bad[2];
static DWORD WINAPI side(void *p) {
    int me = p != 0; Side *s = me ? &b : &a; UINT last;
    for (UINT i = 1; i <= 200; i++) {
        bad[me] |= s->m->AcquireSync(me, 5000); if (me || i > 1) { UINT got = look(s, &last); check(me ? "there" : "back", got, last, me ? i : i - 1 + 1000, &wrong[me]); }
        paint(s, me ? i + 1000 : i, i % 3); bad[me] |= s->m->ReleaseSync(!me);
    }
    return 0;
}
int main(int argc, char **argv) {
    setvbuf(stdout, 0, _IONBF, 0); HRESULT h = device(&a); if (!h) h = device(&b); printf("devices %08lx\n", h); if (h) return 1;
    UINT last; int loads[] = { 0, 1, 8 };
    if (argc > 1) {
        share(2);
        for (int l = 0; l < 3; l++) {
            int there = 0, back = 0;
            for (UINT i = 1; i <= 100; i++) { paint(&a, i, loads[l]); a.c->Flush(); UINT got = look(&b, &last); check("there", got, last, i, &there); paint(&b, i + 1000, loads[l]); b.c->Flush(); got = look(&a, &last); check("back", got, last, i + 1000, &back); }
            printf("only flush, load %d: wrong there %d back %d\n", loads[l], there, back);
        }
        return 0;
    }
    share(0x100); UINT64 key = 0;
    for (int l = 0; l < 3; l++) {
        int there = 0, back = 0; HRESULT bad = 0;
        for (UINT i = 1; i <= 100; i++) {
            bad |= a.m->AcquireSync(key, 5000); if (i > 1) { UINT got = look(&a, &last); check("back", got, last, i - 1 + 1000, &back); } paint(&a, i, loads[l]); bad |= a.m->ReleaseSync(key + 1);
            bad |= b.m->AcquireSync(key + 1, 5000); UINT got = look(&b, &last); check("there", got, last, i, &there); paint(&b, i + 1000, loads[l]); bad |= b.m->ReleaseSync(key + 2); key += 2;
        }
        printf("keyed, load %d: %08lx wrong there %d back %d\n", loads[l], bad, there, back);
    }
    share(0x100); HANDLE t[2]; for (int i = 0; i < 2; i++) t[i] = CreateThread(0, 0, side, (void *)(INT_PTR)i, 0, 0);
    WaitForMultipleObjects(2, t, TRUE, INFINITE); printf("two threads: %08lx %08lx wrong there %d back %d\n", bad[0], bad[1], wrong[1], wrong[0]);
    return 0;
}
