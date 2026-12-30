// SPDX-License-Identifier: MIT
// 合成表面的 BeginDraw 肯给哪些接口、设备没带渲染设备时怎么画，和几种「等一帧」是不是真的等。答案在 dcompdraw/。
// 依据：微软「IDCompositionSurface::BeginDraw」「IDCompositionDevice2::CreateSurfaceFactory」「IDCompositionDevice2::WaitForCommitCompletion」
#define _WIN32_WINNT 0x0a00
#include <initguid.h>
#include <windows.h>
#include <d3d11_3.h>
#include <d2d1_2.h>
#include <dxgi1_3.h>
#include <dcomp.h>
#include <dwmapi.h>
#include <stdio.h>
#include <string.h>
typedef HRESULT(WINAPI *Create1)(IDXGIDevice *, REFIID, void **);
typedef HRESULT(WINAPI *Create2)(IUnknown *, REFIID, void **);
typedef HRESULT(WINAPI *MakeD2D)(IDXGIDevice *, const D2D1_CREATION_PROPERTIES *, ID2D1Device **);
static LARGE_INTEGER F;
static double now() { LARGE_INTEGER t; QueryPerformanceCounter(&t); return t.QuadPart * 1000.0 / F.QuadPart; }
static void pump() { MSG m; while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); }
static void settle() { for (int i = 0; i < 20; i++) { pump(); Sleep(20); } }
static ID3D11Device *gpu(ID3D11DeviceContext **ctx) {
    ID3D11Device *d = 0;
    if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &d, 0, ctx)))
        D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &d, 0, ctx);
    return d;
}
static HWND window(int x) {
    HWND w = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, L"dcompdraw", L"dcompdraw", WS_POPUP | WS_VISIBLE, x, 100, 100, 100, 0, 0, GetModuleHandleW(0), 0);
    SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    pump();
    return w;
}
static void pixel(const char *name, int x, int y) {
    HDC h = GetDC(0); COLORREF p = GetPixel(h, x, y); ReleaseDC(0, h);
    printf("%s\t屏上 %06lx\n", name, p);
}
static const struct { const char *name; IID id; } kinds[] = {
#define K(t) {#t, __uuidof(t)}
    K(IUnknown), K(IDXGIObject), K(IDXGIDeviceSubObject), K(IDXGISurface), K(IDXGISurface1), K(IDXGISurface2), K(IDXGIResource), K(IDXGIResource1),
    K(ID3D11DeviceChild), K(ID3D11Resource), K(ID3D11Texture2D), K(ID3D11Texture2D1), K(ID3D11Texture1D), K(ID3D11Device),
    K(ID2D1Resource), K(ID2D1RenderTarget), K(ID2D1DeviceContext), K(ID2D1DeviceContext1), K(ID2D1Bitmap), K(ID2D1Bitmap1), K(ID2D1Device),
    {"IDCompositionSurface", {0xbb8a4953, 0x2c99, 0x4f5a, {0x96, 0xf5, 0x48, 0x19, 0x02, 0x7f, 0xa3, 0xac}}},
#undef K
};
// 每种接口问一回：拿不拿得到、偏移给不给、拿不到以后表面还能不能再开
static void ask(const char *from, IDCompositionSurface *s, bool whole) {
    for (unsigned i = 0; i < sizeof kinds / sizeof *kinds; i++) {
        POINT off = {-9, -9}; void *out = (void *)1; RECT r = {0, 0, 40, 30};
        HRESULT hr = s->BeginDraw(whole ? 0 : &r, kinds[i].id, &out, &off);
        printf("%s\t%s\t%08lx 指针 %d 偏移 %s\n", from, kinds[i].name, hr, out == (void *)1 ? 2 : out != 0, off.x == -9 && off.y == -9 ? "没动" : off.x || off.y ? "有" : "零");
        if (SUCCEEDED(hr)) {
            if (kinds[i].id == __uuidof(ID3D11Texture2D)) {
                D3D11_TEXTURE2D_DESC d; ((ID3D11Texture2D *)out)->GetDesc(&d);
                printf("%s\t纹理\t格式 %d 层 %u 张 %u 采样 %u 用法 %d 绑定 %x 处理器 %x 别的 %x 够大 %d\n", from, d.Format, d.MipLevels, d.ArraySize, d.SampleDesc.Count, d.Usage, d.BindFlags, d.CPUAccessFlags, d.MiscFlags, d.Width >= 40 && d.Height >= 30);
            }
            ((IUnknown *)out)->Release();
        }
        printf("%s\t%s\tEndDraw %08lx\n", from, kinds[i].name, s->EndDraw());
    }
    POINT off; void *out = 0;
    printf("%s\t没给偏移\t%08lx\n", from, s->BeginDraw(0, __uuidof(IDXGISurface), &out, 0));
    if (out) { ((IUnknown *)out)->Release(); s->EndDraw(); }
    printf("%s\t没给指针\t%08lx\n", from, s->BeginDraw(0, __uuidof(IDXGISurface), 0, &off));
    s->EndDraw();
}
static HRESULT fill(IDCompositionSurface *s, ID3D11Device *d, ID3D11DeviceContext *ctx, float r, float g, float b) {
    POINT off; ID3D11Texture2D *t = 0;
    HRESULT hr = s->BeginDraw(0, __uuidof(ID3D11Texture2D), (void **)&t, &off);
    if (FAILED(hr)) return hr;
    ID3D11RenderTargetView *v = 0; float c[4] = {r, g, b, 1};
    d->CreateRenderTargetView(t, 0, &v);
    if (v) { ctx->ClearRenderTargetView(v, c); v->Release(); }
    t->Release();
    return s->EndDraw();
}
int main(int argc, char **argv) {
    const char *part = argc > 1 ? argv[1] : "ask";
    setvbuf(stdout, 0, _IONBF, 0);
    QueryPerformanceFrequency(&F);
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    WNDCLASSW c = {};
    c.lpfnWndProc = DefWindowProcW; c.hInstance = GetModuleHandleW(0); c.lpszClassName = L"dcompdraw";
    RegisterClassW(&c);
    HMODULE lib = LoadLibraryW(L"dcomp.dll");
    Create1 one = (Create1)(void *)GetProcAddress(lib, "DCompositionCreateDevice");
    Create2 two = (Create2)(void *)GetProcAddress(lib, "DCompositionCreateDevice2");
    ID3D11DeviceContext *ctx = 0, *ctx2 = 0; ID3D11Device *d3d = gpu(&ctx);
    IDXGIDevice *dx = 0; d3d->QueryInterface(IID_PPV_ARGS(&dx));
    ID2D1Device *d2d = 0;
    ((MakeD2D)(void *)GetProcAddress(LoadLibraryW(L"d2d1.dll"), "D2D1CreateDevice"))(dx, 0, &d2d);
    IDCompositionDesktopDevice *dev = 0;
    two(0, IID_PPV_ARGS(&dev));
    if (!strcmp(part, "ask")) {
        // 空设备自己建不建得了表面
        IDCompositionSurface *s = 0; IDCompositionVirtualSurface *v = 0;
        printf("空设备\t建表面\t%08lx %d\n", dev->CreateSurface(40, 30, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE, &s), s != 0);
        printf("空设备\t建虚拟表面\t%08lx %d\n", dev->CreateVirtualSurface(40, 30, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE, &v), v != 0);
        IDCompositionDevice *old = 0;
        printf("一代空设备\t建\t%08lx\n", one(0, IID_PPV_ARGS(&old)));
        if (old) printf("一代空设备\t建表面\t%08lx\n", old->CreateSurface(40, 30, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE, &s));
        IDCompositionSurfaceFactory *f = 0;
        printf("工厂\t空\t%08lx\n", dev->CreateSurfaceFactory(0, &f));
        printf("工厂\tDXGI\t%08lx\n", dev->CreateSurfaceFactory(dx, &f)); if (f) f->Release(); f = 0;
        printf("工厂\tD2D\t%08lx\n", dev->CreateSurfaceFactory(d2d, &f));
        if (f) { s = 0; f->CreateSurface(40, 30, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE, &s); if (s) { ask("D2D 工厂的表面", s, true); s->Release(); } f->Release(); }
        f = 0;
        printf("工厂\tD3D11\t%08lx\n", dev->CreateSurfaceFactory(d3d, &f));
        f->CreateSurface(40, 30, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE, &s); ask("D3D11 工厂的表面", s, true); s->Release();
        f->CreateVirtualSurface(400, 300, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED, &v); ask("D3D11 工厂的虚拟表面", v, false); v->Release();
    } else if (!strcmp(part, "mixed")) {
        // 一棵树里两张表面来自两台 D3D11 设备
        ID3D11Device *other = gpu(&ctx2);
        IDCompositionSurfaceFactory *f = 0, *g = 0; IDCompositionSurface *a = 0, *b = 0;
        dev->CreateSurfaceFactory(d3d, &f); dev->CreateSurfaceFactory(other, &g);
        f->CreateSurface(100, 100, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE, &a);
        g->CreateSurface(50, 50, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE, &b);
        IDCompositionTarget *t = 0; IDCompositionVisual2 *root = 0, *child = 0;
        dev->CreateTargetForHwnd(window(100), TRUE, &t); dev->CreateVisual(&root); dev->CreateVisual(&child);
        root->SetContent(a); child->SetContent(b); root->AddVisual(child, FALSE, 0); t->SetRoot(root);
        printf("两台设备\t画\t%08lx %08lx\n", fill(a, d3d, ctx, 1, 0, 0), fill(b, other, ctx2, 0, 0, 1));
        printf("两台设备\t提交\t%08lx\n", dev->Commit());
        printf("两台设备\t等\t%08lx\n", dev->WaitForCommitCompletion());
        settle(); pixel("两台设备\t外面", 180, 180); pixel("两台设备\t里面", 120, 120);
        // 空设备的窗口：没有画过的表面、空树、改了位置再提交
        IDCompositionTarget *t2 = 0; IDCompositionVisual2 *lone = 0; IDCompositionSurface *raw = 0;
        dev->CreateTargetForHwnd(window(300), TRUE, &t2); dev->CreateVisual(&lone);
        f->CreateSurface(100, 100, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE, &raw);
        lone->SetContent(raw); t2->SetRoot(lone);
        printf("没画过\t提交\t%08lx\n", dev->Commit()); printf("没画过\t等\t%08lx\n", dev->WaitForCommitCompletion());
        printf("没画过\t画\t%08lx\n", fill(raw, d3d, ctx, 0, 1, 0)); dev->Commit(); dev->WaitForCommitCompletion(); settle(); pixel("没画过\t画了", 350, 150);
        lone->SetOffsetX(50.f); printf("挪\t提交\t%08lx\n", dev->Commit()); dev->WaitForCommitCompletion(); settle(); pixel("挪\t右边", 390, 150);
        t2->SetRoot(0); printf("空树\t提交\t%08lx\n", dev->Commit()); printf("空树\t等\t%08lx\n", dev->WaitForCommitCompletion());
    } else {
        IDCompositionSurfaceFactory *f = 0; IDCompositionVirtualSurface *s = 0; IDCompositionTarget *t = 0; IDCompositionVisual2 *v = 0;
        dev->CreateSurfaceFactory(d3d, &f); f->CreateVirtualSurface(100, 100, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE, &s);
        HWND w = window(100);
        dev->CreateTargetForHwnd(w, TRUE, &t); dev->CreateVisual(&v); v->SetContent(s); t->SetRoot(v);
        fill(s, d3d, ctx, 1, 0, 0); dev->Commit(); dev->WaitForCommitCompletion(); settle();
        const int n = 60; double from;
        // 屏幕的刷新率各台不同，只分立刻回和等得到刷新两种
#define TIME(name, body) from = now(); for (int i = 0; i < n; i++) { body; } printf("等\t%s\t立刻 %d\n", name, (now() - from) / n < 2);
        {
            TIME("没有新提交", dev->WaitForCommitCompletion())
            TIME("空提交", (dev->Commit(), dev->WaitForCommitCompletion()))
            TIME("挪一点", (v->SetOffsetX((float)(i & 1)), dev->Commit(), dev->WaitForCommitCompletion()))
            TIME("挪一点等两回", (v->SetOffsetX((float)(i & 1)), dev->Commit(), dev->WaitForCommitCompletion(), dev->WaitForCommitCompletion()))
            TIME("重画", (fill(s, d3d, ctx, i & 1, 0, 1), dev->Commit(), dev->WaitForCommitCompletion()))
            TIME("重画不等", (fill(s, d3d, ctx, i & 1, 0, 1), dev->Commit()))
            TIME("DwmFlush", DwmFlush())
            TIME("提交了再 DwmFlush", (v->SetOffsetX((float)(i & 1)), dev->Commit(), DwmFlush()))
        }
        // Windows 11 起的合成时钟
        typedef DWORD(WINAPI *Clock)(UINT, const HANDLE *, DWORD);
        Clock clock = (Clock)(void *)GetProcAddress(lib, "DCompositionWaitForCompositorClock");
        printf("合成时钟\t有没有\t%d\n", clock != 0);
        if (clock) { TIME("合成时钟", clock(0, 0, INFINITE)) HANDLE e = CreateEventW(0, TRUE, TRUE, 0); printf("合成时钟\t事件\t%lu\n", clock(1, &e, INFINITE)); ResetEvent(e); printf("合成时钟\t零毫秒\t%lu\n", clock(1, &e, 0)); printf("合成时钟\t没响的事件\t%lu\n", clock(1, &e, 1000)); }
        const char *names[] = {"DCompositionBoostCompositorClock", "DCompositionGetFrameId", "DCompositionGetStatistics", "DCompositionGetTargetStatistics", "DCompositionAttachMouseWheelToHwnd"};
        for (int i = 0; i < 5; i++) printf("导出\t%s\t%d\n", names[i], GetProcAddress(lib, names[i]) != 0);
    }
    puts("END");
}
