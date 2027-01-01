// SPDX-License-Identifier: MIT
// 同一个合成句柄（dcomp.dll 只有编号的 1040 号给的）的两头：开成目标的那一头设根，开成可视块的那一头显示什么。
// 没有公开文档，只从外面看：WinUI 3 的界面线程和合成线程就这样交画面。照句柄打开走设备上 d14b6158 那个接口的第 29 格
// （句柄, 要哪个接口, 放哪）。看颜色一律抄屏。头一段问几个没文档的接口号在哪些对象上有。
#define _WIN32_WINNT 0x0a00
#include <initguid.h>
#include <windows.h>
#include <d3d11_3.h>
#include <d2d1_2.h>
#include <dxgi1_3.h>
#include <dcomp.h>
#include <stdio.h>
#ifdef __MINGW32__  /* 那边的头文件没给这几个接口记号码 */
__CRT_UUID_DECL(IDCompositionTarget, 0xeacdd04c, 0x117e, 0x4e17, 0x88, 0xf4, 0xd1, 0xb1, 0x2b, 0x0e, 0x3d, 0x89)
__CRT_UUID_DECL(IDCompositionVisual, 0x4d93059d, 0x097b, 0x4651, 0x9a, 0x60, 0xf0, 0xf2, 0x51, 0x16, 0xe2, 0xf3)
__CRT_UUID_DECL(IDCompositionSurface, 0xbb8a4953, 0x2c99, 0x4f5a, 0x96, 0xf5, 0x48, 0x19, 0x02, 0x7f, 0xa3, 0xac)
#endif
typedef HRESULT(WINAPI *Create)(IUnknown *, REFIID, void **);
typedef HRESULT(WINAPI *Share)(HANDLE *);
typedef HRESULT(__stdcall *Slot)(void *, void *);
typedef HRESULT(__stdcall *Opens)(void *, HANDLE, REFIID, void *);
static const struct { const char *name; GUID id; } odd[] = {
    {"d14b6158", {0xd14b6158, 0xc3fa, 0x4bce, {0x9c, 0x1f, 0xb6, 0x1d, 0x86, 0x65, 0xea, 0xb0}}}, {"28d6ad3d", {0x28d6ad3d, 0xee2a, 0x4bcd, {0x94, 0x19, 0x7d, 0x54, 0x80, 0x04, 0x35, 0xb1}}},
    {"6b556968", {0x6b556968, 0x2d25, 0x11e2, {0x99, 0xf6, 0x8b, 0xc3, 0x60, 0x88, 0x70, 0x9b}}}, {"ca67b562", {0xca67b562, 0x1c32, 0x4017, {0x9d, 0xd9, 0x3d, 0x4b, 0x7e, 0x25, 0x10, 0xaa}}},
    {"2c4eef28", {0x2c4eef28, 0x1bc0, 0x4736, {0xb7, 0xdd, 0xb6, 0x26, 0x92, 0xf9, 0xbd, 0x67}}}, {"6f72c0a2", {0x6f72c0a2, 0x6db7, 0x46e9, {0x9b, 0x62, 0xb5, 0x8a, 0x23, 0xf4, 0x92, 0x8b}}},
    {"2ea67ed7", {0x2ea67ed7, 0xd42e, 0x4c07, {0x9d, 0xd5, 0xa9, 0x1e, 0xa2, 0x3e, 0x01, 0xd2}}}, {"f13ebcd1", {0xf13ebcd1, 0x672c, 0x4f8b, {0xa6, 0x31, 0x95, 0x39, 0xca, 0x74, 0x8d, 0x71}}},
    {"26c5dc23", {0x26c5dc23, 0xe49c, 0x4b0a, {0x8f, 0x79, 0xe7, 0xb1, 0xac, 0x80, 0x4d, 0x32}}}, {"made up", {0x11111111, 0x2222, 0x3333, {0x44, 0x44, 0x55, 0x55, 0x66, 0x66, 0x77, 0x77}}}};
static void has(const char *who, IUnknown *u)
{
    printf("%s:", who); if (!u) { printf(" none\n"); return; }
    for (auto &o : odd) { IUnknown *p = 0; HRESULT hr = u->QueryInterface(o.id, (void **)&p); if (SUCCEEDED(hr)) printf(" %s", o.name); else if (hr != E_NOINTERFACE) printf(" %s=%08lx", o.name, hr); if (p) p->Release(); }
    printf("\n");
}
static HRESULT slot(IUnknown *u, int k, void *a) { return ((Slot)(*(void ***)u)[k])(u, a); }
struct side { ID3D11Device *gpu; ID3D11DeviceContext *ctx; IDCompositionDesktopDevice *dev; IUnknown *opener; };
static HMODULE dc; static Create make2, make3; static Share share;
static bool begin(side &s)
{
    if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &s.gpu, 0, &s.ctx))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &s.gpu, 0, &s.ctx);
    HRESULT hr = make3(s.gpu, __uuidof(IDCompositionDesktopDevice), (void **)&s.dev); if (FAILED(hr)) { printf("device %08lx\n", hr); return false; }
    hr = s.dev->QueryInterface(odd[0].id, (void **)&s.opener); if (FAILED(hr)) printf("opener %08lx\n", hr); return SUCCEEDED(hr);
}
static HRESULT open(side &s, HANDLE h, REFIID id, void *out) { return ((Opens)(*(void ***)s.opener)[29])(s.opener, h, id, out); }
static void settle() { MSG m; for (int i = 0; i < 12; i++) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(20); } }
static HWND window(int x) { HWND w = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST, L"static", L"dcshare", WS_POPUP | WS_VISIBLE, x, 100, 100, 100, 0, 0, 0, 0); settle(); return w; }
static IDCompositionVisual2 *block(side &s, float r, float g, float b, int size)
{
    IDCompositionVisual2 *v = 0; IDCompositionSurface *f = 0; ID3D11Texture2D *t = 0; ID3D11RenderTargetView *rt = 0; POINT off; float c[4] = {r, g, b, 1};
    s.dev->CreateVisual(&v); s.dev->CreateSurface(size, size, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED, &f);
    if (f && SUCCEEDED(f->BeginDraw(0, __uuidof(ID3D11Texture2D), (void **)&t, &off))) { s.gpu->CreateRenderTargetView(t, 0, &rt); s.ctx->ClearRenderTargetView(rt, c); rt->Release(); t->Release(); f->EndDraw(); v->SetContent(f); f->Release(); }
    return v;
}
static void look(const char *what, int x = 200) { settle(); HDC h = GetDC(0); COLORREF a = GetPixel(h, x + 10, 110), b = GetPixel(h, x + 70, 110); ReleaseDC(0, h); printf("  %s: %06lx %06lx\n", what, a, b); }
// 画布挂在句柄的那一头：只交新画面、哪头都不再提交，窗口要跟着变；画布自己给的句柄也一样；两层套着也一样
static IDXGISwapChain1 *chain(side &s)
{
    IDXGIDevice *x = 0; IDXGIAdapter *ad = 0; IDXGIFactory2 *f = 0; IDXGISwapChain1 *c = 0; s.gpu->QueryInterface(&x); x->GetAdapter(&ad); ad->GetParent(__uuidof(IDXGIFactory2), (void **)&f);
    DXGI_SWAP_CHAIN_DESC1 d = {}; d.Width = d.Height = 100; d.Format = DXGI_FORMAT_B8G8R8A8_UNORM; d.SampleDesc.Count = 1; d.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT; d.BufferCount = 2; d.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL; d.AlphaMode = DXGI_ALPHA_MODE_PREMULTIPLIED;
    HRESULT hr = f->CreateSwapChainForComposition(s.gpu, &d, 0, &c); if (FAILED(hr)) printf("chain %08lx\n", hr); return c;
}
static void fill(side &s, IDXGISwapChain1 *c, float r, float g, float b)
{
    ID3D11Texture2D *t = 0; ID3D11RenderTargetView *v = 0; ID3D11DeviceContext *x = 0; float k[4] = {r, g, b, 1}; c->GetBuffer(0, __uuidof(ID3D11Texture2D), (void **)&t); s.gpu->CreateRenderTargetView(t, 0, &v); s.gpu->GetImmediateContext(&x); x->ClearRenderTargetView(v, k); v->Release(); t->Release(); x->Release(); c->Present(1, 0);
}
int main()
{
    static const GUID mine = {0x7652c85a,0x0df5,0x4567,{0xbc,0xdd,0x81,0x76,0xa3,0x32,0xb9,0x9b}};
    side a = {}, b = {}; HANDLE h = 0, h1 = 0; HRESULT hr; setvbuf(stdout, 0, _IONBF, 0); CoInitializeEx(0, COINIT_APARTMENTTHREADED); SetProcessDPIAware(); dc = LoadLibraryW(L"dcomp.dll"); make2 = (Create)GetProcAddress(dc, "DCompositionCreateDevice2"); make3 = (Create)GetProcAddress(dc, "DCompositionCreateDevice3"); share = (Share)GetProcAddress(dc, (char *)1040);
    if (!make3 || !share || !begin(a) || !begin(b)) { printf("no\n"); return 1; } share(&h); share(&h1);
    HWND w = window(200); IDCompositionTarget *top = 0, *t = 0, *t1 = 0; IDCompositionVisual *v = 0, *v1 = 0; IDCompositionVisual2 *base = block(a, 0, 0, 1, 100), *in = 0; a.dev->CreateTargetForHwnd(w, TRUE, &top); open(a, h, __uuidof(IDCompositionVisual), &v); open(b, h, __uuidof(IDCompositionTarget), &t); if (!v || !t || !top) { printf("no ends\n"); return 1; }
    base->AddVisual(v, TRUE, 0); top->SetRoot(base); a.dev->Commit(); b.dev->CreateVisual(&in); IDXGISwapChain1 *c = chain(b); if (!c) return 1; in->SetContent(c); t->SetRoot(in); fill(b, c, 1, 0, 0); b.dev->Commit(); settle(); settle(); settle(); look("first picture");
    fill(b, c, 0, 1, 0); look("presented, nothing committed"); fill(b, c, 1, 1, 0); look("and once more");
    { IUnknown *q = 0; UINT64 one = 0; hr = c->QueryInterface(mine, (void **)&q); printf("handle side %08lx", hr); if (q) { hr = ((HRESULT (STDMETHODCALLTYPE *)(void *, UINT64 *))(*(void ***)q)[11])(q, &one); printf(" %08lx\n", hr); IUnknown *s = 0; hr = b.dev->CreateSurfaceFromHandle((HANDLE)(UINT_PTR)one, &s); printf("surface %08lx\n", hr); in->SetContent(s); b.dev->Commit(); look("content by the handle"); fill(b, c, 1, 0, 1); look("presented, by the handle"); fill(b, c, 0, 1, 1); look("and once more"); } }
    // 两层
    open(b, h1, __uuidof(IDCompositionVisual), &v1); open(b, h1, __uuidof(IDCompositionTarget), &t1); if (v1 && t1) { IDCompositionVisual2 *deep = 0; b.dev->CreateVisual(&deep); IDXGISwapChain1 *k = chain(b); deep->SetContent(k); t1->SetRoot(deep); t->SetRoot(v1); fill(b, k, 1, 0, 0); b.dev->Commit(); look("two deep"); fill(b, k, 0, 1, 0); look("two deep, presented"); fill(b, c, 1, 0, 0); look("the other one presented"); }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
