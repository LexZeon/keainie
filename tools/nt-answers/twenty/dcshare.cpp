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
typedef HRESULT(__stdcall *Slot)(void *, void *, void *, void *, void *, void *);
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
static HRESULT slot(IUnknown *u, int k, void *a = 0, void *b = 0, void *c = 0, void *d = 0, void *e = 0) { return ((Slot)(*(void ***)u)[k])(u, a, b, c, d, e); }
struct side { ID3D11Device *gpu; ID3D11DeviceContext *ctx; IDCompositionDesktopDevice *dev; IUnknown *opener; };
static HMODULE dc; static Create make2, make3; static Share share;
static bool begin(side &s)
{
    if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &s.gpu, 0, &s.ctx))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &s.gpu, 0, &s.ctx);
    HRESULT hr = make3(s.gpu, __uuidof(IDCompositionDesktopDevice), (void **)&s.dev); if (FAILED(hr)) { printf("device %08lx\n", hr); return false; }
    hr = s.dev->QueryInterface(odd[0].id, (void **)&s.opener); if (FAILED(hr)) printf("opener %08lx\n", hr); return SUCCEEDED(hr);
}
static HRESULT open(side &s, HANDLE h, REFIID id, void *out) { return slot(s.opener, 29, h, (void *)&id, out); }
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
int main()
{
    side a = {}, b = {}; HANDLE h = 0, plain = 0, event = CreateEventW(0, 0, 0, 0); HRESULT hr;
    setvbuf(stdout, 0, _IONBF, 0); CoInitializeEx(0, COINIT_APARTMENTTHREADED); SetProcessDPIAware(); dc = LoadLibraryW(L"dcomp.dll"); make2 = (Create)GetProcAddress(dc, "DCompositionCreateDevice2"); make3 = (Create)GetProcAddress(dc, "DCompositionCreateDevice3"); share = (Share)GetProcAddress(dc, (char *)1040);
    if (!make3 || !share) { printf("no exports\n"); return 1; } bool ok = begin(a) && begin(b); has("desktop device", a.dev); has("gpu", a.gpu); if (!ok) return 1;
    { IDCompositionDevice *d = 0; IDXGIDevice *x = 0; a.gpu->QueryInterface(&x); DCompositionCreateDevice(x, __uuidof(IDCompositionDevice), (void **)&d); has("old device", d); ID2D1Device *dd = 0; ID2D1DeviceContext *dx = 0; ID2D1Factory *fa = 0; ((HRESULT(WINAPI *)(IDXGIDevice *, const void *, ID2D1Device **))GetProcAddress(LoadLibraryW(L"d2d1.dll"), "D2D1CreateDevice"))(x, 0, &dd); has("drawing device", dd); if (dd) { dd->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dx); dd->GetFactory(&fa); } has("drawing context", dx); has("drawing factory", fa); IDCompositionVisual2 *v = 0; a.dev->CreateVisual(&v); has("visual", v); IDCompositionDesktopDevice *n = 0; hr = make3(0, __uuidof(IDCompositionDesktopDevice), (void **)&n); printf("without a gpu %08lx\n", hr); has("device without a gpu", n); }
    hr = share(&h); printf("handle %08lx %d\n", hr, h != 0); DCompositionCreateSurfaceHandle(COMPOSITIONOBJECT_ALL_ACCESS, 0, &plain);
    // 哪种句柄、哪种接口开得了
    { static const struct { const char *name; GUID id; } ids[] = {{"IUnknown", __uuidof(IUnknown)}, {"target", __uuidof(IDCompositionTarget)}, {"visual", __uuidof(IDCompositionVisual)}, {"visual2", __uuidof(IDCompositionVisual2)}, {"visual3", {0x2775f462, 0xb6c1, 0x4015, {0xb0, 0xbe, 0xb3, 0xe7, 0xd6, 0xa4, 0x97, 0x6d}}}, {"surface", __uuidof(IDCompositionSurface)}};
      HANDLE hs[] = {h, plain, event, 0}; const char *names[] = {"shared", "surface handle", "event", "null"};
      for (int k = 0; k < 4; k++) for (auto &i : ids) { HANDLE one = hs[k]; if (!k) share(&one); IUnknown *u = (IUnknown *)1; hr = open(a, one, i.id, &u); printf("open %s as %s: %08lx, %s\n", names[k], i.name, hr, u == (IUnknown *)1 ? "untouched" : u ? "given" : "null"); if (SUCCEEDED(hr) && u > (IUnknown *)1) u->Release(); }
      printf("nowhere to put it: %08lx\n", open(a, h, __uuidof(IDCompositionVisual), 0)); }
    // 一头设根，另一头在窗口里
    HWND w = window(200); IDCompositionTarget *top = 0, *t = 0, *again = 0; IDCompositionVisual *v = 0, *v2 = 0; IDCompositionVisual2 *red = block(b, 1, 0, 0, 100), *green = block(b, 0, 1, 0, 50), *base = block(a, 0, 0, 1, 100);
    hr = a.dev->CreateTargetForHwnd(w, TRUE, &top); printf("window target %08lx\n", hr); hr = open(a, h, __uuidof(IDCompositionVisual), &v); printf("visual end %08lx\n", hr); if (!v || !top) return 1;
    base->AddVisual(v, TRUE, 0); top->SetRoot(base); a.dev->Commit(); look("nothing at the other end");
    hr = open(b, h, __uuidof(IDCompositionTarget), &t); printf("target end %08lx\n", hr); if (!t) return 1; look("opened, no root");
    hr = t->SetRoot(red); printf("root %08lx\n", hr); look("root set, not committed"); b.dev->Commit(); look("committed at the target end only");
    a.dev->Commit(); look("committed at both ends");
    red->SetOffsetX(50.0f); b.dev->Commit(); look("moved inside"); v->SetOffsetX(-50.0f); a.dev->Commit(); look("moved outside"); v->SetOffsetX(0.0f); red->SetOffsetX(0.0f); a.dev->Commit(); b.dev->Commit(); look("back");
    t->SetRoot(green); b.dev->Commit(); look("another root");
    hr = v->AddVisual(block(a, 1, 1, 0, 30), TRUE, 0); printf("a child on the visual end %08lx\n", hr); a.dev->Commit(); look("with a child"); v->RemoveAllVisuals(); a.dev->Commit();
    { IDCompositionSurface *f = 0; a.dev->CreateSurface(20, 20, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED, &f); hr = v->SetContent(f); printf("content on the visual end %08lx\n", hr); a.dev->Commit(); look("after content"); hr = v->SetContent(0); printf("content away %08lx\n", hr); a.dev->Commit(); look("after content away"); }
    // 开第二回
    hr = open(b, h, __uuidof(IDCompositionTarget), &again); printf("a second target end, same device %08lx\n", hr); if (again) { again->SetRoot(red); b.dev->Commit(); look("root by the second"); again->SetRoot(0); again->Release(); again = 0; b.dev->Commit(); look("second gone"); }
    hr = open(a, h, __uuidof(IDCompositionTarget), &again); printf("a second target end, other device %08lx\n", hr); if (again) { again->Release(); again = 0; }
    t->SetRoot(red); b.dev->Commit(); hr = open(a, h, __uuidof(IDCompositionVisual), &v2); printf("a second visual end %08lx\n", hr);
    if (v2) { HWND w2 = window(400); IDCompositionTarget *top2 = 0; hr = a.dev->CreateTargetForHwnd(w2, TRUE, &top2); if (top2) { top2->SetRoot(v2); a.dev->Commit(); } look("first window"); look("second window", 400); DestroyWindow(w2); }
    CloseHandle(h); look("handle closed"); red->SetOffsetX(50.0f); b.dev->Commit(); look("moved after the handle is closed"); red->SetOffsetX(0.0f); b.dev->Commit();
    t->SetRoot(0); b.dev->Commit(); look("no root"); t->SetRoot(red); b.dev->Commit(); look("root again"); t->Release(); look("target end let go"); b.dev->Commit(); look("and committed"); a.dev->Commit(); look("and committed outside");
    // 两层：可视块那一头里面再套一个
    { HANDLE h1 = 0, h2 = 0; IDCompositionVisual *v1 = 0, *vv = 0; IDCompositionTarget *t1 = 0, *tt = 0; share(&h1); share(&h2); open(a, h1, __uuidof(IDCompositionVisual), &v1); open(a, h2, __uuidof(IDCompositionVisual), &vv); hr = open(a, h2, __uuidof(IDCompositionTarget), &tt); printf("both ends on one device %08lx\n", hr); if (tt && v1 && vv) { top->SetRoot(vv); tt->SetRoot(v1); a.dev->Commit(); open(b, h1, __uuidof(IDCompositionTarget), &t1); if (t1) { t1->SetRoot(red); b.dev->Commit(); } look("two in a row"); } }
    // 登记事件、帧的统计
    { IUnknown *u = 0; if (SUCCEEDED(a.dev->QueryInterface(odd[2].id, (void **)&u))) { hr = slot(u, 8, event); printf("event %08lx, at once %d", hr, WaitForSingleObject(event, 200) == 0); a.dev->Commit(); printf(", after an empty commit %d", WaitForSingleObject(event, 500) == 0); base->SetOffsetX(3.0f); a.dev->Commit(); printf(", after a change %d\n", WaitForSingleObject(event, 500) == 0); } }
    { IUnknown *u = 0; if (SUCCEEDED(a.dev->QueryInterface(odd[1].id, (void **)&u))) for (int k = 0; k < 4; k++) { BYTE s[256]; memset(s, 0xcc, sizeof s); hr = slot(u, 46, s, 0, (void *)(INT_PTR)k); printf("numbers %d: %08lx, written", k, hr); for (int i = 0; i < 256; i += 4) if (*(DWORD *)(s + i) != 0xcccccccc) printf(" %d", i); printf("\n"); } }
    printf("done\n"); return 0;
}
