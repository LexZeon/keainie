// SPDX-License-Identifier: MIT
// 共享的 ID3D11Fence（文档「ID3D11Device5::CreateFence」「ID3D11Fence::CreateSharedHandle」「ID3D11Device5::OpenSharedFence」）：
// 一个设备上建、另一个设备上开，两边看到的是不是同一个数，名字、权限、不共享的答什么，和贴图的句柄混着用答什么。
#include <windows.h>
#include <d3d11_4.h>
#include <dxgi1_2.h>
#include <stdio.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")
#pragma comment(lib, "uuid.lib")
static ID3D11Device5 *a, *b; static ID3D11DeviceContext4 *ca, *cb;
static HRESULT device(ID3D11Device5 **d, ID3D11DeviceContext4 **c) {
    ID3D11Device *d0 = 0; ID3D11DeviceContext *c0 = 0; D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL;
    for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, 0, 0, 0, D3D11_SDK_VERSION, &d0, &l, &c0);
    if (!h) h = d0->QueryInterface(__uuidof(ID3D11Device5), (void **)d); if (!h) h = c0->QueryInterface(__uuidof(ID3D11DeviceContext4), (void **)c); return h;
}
static ID3D11Fence *open(const char *n, HANDLE h) { ID3D11Fence *f = 0; HRESULT s = b->OpenSharedFence(h, __uuidof(ID3D11Fence), (void **)&f); printf("%s %08lx %d\n", n, s, !!f); return f; }
static bool until(ID3D11Fence *f, UINT64 v) { for (int i = 0; i < 2000; i++) { if (f->GetCompletedValue() >= v) return true; Sleep(1); } return false; }
int main() {
    setvbuf(stdout, 0, _IONBF, 0); HRESULT h = device(&a, &ca); if (!h) h = device(&b, &cb); printf("devices %08lx\n", h); if (h) return 1;
    ID3D11Fence *f = 0, *o, *p; HANDLE n = 0, n2 = 0;
    h = a->CreateFence(5, D3D11_FENCE_FLAG_SHARED, __uuidof(ID3D11Fence), (void **)&f); printf("make %08lx value %llu\n", h, f ? f->GetCompletedValue() : 0); if (h) return 1;
    h = f->CreateSharedHandle(0, GENERIC_ALL, 0, &n); printf("handle %08lx %d\n", h, !!n);
    o = open("open", n); if (!o) return 1; printf("starts at %llu\n", o->GetCompletedValue());
    h = ca->Signal(f, 6); ca->Flush(); bool y = until(o, 6); printf("signal %08lx seen %d now %llu\n", h, y, o->GetCompletedValue());
    h = cb->Signal(o, 9); cb->Flush(); y = until(f, 9); printf("signal back %08lx seen %d now %llu\n", h, y, f->GetCompletedValue());
    HANDLE e = CreateEventW(0, 0, 0, 0); h = o->SetEventOnCompletion(10, e); printf("event %08lx early %lu", h, WaitForSingleObject(e, 30)); ca->Signal(f, 10); ca->Flush(); printf(" then %lu\n", WaitForSingleObject(e, 2000));
    printf("nowhere to put the handle %08lx\n", f->CreateSharedHandle(0, GENERIC_ALL, 0, 0));
    open("null", 0); open("an event", e); open("nonsense", (HANDLE)(UINT_PTR)0x1230);
    h = f->CreateSharedHandle(0, GENERIC_ALL, (sizeof(void *) == 8 ? L"Local\\keainie.fence" : L"Local\\keainie32.fence"), &n2); printf("named %08lx %d\n", h, !!n2); HANDLE x = 0; h = f->CreateSharedHandle(0, GENERIC_ALL, (sizeof(void *) == 8 ? L"Local\\keainie.fence" : L"Local\\keainie32.fence"), &x); printf("named again %08lx %d\n", h, !!x);
    for (int i = 0; i < 2; i++) { x = 0; h = f->CreateSharedHandle(0, GENERIC_ALL, L"", &x); printf("empty name %08lx %d\n", h, !!x); if (x) CloseHandle(x); }
    ID3D11Texture2D *t = 0; h = b->OpenSharedResource1(n, __uuidof(ID3D11Texture2D), (void **)&t); printf("as a texture %08lx %d\n", h, !!t);
    D3D11_TEXTURE2D_DESC z = { 8, 8, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET, 0, 0x900 }; a->CreateTexture2D(&z, 0, &t);
    IDXGIResource1 *r; t->QueryInterface(__uuidof(IDXGIResource1), (void **)&r); x = 0; r->CreateSharedHandle(0, DXGI_SHARED_RESOURCE_READ, 0, &x); open("a texture's handle", x);
    f->Release(); o->Release(); ca->Flush(); cb->Flush(); Sleep(50); p = open("only a handle left", n); if (p) printf("still %llu\n", p->GetCompletedValue());
    h = a->CreateFence(0, D3D11_FENCE_FLAG_NONE, __uuidof(ID3D11Fence), (void **)&f); x = 0; HRESULT h2 = f->CreateSharedHandle(0, GENERIC_ALL, 0, &x); printf("not shared %08lx handle %08lx %d\n", h, h2, !!x);
    return 0;
}
