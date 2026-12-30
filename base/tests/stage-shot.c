/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* childview.c 的「盖住一角」。父进程建三扇窗口，第二个进程只有接到的 HWND。
 * 微软 GetDC、D3D11CreateDeviceAndSwapChain、IDXGISwapChain::Present。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <d3d11.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void fill(HWND window, COLORREF color) {
    RECT r;
    HDC dc = GetDC(window);
    HBRUSH brush = CreateSolidBrush(color);
    GetClientRect(window, &r);
    FillRect(dc, &r, brush);
    ReleaseDC(window, dc);
    DeleteObject(brush);
}
static void pump(void) {
    MSG m;
    while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
    Sleep(10);
}
static int paint(HWND window, const char *mode) {
    // 微软「Window Features」「IDXGIFactory::CreateSwapChain」。两种画法各测两次，
    // 一次在对方窗口下建孩子，一次直接用对方的窗口。
    int gpu = !strcmp(mode,"gpu") || !strcmp(mode,"direct");
    if (!strcmp(mode,"gpu") || !strcmp(mode,"child-gdi")) {
        window = CreateWindowA("Shot", "", WS_VISIBLE | WS_CHILD, 0, 0, 200, 120, window, NULL, GetModuleHandleA(NULL), NULL);
        if (!window) { printf("window %lu\n", GetLastError()); return 5; }
    }
    ID3D11Device *device;
    ID3D11DeviceContext *ctx;
    IDXGISwapChain *chain;
    ID3D11Texture2D *buffer;
    ID3D11RenderTargetView *view;
    const float green[] = {0, 1, 0, 1};
    DXGI_SWAP_CHAIN_DESC desc = {.BufferDesc.Format = DXGI_FORMAT_B8G8R8A8_UNORM, .SampleDesc.Count = 1,
        .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = 1, .Windowed = TRUE, .OutputWindow = window};
    if (gpu) {
        HRESULT hr = D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &desc, &chain, &device, NULL, &ctx);
        if (SUCCEEDED(hr)) hr = IDXGISwapChain_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&buffer);
        if (SUCCEEDED(hr)) hr = ID3D11Device_CreateRenderTargetView(device, (void *)buffer, NULL, &view);
        if (FAILED(hr)) { printf("D3D11 %08lx\n", hr); return 3; }
        ID3D11DeviceContext_ClearRenderTargetView(ctx, view, green);
        hr = IDXGISwapChain_Present(chain, 0, 0);
        if (FAILED(hr)) { printf("Present %08lx\n", hr); return 4; }
    } else fill(window, RGB(0,255,0));
    printf("ready %lu %lx\n", GetCurrentProcessId(), (unsigned long)(ULONG_PTR)window);
    fflush(stdout);
    for (int i = 0; i < 1200 && IsWindow(window); i++) pump();
    return 0;
}
int main(int argc, char **argv) {
    SetProcessDPIAware();
    WNDCLASSA wc = {.lpfnWndProc = DefWindowProcA, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "Shot"};
    RegisterClassA(&wc);
    if (argc == 3) return paint((HWND)(ULONG_PTR)strtoul(argv[2], NULL, 16), argv[1]);
    DWORD child = WS_VISIBLE | WS_CHILD | WS_CLIPSIBLINGS;
    HWND top = CreateWindowA("Shot","Shot",WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN,100,100,400,280,NULL,NULL,wc.hInstance,NULL);
    HWND view = CreateWindowA("Shot","",child,40,40,200,120,top,NULL,wc.hInstance,NULL);
    HWND corner = CreateWindowA("Shot","",child,160,80,120,120,top,NULL,wc.hInstance,NULL);
    if (!top || !view || !corner) return 2;
    SetWindowPos(corner, HWND_TOP, 0,0,0,0,SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    fill(top,RGB(255,0,0));
    fill(view,argc == 2 ? RGB(0,255,0) : RGB(0,0,0));
    fill(corner,RGB(0,0,255));
    printf("view %lx %lu %u\n", (unsigned long)(ULONG_PTR)view, GetCurrentProcessId(), GetDpiForWindow(top));
    fflush(stdout);
    for (int i = 0; i < 1500 && IsWindow(top); i++) pump();
    return 0;
}
