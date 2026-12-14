// SPDX-License-Identifier: MIT
// 三角形题（ADR 0234 的题稿）：开一个窗口，用 D3D11 画一个单色三角形，画完读回两个像素打出来，再交给屏幕。
// 底座经 DXMT 画出来的，要和真 Windows 打的一样。只用公开文档里的接口（「D3D11CreateDeviceAndSwapChain」
// 「D3DCompile」「ID3D11DeviceContext::CopyResource」「ID3D11DeviceContext::Map」「IDXGISwapChain::Present」）。
//
// 打印的都是和机器无关的：每一步的 HRESULT、两个像素的 RGBA（颜色都选 n/255 正好的数，不碰舍入）。
// 窗口大小、显卡名、特性等级和机器有关，不打。
//
// 编译（mingw-w64）：x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o triangle.exe triangle.c -ld3d11 -ldxguid
// 运行：triangle.exe [停留的毫秒数，默认 0] [--save-shaders] [--warp]。
// --warp：用 D3D 自带的软件光栅化（D3D_DRIVER_TYPE_WARP）代替显卡，给没有显卡的真 Windows（GitHub 的机器）答题用（ADR 0240）；
// 读的两个像素都不在三角形的边上（中心在三角形正中、角上是清屏色），各家光栅化在边上的差别碰不到。
// 着色器：当前文件夹里有编好的 triangle.vs.dxbc、triangle.ps.dxbc 就直接用（游戏一般也带编好的着色器，打 shaders=file）；
// 没有就在运行时用 d3dcompiler_47.dll 编（真 Windows 自带，Wine 也有），带 --save-shaders 时把编出来的写成这两个文件（ADR 0239）。
#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// 三角形（-0.5,-0.5）（0,0.5）（0.5,-0.5）盖住窗口中心，左上角留着清屏的颜色；顶点用编号算，不用数组（少一种指令）。0.2 = 51/255、0.4 = 102/255，转成 8 位没有舍入的问题
static const char shader[] =
    "float4 vs(uint id : SV_VertexID) : SV_Position {\n"
    "    float x = id == 0 ? -0.5 : (id == 1 ? 0.0 : 0.5);\n"
    "    float y = id == 1 ? 0.5 : -0.5;\n"
    "    return float4(x, y, 0.0, 1.0);\n"
    "}\n"
    "float4 ps() : SV_Target { return float4(1.0, 0.2, 0.0, 1.0); }\n";
static const float clear[4] = {0.0f, 0.0f, 0.4f, 1.0f};

typedef HRESULT(WINAPI *compile_fn)(const void *, SIZE_T, const char *, const D3D_SHADER_MACRO *, ID3DInclude *,
                                    const char *, const char *, UINT, UINT, ID3DBlob **, ID3DBlob **);

static void line(const char *name, const char *value) {
    printf("Triangle/%s\t%s\n", name, value);
    fflush(stdout);
}

// 读一个编好的着色器文件；没有或者读不全答 NULL
static void *load(const char *path, SIZE_T *size) {
    FILE *file = fopen(path, "rb");
    if (!file) {
        return NULL;
    }
    void *bytes = NULL;
    long length = fseek(file, 0, SEEK_END) == 0 ? ftell(file) : -1;
    if (length > 0 && length < (1 << 20) && fseek(file, 0, SEEK_SET) == 0 && (bytes = malloc((size_t)length))) {
        if (fread(bytes, 1, (size_t)length, file) != (size_t)length) {
            free(bytes);
            bytes = NULL;
        }
    }
    fclose(file);
    *size = bytes ? (SIZE_T)length : 0;
    return bytes;
}

static int save(const char *path, const void *bytes, SIZE_T size) {
    FILE *file = fopen(path, "wb");
    if (!file) {
        return 0;
    }
    int ok = fwrite(bytes, 1, size, file) == size;
    return fclose(file) == 0 && ok;
}

static void result(const char *name, HRESULT hr) {
    char text[16];
    snprintf(text, sizeof text, "%08lX", (unsigned long)hr);
    line(name, text);
}

static LRESULT CALLBACK procedure(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
    if (message == WM_DESTROY) {
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(hwnd, message, wparam, lparam);
}

// 读回一个像素，打成 RRGGBBAA
static void pixel(ID3D11DeviceContext *context, ID3D11Texture2D *staging, UINT x, UINT y, const char *name) {
    D3D11_MAPPED_SUBRESOURCE mapped;
    HRESULT hr = ID3D11DeviceContext_Map(context, (ID3D11Resource *)staging, 0, D3D11_MAP_READ, 0, &mapped);
    if (FAILED(hr)) {
        result(name, hr);
        return;
    }
    const unsigned char *p = (const unsigned char *)mapped.pData + y * mapped.RowPitch + x * 4;
    char text[16];
    snprintf(text, sizeof text, "%02X%02X%02X%02X", p[0], p[1], p[2], p[3]);
    line(name, text);
    ID3D11DeviceContext_Unmap(context, (ID3D11Resource *)staging, 0);
}

int main(int argc, char **argv) {
    int hold = argc > 1 ? atoi(argv[1]) : 0;
    int save_shaders = 0, warp = 0;
    for (int i = 2; i < argc; i++) {
        save_shaders |= strcmp(argv[i], "--save-shaders") == 0;
        warp |= strcmp(argv[i], "--warp") == 0;
    }
    HINSTANCE instance = GetModuleHandleW(NULL);
    WNDCLASSW window_class = {0};
    window_class.lpfnWndProc = procedure;
    window_class.hInstance = instance;
    window_class.lpszClassName = L"KeainieTriangle";
    window_class.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    if (!RegisterClassW(&window_class)) {
        line("window", "register");
        return 1;
    }
    HWND hwnd = CreateWindowExW(0, L"KeainieTriangle", L"Keainie triangle", WS_OVERLAPPEDWINDOW, 100, 100, 320, 240,
                                NULL, NULL, instance, NULL);
    if (!hwnd) {
        line("window", "create");
        return 1;
    }
    ShowWindow(hwnd, SW_SHOWNORMAL);
    UpdateWindow(hwnd);
    line("window", "ok");

    DXGI_SWAP_CHAIN_DESC desc = {0};
    desc.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 2;
    desc.OutputWindow = hwnd;
    desc.Windowed = TRUE;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    IDXGISwapChain *chain = NULL;
    ID3D11Device *device = NULL;
    ID3D11DeviceContext *context = NULL;
    HRESULT hr = D3D11CreateDeviceAndSwapChain(NULL, warp ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0,
                                               D3D11_SDK_VERSION, &desc, &chain, &device, NULL, &context);
    result("device", hr);
    if (FAILED(hr)) {
        return 1;
    }

    ID3DBlob *vs_code = NULL, *ps_code = NULL;
    SIZE_T vs_size = 0, ps_size = 0;
    void *vs_file = load("triangle.vs.dxbc", &vs_size), *ps_file = load("triangle.ps.dxbc", &ps_size);
    const void *vs_bytes = vs_file, *ps_bytes = ps_file;
    if (vs_file && ps_file) {
        line("shaders", "file");
    } else {
        HMODULE compiler_dll = LoadLibraryW(L"d3dcompiler_47.dll");
        compile_fn compile = compiler_dll ? (compile_fn)(void *)GetProcAddress(compiler_dll, "D3DCompile") : NULL;
        if (!compile) {
            line("compile", "missing");
            return 1;
        }
        HRESULT vs_hr = compile(shader, sizeof shader - 1, "triangle", NULL, NULL, "vs", "vs_4_0", 0, 0, &vs_code, NULL);
        HRESULT ps_hr = compile(shader, sizeof shader - 1, "triangle", NULL, NULL, "ps", "ps_4_0", 0, 0, &ps_code, NULL);
        result("compile_vs", vs_hr);
        result("compile_ps", ps_hr);
        if (FAILED(vs_hr) || FAILED(ps_hr)) {
            return 1;
        }
        vs_bytes = ID3D10Blob_GetBufferPointer(vs_code);
        vs_size = ID3D10Blob_GetBufferSize(vs_code);
        ps_bytes = ID3D10Blob_GetBufferPointer(ps_code);
        ps_size = ID3D10Blob_GetBufferSize(ps_code);
        if (save_shaders) {
            int saved = save("triangle.vs.dxbc", vs_bytes, vs_size) && save("triangle.ps.dxbc", ps_bytes, ps_size);
            line("save_shaders", saved ? "ok" : "failed");
        }
    }
    ID3D11VertexShader *vs = NULL;
    ID3D11PixelShader *ps = NULL;
    result("create_vs", ID3D11Device_CreateVertexShader(device, vs_bytes, vs_size, NULL, &vs));
    result("create_ps", ID3D11Device_CreatePixelShader(device, ps_bytes, ps_size, NULL, &ps));

    ID3D11Texture2D *back = NULL;
    result("buffer", IDXGISwapChain_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&back));
    ID3D11RenderTargetView *target = NULL;
    result("target", ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)back, NULL, &target));
    D3D11_TEXTURE2D_DESC size;
    ID3D11Texture2D_GetDesc(back, &size);
    D3D11_TEXTURE2D_DESC read = size;
    read.Usage = D3D11_USAGE_STAGING;
    read.BindFlags = 0;
    read.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    read.MiscFlags = 0;
    ID3D11Texture2D *staging = NULL;
    result("staging", ID3D11Device_CreateTexture2D(device, &read, NULL, &staging));
    if (!vs || !ps || !target || !staging) {
        return 1;
    }

    D3D11_VIEWPORT viewport = {0, 0, (float)size.Width, (float)size.Height, 0, 1};
    for (int frame = 0; frame < 3; frame++) {
        ID3D11DeviceContext_OMSetRenderTargets(context, 1, &target, NULL);
        ID3D11DeviceContext_RSSetViewports(context, 1, &viewport);
        ID3D11DeviceContext_ClearRenderTargetView(context, target, clear);
        ID3D11DeviceContext_IASetPrimitiveTopology(context, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ID3D11DeviceContext_VSSetShader(context, vs, NULL, 0);
        ID3D11DeviceContext_PSSetShader(context, ps, NULL, 0);
        ID3D11DeviceContext_Draw(context, 3, 0);
        if (frame == 0) {
            // FLIP_DISCARD 交出去以后后备缓冲里的东西就不算数了，所以在交以前读
            ID3D11DeviceContext_CopyResource(context, (ID3D11Resource *)staging, (ID3D11Resource *)back);
            pixel(context, staging, size.Width / 2, size.Height / 2, "center");
            pixel(context, staging, 2, 2, "corner");
        }
        hr = IDXGISwapChain_Present(chain, 1, 0);
        if (frame == 0) {
            result("present", hr);
        }
    }

    DWORD until = GetTickCount() + (DWORD)hold;
    MSG message;
    do {
        while (PeekMessageW(&message, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if (hold > 0) {
            ID3D11DeviceContext_OMSetRenderTargets(context, 1, &target, NULL);
            ID3D11DeviceContext_ClearRenderTargetView(context, target, clear);
            ID3D11DeviceContext_Draw(context, 3, 0);
            IDXGISwapChain_Present(chain, 1, 0);
        }
    } while ((LONG)(until - GetTickCount()) > 0);

    ID3D11Texture2D_Release(staging);
    ID3D11RenderTargetView_Release(target);
    ID3D11Texture2D_Release(back);
    ID3D11PixelShader_Release(ps);
    ID3D11VertexShader_Release(vs);
    if (ps_code) {
        ID3D10Blob_Release(ps_code);
    }
    if (vs_code) {
        ID3D10Blob_Release(vs_code);
    }
    free(ps_file);
    free(vs_file);
    ID3D11DeviceContext_Release(context);
    IDXGISwapChain_Release(chain);
    ID3D11Device_Release(device);
    DestroyWindow(hwnd);
    line("done", "ok");
    return 0;
}
