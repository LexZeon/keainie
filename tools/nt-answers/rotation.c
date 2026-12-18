// SPDX-License-Identifier: MIT
// 交换链转向题（ADR 0295）：IDXGISwapChain1::SetRotation、GetRotation 在各种交换链上答什么。
// 依据的公开文档：MS Learn「IDXGISwapChain1::SetRotation」（位块传送式答 DXGI_ERROR_INVALID_CALL，翻转式窗口模式能转）、
// 「IDXGISwapChain1::GetRotation」「DXGI_ERROR」。文档没说的（UNSPECIFIED、超出范围的值、转了以后 Present、
// ResizeBuffers 以后还记不记得）由真 Windows 答。
//
// 每种交换效果各开一个窗口、各建一条交换链（窗口模式），依次：查一次、查 NULL、设 1 2 3 4 0 5 1（每次设完查一次、交一帧）、
// 设 2 以后改一次缓冲区大小再查。另有两条用旧的 CreateSwapChain 建、再要 IDXGISwapChain1 的。
// 打印的只有 HRESULT 和转向的值，和机器无关。
//
// 编译（mingw-w64）：x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o rotation.exe rotation.c -ld3d11 -ldxgi -ldxguid
// 运行：rotation.exe [--warp]（GitHub 的机器没有显卡，用 WARP；在 Mac 上经 DXMT 不带）。
#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <stdio.h>
#include <string.h>

static void line(const char *name, const char *value) {
    printf("Rotation/%s\t%s\n", name, value);
    fflush(stdout);
}

static void result(const char *name, HRESULT hr) {
    char text[16];
    snprintf(text, sizeof text, "%08lX", (unsigned long)hr);
    line(name, text);
}

static LRESULT CALLBACK procedure(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
    return DefWindowProcW(hwnd, message, wparam, lparam);
}

static HWND open_window(void) {
    HWND hwnd = CreateWindowExW(0, L"KeainieRotation", L"Keainie rotation", WS_OVERLAPPEDWINDOW, 100, 100, 320, 240,
                                NULL, NULL, GetModuleHandleW(NULL), NULL);
    if (hwnd) {
        ShowWindow(hwnd, SW_SHOWNORMAL);
        UpdateWindow(hwnd);
    }
    return hwnd;
}

static void pump(void) {
    MSG message;
    while (PeekMessageW(&message, NULL, 0, 0, PM_REMOVE)) {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}

// 查一次：HRESULT 和值；值先填 0xA5A5A5A5，没写就原样打出来
static void get(IDXGISwapChain1 *chain, const char *prefix, const char *what) {
    DXGI_MODE_ROTATION rotation = (DXGI_MODE_ROTATION)0xA5A5A5A5;
    HRESULT hr = IDXGISwapChain1_GetRotation(chain, &rotation);
    char name[96], text[32];
    snprintf(name, sizeof name, "%s_get_%s", prefix, what);
    snprintf(text, sizeof text, "%08lX:%lX", (unsigned long)hr, (unsigned long)rotation);
    line(name, text);
}

// 交一帧：先清成一种颜色（交换链的缓冲区 0 能当画的目标时）
static HRESULT present(ID3D11Device *device, ID3D11DeviceContext *context, IDXGISwapChain1 *chain) {
    ID3D11Texture2D *back = NULL;
    if (SUCCEEDED(IDXGISwapChain1_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&back))) {
        ID3D11RenderTargetView *target = NULL;
        if (SUCCEEDED(ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)back, NULL, &target))) {
            static const float clear[4] = {0.0f, 0.0f, 0.4f, 1.0f};
            ID3D11DeviceContext_ClearRenderTargetView(context, target, clear);
            ID3D11RenderTargetView_Release(target);
        }
        ID3D11Texture2D_Release(back);
    }
    HRESULT hr = IDXGISwapChain1_Present(chain, 0, 0);
    pump();
    return hr;
}

// 一条交换链的整套问法
static void ask(ID3D11Device *device, ID3D11DeviceContext *context, IDXGISwapChain1 *chain, const char *prefix) {
    char name[96];
    get(chain, prefix, "initial");
    snprintf(name, sizeof name, "%s_get_null", prefix);
    result(name, IDXGISwapChain1_GetRotation(chain, NULL));
    static const int order[] = {1, 2, 3, 4, 0, 5, 1};
    for (size_t i = 0; i < sizeof order / sizeof order[0]; i++) {
        char what[32];
        snprintf(what, sizeof what, "%zu_%d", i, order[i]);
        snprintf(name, sizeof name, "%s_set_%s", prefix, what);
        result(name, IDXGISwapChain1_SetRotation(chain, (DXGI_MODE_ROTATION)order[i]));
        get(chain, prefix, what);
        snprintf(name, sizeof name, "%s_present_%s", prefix, what);
        result(name, present(device, context, chain));
    }
    // 设成转 90 度，再改缓冲区大小：还记不记得、缓冲区宽高有没有对调
    snprintf(name, sizeof name, "%s_set_before_resize", prefix);
    result(name, IDXGISwapChain1_SetRotation(chain, DXGI_MODE_ROTATION_ROTATE90));
    snprintf(name, sizeof name, "%s_resize", prefix);
    result(name, IDXGISwapChain1_ResizeBuffers(chain, 0, 200, 100, DXGI_FORMAT_UNKNOWN, 0));
    get(chain, prefix, "after_resize");
    DXGI_SWAP_CHAIN_DESC1 desc;
    HRESULT hr = IDXGISwapChain1_GetDesc1(chain, &desc);
    char text[48];
    snprintf(text, sizeof text, "%08lX:%ux%u", (unsigned long)hr, SUCCEEDED(hr) ? desc.Width : 0,
             SUCCEEDED(hr) ? desc.Height : 0);
    snprintf(name, sizeof name, "%s_desc_after_resize", prefix);
    line(name, text);
    snprintf(name, sizeof name, "%s_present_after_resize", prefix);
    result(name, present(device, context, chain));
    // 回到不转，交一帧，再查
    snprintf(name, sizeof name, "%s_set_identity_last", prefix);
    result(name, IDXGISwapChain1_SetRotation(chain, DXGI_MODE_ROTATION_IDENTITY));
    snprintf(name, sizeof name, "%s_present_last", prefix);
    result(name, present(device, context, chain));
    get(chain, prefix, "last");
}

static const struct {
    const char *name;
    DXGI_SWAP_EFFECT effect;
} effects[] = {
    {"discard", DXGI_SWAP_EFFECT_DISCARD},
    {"sequential", DXGI_SWAP_EFFECT_SEQUENTIAL},
    {"flip_sequential", DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL},
    {"flip_discard", DXGI_SWAP_EFFECT_FLIP_DISCARD},
};

int main(int argc, char **argv) {
    int warp = 0;
    for (int i = 1; i < argc; i++) {
        warp |= strcmp(argv[i], "--warp") == 0;
    }
    WNDCLASSW window_class = {0};
    window_class.lpfnWndProc = procedure;
    window_class.hInstance = GetModuleHandleW(NULL);
    window_class.lpszClassName = L"KeainieRotation";
    window_class.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    if (!RegisterClassW(&window_class)) {
        line("window", "register");
        return 1;
    }
    ID3D11Device *device = NULL;
    ID3D11DeviceContext *context = NULL;
    HRESULT hr = D3D11CreateDevice(NULL, warp ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0,
                                   D3D11_SDK_VERSION, &device, NULL, &context);
    result("device", hr);
    if (FAILED(hr)) {
        return 1;
    }
    IDXGIDevice *dxgi_device = NULL;
    IDXGIAdapter *adapter = NULL;
    IDXGIFactory2 *factory = NULL;
    hr = ID3D11Device_QueryInterface(device, &IID_IDXGIDevice, (void **)&dxgi_device);
    if (SUCCEEDED(hr)) {
        hr = IDXGIDevice_GetAdapter(dxgi_device, &adapter);
    }
    if (SUCCEEDED(hr)) {
        hr = IDXGIAdapter_GetParent(adapter, &IID_IDXGIFactory2, (void **)&factory);
    }
    result("factory", hr);
    if (FAILED(hr)) {
        return 1;
    }

    // 新的建法：CreateSwapChainForHwnd，直接拿到 IDXGISwapChain1
    for (size_t i = 0; i < sizeof effects / sizeof effects[0]; i++) {
        HWND hwnd = open_window();
        DXGI_SWAP_CHAIN_DESC1 desc = {0};
        desc.Width = 320;
        desc.Height = 240;
        desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        desc.SampleDesc.Count = 1;
        desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
        desc.BufferCount = 2;
        desc.SwapEffect = effects[i].effect;
        IDXGISwapChain1 *chain = NULL;
        hr = IDXGIFactory2_CreateSwapChainForHwnd(factory, (IUnknown *)device, hwnd, &desc, NULL, NULL, &chain);
        char name[64];
        snprintf(name, sizeof name, "%s_create", effects[i].name);
        result(name, hr);
        if (SUCCEEDED(hr)) {
            ask(device, context, chain, effects[i].name);
            IDXGISwapChain1_Release(chain);
        }
        ID3D11DeviceContext_ClearState(context);
        ID3D11DeviceContext_Flush(context);
        DestroyWindow(hwnd);
        pump();
    }

    // 旧的建法：IDXGIFactory::CreateSwapChain，再要 IDXGISwapChain1（SDL2 在 Windows 7 上这样建）
    for (size_t i = 0; i < sizeof effects / sizeof effects[0]; i += 3) {
        HWND hwnd = open_window();
        DXGI_SWAP_CHAIN_DESC desc = {0};
        desc.BufferDesc.Width = 320;
        desc.BufferDesc.Height = 240;
        desc.BufferDesc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        desc.SampleDesc.Count = 1;
        desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
        desc.BufferCount = 2;
        desc.OutputWindow = hwnd;
        desc.Windowed = TRUE;
        desc.SwapEffect = effects[i].effect;
        IDXGISwapChain *old = NULL;
        IDXGISwapChain1 *chain = NULL;
        hr = IDXGIFactory2_CreateSwapChain(factory, (IUnknown *)device, &desc, &old);
        if (SUCCEEDED(hr)) {
            hr = IDXGISwapChain_QueryInterface(old, &IID_IDXGISwapChain1, (void **)&chain);
        }
        char name[96], prefix[64];
        snprintf(prefix, sizeof prefix, "legacy_%s", effects[i].name);
        snprintf(name, sizeof name, "%s_create", prefix);
        result(name, hr);
        if (SUCCEEDED(hr)) {
            ask(device, context, chain, prefix);
            IDXGISwapChain1_Release(chain);
        }
        if (old) {
            IDXGISwapChain_Release(old);
        }
        ID3D11DeviceContext_ClearState(context);
        ID3D11DeviceContext_Flush(context);
        DestroyWindow(hwnd);
        pump();
    }

    IDXGIFactory2_Release(factory);
    IDXGIAdapter_Release(adapter);
    IDXGIDevice_Release(dxgi_device);
    ID3D11DeviceContext_Release(context);
    ID3D11Device_Release(device);
    line("done", "ok");
    return 0;
}
