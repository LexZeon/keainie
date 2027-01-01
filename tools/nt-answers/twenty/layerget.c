/* 文档「UpdateLayeredWindow」：头一回带着图，后面只换透明度、只换位置（不带图）。画出来的图要一直在。另一种：图从 Direct2D 画到的 DXGI 表面的 GetDC 来 */
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <stdio.h>
#include <stdlib.h>
static DWORD at(int x, int y) { HDC s = GetDC(NULL); DWORD c = GetPixel(s, x, y); ReleaseDC(NULL, s); return c; }
static void wait(int ms) { MSG m; DWORD t = GetTickCount(); while (GetTickCount() - t < ms) { while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(5); } }
int main(int argc, char **argv) {
    WNDCLASSA c = {0}; HWND w, back; POINT p = {300, 300}, z = {0, 0}; SIZE s = {100, 80}; BLENDFUNCTION b = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA}; BOOL ok; int kind = argc > 1 ? atoi(argv[1]) : 0;
    c.lpfnWndProc = DefWindowProcA; c.lpszClassName = "layer"; c.hbrBackground = GetStockObject(WHITE_BRUSH); RegisterClassA(&c);
    back = CreateWindowExA(WS_EX_TOPMOST, "layer", "", WS_POPUP | WS_VISIBLE, 250, 250, 300, 300, 0, 0, 0, 0); UpdateWindow(back);
    w = CreateWindowExA(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, "layer", "", WS_POPUP, 0, 0, 0, 0, 0, 0, 0, 0); wait(300);
    HDC src; HBITMAP dib = 0; IDXGISurface1 *surface = NULL; HRESULT h = 0;
    if (kind == 0) { BITMAPINFO i = {{sizeof(BITMAPINFOHEADER), 100, -80, 1, 32}}; DWORD *bits; src = CreateCompatibleDC(0); dib = CreateDIBSection(src, &i, 0, (void **)&bits, 0, 0); for (int k = 0; k < 8000; k++) bits[k] = 0xff2040c0; SelectObject(src, dib); }
    else {
        ID3D11Device *d; ID3D11DeviceContext *x; ID3D11RenderTargetView *v; IDXGISwapChain1 *chain = NULL; ID3D11Texture2D *t = NULL; FLOAT red[4] = {0xc0 / 255.0f, 0x40 / 255.0f, 0x20 / 255.0f, 1};
        h = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &d, NULL, &x); if (h) h = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &d, NULL, &x);
        if (kind == 1) { D3D11_TEXTURE2D_DESC td = {100, 80, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, 0, D3D11_RESOURCE_MISC_GDI_COMPATIBLE}; h = ID3D11Device_CreateTexture2D(d, &td, NULL, &t); }
        else { IDXGIDevice1 *gd; IDXGIAdapter *ga; IDXGIFactory2 *gf; DXGI_SWAP_CHAIN_DESC1 sd = {100, 80, DXGI_FORMAT_B8G8R8A8_UNORM, FALSE, {1, 0}, DXGI_USAGE_RENDER_TARGET_OUTPUT, 1, DXGI_SCALING_STRETCH, DXGI_SWAP_EFFECT_DISCARD, DXGI_ALPHA_MODE_UNSPECIFIED, DXGI_SWAP_CHAIN_FLAG_GDI_COMPATIBLE}; ID3D11Device_QueryInterface(d, &IID_IDXGIDevice1, (void **)&gd); IDXGIDevice1_GetAdapter(gd, &ga); IDXGIAdapter_GetParent(ga, &IID_IDXGIFactory2, (void **)&gf); h = IDXGIFactory2_CreateSwapChainForHwnd(gf, (IUnknown *)d, w, &sd, NULL, NULL, &chain); printf("画布 %lx\n", h); if (chain) h = IDXGISwapChain1_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&t); }
        printf("贴图 %lx\n", h); ID3D11Device_CreateRenderTargetView(d, (ID3D11Resource *)t, NULL, &v); ID3D11DeviceContext_ClearRenderTargetView(x, v, red); ID3D11DeviceContext_OMSetRenderTargets(x, 0, NULL, NULL);
        ID3D11Texture2D_QueryInterface(t, &IID_IDXGISurface1, (void **)&surface); h = IDXGISurface1_GetDC(surface, FALSE, &src); printf("取画布 %lx\n", h); printf("读 %lx\n", GetPixel(src, 5, 5));
    }
    ok = UpdateLayeredWindow(w, NULL, &p, &s, src, &z, 0, &b, ULW_ALPHA); printf("头一回 %d\n", ok); if (surface) IDXGISurface1_ReleaseDC(surface, NULL);
    ShowWindow(w, SW_SHOWNOACTIVATE); wait(400); printf("颜色 %lx\n", at(350, 340));
    b.SourceConstantAlpha = 128; SetLastError(7); ok = UpdateLayeredWindow(w, NULL, NULL, NULL, NULL, NULL, 0, &b, ULW_ALPHA); printf("只换透明度 %d %lu\n", ok, ok ? 0 : GetLastError()); wait(400); { DWORD x = at(350, 340); printf("一半 %d\n", abs((int)(x & 255) - 0xdf) < 4 && abs((int)(x >> 8 & 255) - 0x9f) < 4); }
    b.SourceConstantAlpha = 255; ok = UpdateLayeredWindow(w, NULL, NULL, NULL, NULL, NULL, 0, &b, ULW_ALPHA); wait(400); printf("换回 %lx\n", at(350, 340));
    p.x = 400; SetLastError(7); ok = UpdateLayeredWindow(w, NULL, &p, NULL, NULL, NULL, 0, NULL, 0); printf("只搬 %d %lu\n", ok, ok ? 0 : GetLastError()); wait(300); printf("颜色 %lx %lx\n", at(350, 340), at(450, 340));
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
