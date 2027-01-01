// SPDX-License-Identifier: LGPL-2.1-or-later
// 合成画布没有公开文档的那个接口，第 11 格：给一个句柄，合成那边拿它开图
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>
#include <d3d11.h>
#include <dxgi1_6.h>
#include <dcomp.h>
static const GUID MINE = {0x7652c85a,0x0df5,0x4567,{0xbc,0xdd,0x81,0x76,0xa3,0x32,0xb9,0x9b}};
typedef HRESULT (STDMETHODCALLTYPE *Give)(void *, UINT64 *);   // 32 位里也写 8 个字节
static HRESULT ask(IUnknown *q, HANDLE *h) { UINT64 v[2] = {0xaaaaaaaabbbbbbbbull, 0x1122334455667788ull}; HRESULT hr = ((Give)(*(void ***)q)[11])(q, v); if (v[1] != 0x1122334455667788ull) printf("wrote more\n"); if (v[0] == 0xaaaaaaaabbbbbbbbull) return hr; printf("upper %08lx\n", (ULONG)(v[0] >> 32)); *h = (HANDLE)(UINT_PTR)v[0]; return hr; }
typedef HRESULT (WINAPI *MakeHandle)(DWORD, SECURITY_ATTRIBUTES *, HANDLE *);
typedef HRESULT (WINAPI *MakeDevice)(IUnknown *, REFIID, void **);
static ID3D11Device *dev; static ID3D11DeviceContext *ctx; static IDXGIFactory2 *fac; static IDCompositionDesktopDevice *desk;
static ULONG refs(IUnknown *u) { u->AddRef(); return u->Release(); }
static DXGI_SWAP_CHAIN_DESC1 desc() { DXGI_SWAP_CHAIN_DESC1 d = {}; d.Width = 64; d.Height = 48; d.Format = DXGI_FORMAT_B8G8R8A8_UNORM; d.SampleDesc.Count = 1; d.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT; d.BufferCount = 2; d.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL; d.AlphaMode = DXGI_ALPHA_MODE_PREMULTIPLIED; return d; }
static int alive(HANDLE h) { DWORD f = 0; return GetHandleInformation(h, &f) ? 1 : 0; }
static void surface(const char *n, HANDLE h) { IUnknown *s = NULL; HRESULT hr = desk->CreateSurfaceFromHandle(h, &s); printf("%s surface %08lx %d\n", n, hr, s != NULL); if (s) s->Release(); }
static void look(const char *n, IDXGISwapChain1 *c, HANDLE own)
{
    IUnknown *q = NULL, *back = NULL; HANDLE a = (HANDLE)0x1234, b = (HANDLE)0x1234; HRESULT hr = c->QueryInterface(MINE, (void **)&q);
    printf("%s mine %08lx same %d\n", n, hr, (void *)q == (void *)c); if (!q) return;
    hr = q->QueryInterface(__uuidof(IDXGISwapChain1), (void **)&back); printf("%s back %08lx %d refs %lu\n", n, hr, (void *)back == (void *)c, refs(c)); if (back) back->Release();
    ULONG was = refs(c);
    hr = ask(q, &a); printf("%s first %08lx given %d own %d alive %d refs %+d\n", n, hr, a != (HANDLE)0x1234 && a, a == own, a && a != (HANDLE)0x1234 ? alive(a) : 0, (int)(refs(c) - was));
    hr = ask(q, &b); printf("%s second %08lx same %d\n", n, hr, a == b);
    if (a && a != (HANDLE)0x1234) { DWORD f = 9; GetHandleInformation(a, &f); printf("%s flags %lu\n", n, f); surface(n, a); CloseHandle(a); if (b != a) { printf("%s after closing one: other alive %d\n", n, alive(b)); surface(n, b); }
        HANDLE e = NULL; hr = ask(q, &e); printf("%s again %08lx alive %d\n", n, hr, e ? alive(e) : 0); if (e) surface(n, e);
        q->Release(); ULONG left = c->Release(); printf("%s left %lu alive %d\n", n, left, e ? alive(e) : 0); if (e && alive(e)) surface(n, e); }
    else { q->Release(); c->Release(); }
}
int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0); CoInitialize(NULL); HRESULT hr = E_FAIL; const char *w = argc > 1 ? argv[1] : "bare";
    for (auto k : {D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP}) if (FAILED(hr)) hr = D3D11CreateDevice(NULL, k, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &dev, NULL, &ctx);
    IDXGIDevice *x; IDXGIAdapter *ad; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&x); x->GetAdapter(&ad); ad->GetParent(__uuidof(IDXGIFactory2), (void **)&fac);
    HMODULE m = LoadLibraryA("dcomp.dll"); ((MakeDevice)(void *)GetProcAddress(m, "DCompositionCreateDevice2"))(x, __uuidof(IDCompositionDesktopDevice), (void **)&desk);
    DXGI_SWAP_CHAIN_DESC1 d = desc(); IDXGISwapChain1 *c = NULL;
    if (!strcmp(w, "bare")) { hr = fac->CreateSwapChainForComposition(dev, &d, NULL, &c); printf("bare %08lx\n", hr); if (c) look("bare", c, NULL); }
    else if (!strcmp(w, "waitable")) { d.Flags = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT; hr = fac->CreateSwapChainForComposition(dev, &d, NULL, &c); printf("waitable %08lx\n", hr); if (c) look("waitable", c, NULL); }
    else if (!strcmp(w, "window")) { HWND h = CreateWindowA("STATIC", "", WS_POPUP, 0, 0, 64, 48, NULL, NULL, NULL, NULL); d.AlphaMode = DXGI_ALPHA_MODE_IGNORE; hr = fac->CreateSwapChainForHwnd(dev, h, &d, NULL, NULL, &c); printf("window %08lx\n", hr); if (c) look("window", c, NULL); }
    else if (!strcmp(w, "handle")) { HANDLE h = NULL; IDXGIFactoryMedia *f = NULL; ((MakeHandle)(void *)GetProcAddress(m, "DCompositionCreateSurfaceHandle"))(3, NULL, &h); fac->QueryInterface(__uuidof(IDXGIFactoryMedia), (void **)&f); hr = f->CreateSwapChainForCompositionSurfaceHandle(dev, h, &d, NULL, &c); printf("handle %08lx\n", hr); if (c) { look("handle", c, h); printf("handle mine still alive %d\n", alive(h)); } }
    else if (!strcmp(w, "null")) { hr = fac->CreateSwapChainForComposition(dev, &d, NULL, &c); IUnknown *q = NULL; if (c) c->QueryInterface(MINE, (void **)&q); if (q) printf("null %08lx\n", ((Give)(*(void ***)q)[11])(q, NULL)); }
    TerminateProcess(GetCurrentProcess(), 0); return 0;
}
