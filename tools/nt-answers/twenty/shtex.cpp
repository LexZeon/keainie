// SPDX-License-Identifier: MIT
// Direct3D 11 的共享贴图：几种共享标志各建一张，取句柄，在第二个设备上打开，写进去读出来。Qt WebEngine、浏览器、录屏、播放器、WPF 的 D3DImage 都靠它。
// x86_64-w64-mingw32-g++ -O1 -static shtex.cpp -ld3d11 -ldxgi -ld3d9 -luuid
#include <windows.h>
#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <stdio.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "uuid.lib")
#pragma comment(lib, "dxguid.lib")
int main() {
    ID3D11Device *a = 0, *b = 0; ID3D11DeviceContext *ca, *cb; D3D_FEATURE_LEVEL l; HRESULT h = 0;
    for (int t = 0; t < 2; t++) { D3D_DRIVER_TYPE d = t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE; h = D3D11CreateDevice(0, d, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &a, &l, &ca); if (!h) { h = D3D11CreateDevice(0, d, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &b, &l, &cb); break; } }
    printf("devices %08lx level %x\n", h, l); if (h) return 1; ID3D11Device1 *b1 = 0; b->QueryInterface(__uuidof(ID3D11Device1), (void **)&b1);
    struct { const char *n; UINT f; } k[] = { { "SHARED", 2 }, { "SHARED_KEYEDMUTEX", 0x100 }, { "SHARED_NTHANDLE", 0x800 }, { "NTHANDLE|SHARED", 0x802 }, { "NTHANDLE|KEYEDMUTEX", 0x900 } }; DXGI_FORMAT fm[] = { DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_NV12 };
    for (int f = 0; f < 4; f++) for (int i = 0; i < 5; i++) {
        D3D11_TEXTURE2D_DESC d = { 64, 48, 1, 1, fm[f], { 1, 0 }, D3D11_USAGE_DEFAULT, UINT(f == 3 ? D3D11_BIND_SHADER_RESOURCE : D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET), 0, k[i].f }; ID3D11Texture2D *t = 0, *o = 0; h = a->CreateTexture2D(&d, 0, &t); printf("format %d %-20s create %08lx", fm[f], k[i].n, h); if (h) { printf("\n"); continue; }
        HANDLE s = 0; IDXGIResource *r; t->QueryInterface(__uuidof(IDXGIResource), (void **)&r); HRESULT h1 = r->GetSharedHandle(&s); printf(" GetSharedHandle %08lx %d", h1, !!s); IDXGIResource1 *r1; HANDLE n = 0; t->QueryInterface(__uuidof(IDXGIResource1), (void **)&r1); HRESULT h2 = r1->CreateSharedHandle(0, DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE, 0, &n); printf(" CreateSharedHandle %08lx %d", h2, !!n);
        h = E_FAIL; if (!h2) h = b1->OpenSharedResource1(n, __uuidof(ID3D11Texture2D), (void **)&o); else if (!h1 && s) h = b->OpenSharedResource(s, __uuidof(ID3D11Texture2D), (void **)&o); printf(" open %08lx", h);
        if (!h && f == 0) { IDXGIKeyedMutex *ma = 0, *mb = 0; t->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&ma); o->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&mb); printf(" mutex %d %d", !!ma, !!mb); if (ma) printf(" acquire %08lx", ma->AcquireSync(0, 1000)); ID3D11RenderTargetView *v = 0; a->CreateRenderTargetView(t, 0, &v); float c[4] = { 1, 0.5f, 0, 1 }; ca->ClearRenderTargetView(v, c); ca->Flush(); if (ma) printf(" release %08lx", ma->ReleaseSync(1)); else { D3D11_QUERY_DESC qd = { D3D11_QUERY_EVENT, 0 }; ID3D11Query *q; a->CreateQuery(&qd, &q); ca->End(q); BOOL ok = 0; while (ca->GetData(q, &ok, sizeof ok, 0) == S_FALSE) Sleep(1); }
            if (mb) printf(" acquire2 %08lx", mb->AcquireSync(1, 1000)); D3D11_TEXTURE2D_DESC z = d; z.MiscFlags = 0; z.BindFlags = 0; z.Usage = D3D11_USAGE_STAGING; z.CPUAccessFlags = D3D11_CPU_ACCESS_READ; ID3D11Texture2D *g; b->CreateTexture2D(&z, 0, &g); cb->CopyResource(g, o); D3D11_MAPPED_SUBRESOURCE m; if (!cb->Map(g, 0, D3D11_MAP_READ, 0, &m)) { printf(" pixel %08x", *(UINT *)m.pData); cb->Unmap(g, 0); } if (mb) mb->ReleaseSync(0); }
        printf("\n");
    }
    return 0;
}
