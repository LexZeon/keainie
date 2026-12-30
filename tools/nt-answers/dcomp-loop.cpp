// SPDX-License-Identifier: MIT
// Avalonia 11/12 退到 DirectComposition 那条路时的次序：桌面设备、窗口目标、虚拟表面、BeginDraw 要 ID3D11Texture2D、Commit，
// 拿 WaitForCommitCompletion 当节拍器（没有新的提交也一直等）。看画面在不在、那一等是不是立刻回。答案在 dcomp-loop/。
// 依据：微软「IDCompositionDevice2::WaitForCommitCompletion」「IDCompositionSurface::BeginDraw」；次序照 Avalonia（MIT）DirectCompositionConnection.cs
#define _WIN32_WINNT 0x0a00
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <dcomp.h>
#include <stdio.h>
#include <string.h>
#include <dwmapi.h>
static LARGE_INTEGER F;
static double now() { LARGE_INTEGER t; QueryPerformanceCounter(&t); return t.QuadPart * 1000.0 / F.QuadPart; }
static void pump() { MSG m; while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); }
typedef HRESULT(WINAPI *create2)(IUnknown *, REFIID, void **);
int main(int argc, char **argv) {
    QueryPerformanceFrequency(&F);
    bool none = argc > 1 && !strcmp(argv[1], "nr"); // WS_EX_NOREDIRECTIONBITMAP，Avalonia 一直带着
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    WNDCLASSW c = {};
    c.lpfnWndProc = DefWindowProcW; c.hInstance = GetModuleHandleW(0); c.lpszClassName = L"dcomploop";
    RegisterClassW(&c);
    HWND w = CreateWindowExW(none ? WS_EX_NOREDIRECTIONBITMAP : 0, c.lpszClassName, L"dcomp", WS_POPUP | WS_VISIBLE, 100, 100, 200, 200, 0, 0, c.hInstance, 0);
    pump();
    IDCompositionDesktopDevice *dev = 0; IDCompositionTarget *target = 0; IDCompositionVisual2 *visual = 0;
    create2 make = (create2)GetProcAddress(LoadLibraryW(L"dcomp.dll"), "DCompositionCreateDevice2");
    printf("建设备\t%08lx\n", make(0, IID_PPV_ARGS(&dev)));
    printf("建目标\t%08lx\n", dev->CreateTargetForHwnd(w, FALSE, &target));
    printf("建视觉\t%08lx\n", dev->CreateVisual(&visual));
    printf("挂根\t%08lx\n", target->SetRoot(visual));
    double t = now(); int n = 0;
    for (; n < 60; n++) dev->WaitForCommitCompletion();
    printf("还没提交过，等 60 回\t立刻 %d\n", now() - t < 120);
    ID3D11Device *d3d = 0; ID3D11DeviceContext *ctx = 0;
    HRESULT hr = D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &d3d, 0, &ctx);
    if (FAILED(hr)) hr = D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &d3d, 0, &ctx);
    printf("D3D11\t%08lx\n", hr);
    IDCompositionSurfaceFactory *f = 0; IDCompositionVirtualSurface *s = 0;
    printf("表面工厂\t%08lx\n", dev->CreateSurfaceFactory(d3d, &f));
    printf("虚拟表面\t%08lx\n", f ? f->CreateVirtualSurface(200, 200, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE, &s) : E_FAIL);
    if (!s) return 1;
    for (int k = 0; k < 3; k++) {
        printf("第%d帧/放上去\t%08lx\n", k, visual->SetContent(s));
        RECT r = {0, 0, 200, 200}; POINT off = {-9, -9}; ID3D11Texture2D *tex = 0;
        hr = s->BeginDraw(&r, IID_ID3D11Texture2D, (void **)&tex, &off);
        printf("第%d帧/BeginDraw\t%08lx %d\n", k, hr, off.x >= 0);
        if (tex) {
            D3D11_TEXTURE2D_DESC d; tex->GetDesc(&d);
            printf("第%d帧/纹理\t格式 %d 绑定 %x\n", k, d.Format, d.BindFlags);
            ID3D11RenderTargetView *v = 0; float color[4] = {k == 0 ? 1.f : 0.f, k == 1 ? 1.f : 0.f, k == 2 ? 1.f : 0.f, 1.f};
            printf("第%d帧/视图\t%08lx\n", k, d3d->CreateRenderTargetView(tex, 0, &v));
            if (v) { ctx->ClearRenderTargetView(v, color); v->Release(); }
            tex->Release();
        }
        printf("第%d帧/EndDraw\t%08lx\n", k, s->EndDraw());
        printf("第%d帧/Commit\t%08lx\n", k, dev->Commit());
        hr = dev->WaitForCommitCompletion();
        printf("第%d帧/等\t%08lx\n", k, hr);
        for (int i = 0; i < 20; i++) { pump(); Sleep(20); }
        HDC h = GetDC(0); COLORREF p = GetPixel(h, 200, 200); ReleaseDC(0, h);
        printf("第%d帧/屏上\t%06lx\n", k, p);
    }
    for (int round = 0; round < 3; round++) {
        t = now(); for (n = 0; n < 60; n++) dev->WaitForCommitCompletion();
        printf("没有新的提交，等 60 回\t立刻 %d\n", now() - t < 120);
    }
    t = now(); for (n = 0; n < 60; n++) { dev->Commit(); dev->WaitForCommitCompletion(); }
    printf("空着提交再等，60 回\t立刻 %d\n", now() - t < 120);
    t = now(); for (n = 0; n < 60; n++) DwmFlush();
    printf("DwmFlush 60 回\t立刻 %d\n", now() - t < 120);
    puts("END");
    return 0;
}
