// SPDX-License-Identifier: MIT
// 合成器的图（IDCompositionSurface）改大小：公开的接口只有虚拟图有 Resize，平常的图靠一个没有公开文档的接口
// {5680c979-…} 的第 11 格（宽、高）。WinUI 3 的窗口每改一次大小、每弹一个框都叫它。
// 参数：who 谁认这个接口；sizes 给什么大小答什么；busy 画到一半；keep 改完以后旧的内容还在不在。
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <dcomp.h>
#include <stdio.h>
#include <string.h>
#ifdef __CRT_UUID_DECL
__CRT_UUID_DECL(IDCompositionTarget, 0xeacdd04c, 0x117e, 0x4e17, 0x88, 0xf4, 0xd1, 0xb1, 0x2b, 0x0e, 0x3d, 0x89)
__CRT_UUID_DECL(IDCompositionVisual, 0x4d93059d, 0x097b, 0x4651, 0x9a, 0x60, 0xf0, 0xf2, 0x51, 0x16, 0xe2, 0xf3)
__CRT_UUID_DECL(IDCompositionSurface, 0xbb8a4953, 0x2c99, 0x4f5a, 0x96, 0xf5, 0x48, 0x19, 0x02, 0x7f, 0xa3, 0xac)
#endif
static const GUID sized = {0x5680c979, 0x14c8, 0x48b5, {0x8b, 0x92, 0x32, 0x47, 0x37, 0x9f, 0xd9, 0x07}};
static ID3D11Device *gpu; static ID3D11DeviceContext *ctx; static IDCompositionDevice *dev; static IDCompositionTarget *target; static IDCompositionVisual *root; static HWND win;
static HRESULT size(IUnknown *u, UINT w, UINT h)
{
    void *p = 0; HRESULT hr = u->QueryInterface(sized, &p); if (FAILED(hr)) return hr;
    hr = ((HRESULT (STDMETHODCALLTYPE *)(void *, UINT, UINT))(*(void ***)p)[11])(p, w, h); ((IUnknown *)p)->Release(); return hr;
}
static IDCompositionSurface *make(UINT w, UINT h, DXGI_ALPHA_MODE a = DXGI_ALPHA_MODE_PREMULTIPLIED) { IDCompositionSurface *s = 0; HRESULT hr = dev->CreateSurface(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, a, &s); if (FAILED(hr)) printf("make %u %u %08lx\n", w, h, hr); return s; }
static HRESULT paint(IDCompositionSurface *s, const RECT *r, float red, float green, float blue, UINT w, UINT h)
{
    ID3D11Texture2D *t = 0; POINT at = {0}; HRESULT hr = s->BeginDraw(r, __uuidof(ID3D11Texture2D), (void **)&t, &at); if (FAILED(hr)) return hr;
    ID3D11Texture2D *flat = 0; D3D11_TEXTURE2D_DESC d = {w, h, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET}; float c[4] = {red, green, blue, 1}; ID3D11RenderTargetView *v = 0;
    gpu->CreateTexture2D(&d, 0, &flat); gpu->CreateRenderTargetView(flat, 0, &v); ctx->ClearRenderTargetView(v, c); ctx->CopySubresourceRegion(t, 0, at.x, at.y, 0, flat, 0, 0); v->Release(); flat->Release(); t->Release(); return s->EndDraw();
}
static void settle() { for (int i = 0; i < 25; i++) { MSG m; while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(20); } }
static void look(const char *what, BOOL commit = TRUE)
{
    static const int at[][2] = {{4, 4}, {28, 4}, {4, 28}, {28, 28}, {36, 4}, {4, 36}, {60, 60}, {90, 90}}; if (commit) { dev->Commit(); dev->WaitForCommitCompletion(); } settle();
    HDC s = GetDC(0), m = CreateCompatibleDC(s); HBITMAP b = CreateCompatibleBitmap(s, 128, 128); SelectObject(m, b); POINT o = {0, 0}; ClientToScreen(win, &o); BitBlt(m, 0, 0, 128, 128, s, o.x, o.y, SRCCOPY); printf("%s:", what);
    for (int i = 0; i < 8; i++) printf(" %06lx", GetPixel(m, at[i][0], at[i][1])); printf("\n"); DeleteDC(m); DeleteObject(b); ReleaseDC(0, s);
}
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) { if (m == WM_ERASEBKGND) { RECT r; GetClientRect(w, &r); HBRUSH h = CreateSolidBrush(RGB(9, 99, 9)); FillRect((HDC)a, &r, h); DeleteObject(h); return 1; } return DefWindowProcA(w, m, a, b); }
int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0); const char *do_ = argc > 1 ? argv[1] : "who"; IDXGIDevice *x = 0; WNDCLASSA c = {0}; c.lpfnWndProc = proc; c.lpszClassName = "surfsize"; RegisterClassA(&c);
    if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &gpu, 0, &ctx))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &gpu, 0, &ctx);
    gpu->QueryInterface(__uuidof(IDXGIDevice), (void **)&x); DCompositionCreateDevice(x, __uuidof(IDCompositionDevice), (void **)&dev); if (!dev) { printf("no device\n"); return 0; }
    win = CreateWindowExA(WS_EX_TOPMOST, "surfsize", "surfsize", WS_POPUP | WS_VISIBLE, 50, 50, 128, 128, 0, 0, 0, 0); dev->CreateTargetForHwnd(win, TRUE, &target); dev->CreateVisual(&root); target->SetRoot(root); settle();
    if (!strcmp(do_, "who")) {
        IDCompositionVirtualSurface *v = 0; IDCompositionSurface *s = make(32, 32); void *p = 0; dev->CreateVirtualSurface(32, 32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED, &v);
        printf("device %08lx visual %08lx target %08lx\n", dev->QueryInterface(sized, &p), root->QueryInterface(sized, &p), target->QueryInterface(sized, &p));
        HRESULT hr = s->QueryInterface(sized, &p); printf("surface %08lx, same pointer %d", hr, p == s); if (p) { IUnknown *a = 0, *b = 0; s->QueryInterface(__uuidof(IUnknown), (void **)&a); ((IUnknown *)p)->QueryInterface(__uuidof(IUnknown), (void **)&b); printf(", one object %d", a == b); void *q = 0; printf(", back %08lx", ((IUnknown *)p)->QueryInterface(__uuidof(IDCompositionSurface), &q)); s->AddRef(); int n = s->Release(); ((IUnknown *)p)->Release(); s->AddRef(); printf(", counts %d %d", n, (int)s->Release()); } printf("\n");
        p = 0; hr = v->QueryInterface(sized, &p); printf("virtual %08lx", hr); if (p) { IUnknown *a = 0, *b = 0; v->QueryInterface(__uuidof(IUnknown), (void **)&a); ((IUnknown *)p)->QueryInterface(__uuidof(IUnknown), (void **)&b); printf(", one object %d", a == b); } printf("\n");
    } else if (!strcmp(do_, "sizes")) {
        static const UINT z[][2] = {{32, 32}, {64, 48}, {16, 16}, {1, 1}, {0, 0}, {0, 32}, {32, 0}, {16384, 1}, {16385, 1}, {1, 16385}, {0x7fffffff, 1}, {0xffffffff, 0xffffffff}, {40, 40}};
        IDCompositionSurface *s = make(32, 32); for (int i = 0; i < 13; i++) { UINT w = z[i][0], h = z[i][1]; printf("%x %x: %08lx", w, h, size(s, w, h)); RECT r = {0, 0, 40, 40}; HRESULT hr = paint(s, &r, 1, 0, 0, 40, 40); printf(", draw 40 by 40 %08lx\n", hr); }
        static const UINT edge[] = {0x4000, 0x4001, 0x8000, 0x10000, 0xffffff, 0x1000000, 0x1000001, 0x2000000, 0x40000000, 0x7ffffffe}; printf("wide:"); for (int i = 0; i < 10; i++) printf(" %x %08lx", edge[i], size(s, edge[i], 1)); printf("\nhigh:"); for (int i = 0; i < 10; i++) printf(" %x %08lx", edge[i], size(s, 1, edge[i])); printf("\n");
        s = make(32, 32); printf("never drawn: %08lx", size(s, 48, 48)); RECT half = {0, 0, 24, 24}, whole = {0, 0, 48, 48}; printf(", part first %08lx", paint(s, &half, 1, 0, 0, 24, 24)); printf(", whole %08lx\n", paint(s, &whole, 1, 0, 0, 48, 48));
        s = make(32, 32); paint(s, 0, 1, 0, 0, 32, 32); printf("drawn: %08lx", size(s, 48, 48)); printf(", part first %08lx\n", paint(s, &half, 1, 0, 0, 24, 24));
    } else if (!strcmp(do_, "busy")) {
        IDCompositionSurface *s = make(32, 32); ID3D11Texture2D *t = 0; POINT at; printf("begin %08lx", s->BeginDraw(0, __uuidof(ID3D11Texture2D), (void **)&t, &at)); printf(", size %08lx", size(s, 64, 64)); printf(", suspend %08lx", s->SuspendDraw()); printf(", size %08lx", size(s, 64, 64)); printf(", resume %08lx", s->ResumeDraw());
        if (t) t->Release(); printf(", end %08lx", s->EndDraw()); printf(", size %08lx", size(s, 64, 64)); RECT r = {0, 0, 64, 64}; printf(", draw %08lx\n", paint(s, &r, 0, 1, 0, 64, 64));
    } else if (!strcmp(do_, "keep")) {
        DXGI_ALPHA_MODE modes[] = {DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_ALPHA_MODE_IGNORE};
        for (int m = 0; m < 2; m++) { IDCompositionSurface *s = make(32, 32, modes[m]); RECT r; root->SetContent(s); paint(s, 0, 1, 0, 0, 32, 32); look("red 32"); printf("bigger %08lx\n", size(s, 64, 64)); look("not committed", FALSE); look("before drawing");
            r = {0, 0, 16, 16}; printf("corner %08lx\n", paint(s, &r, 0, 0, 1, 16, 16)); look("a blue corner"); r = {0, 0, 64, 64}; printf("whole %08lx\n", paint(s, &r, 0, 0, 1, 64, 64)); look("all blue"); r = {32, 32, 64, 64}; printf("part %08lx\n", paint(s, &r, 1, 1, 0, 32, 32)); look("a yellow corner");
            printf("smaller %08lx\n", size(s, 32, 32)); look("smaller"); printf("bigger %08lx\n", size(s, 64, 64)); look("and bigger"); r = {0, 0, 64, 64}; paint(s, &r, 0, 1, 1, 64, 64); look("drawn again"); printf("same size %08lx\n", size(s, 64, 64)); look("same size"); root->SetContent(0); }
    }
    printf("done\n"); return 0;
}
