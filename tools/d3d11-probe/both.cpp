// SPDX-License-Identifier: MIT
// D3D10、D3D11、Direct2D 和 D3D12 在同一个环境、同一个进程里能不能都用（图形后端 keainie-d3d12，ADR 0315）：
// D3D12 和 dxgi.dll 是我们自己写的，D3D11 是 DXMT 的，两份 dxgi 并存。这里照公开文档合法地混着用，每一步都该成功。
//   both.exe        先建 D3D12 的设备和交换链，再用 D3D11
//   both.exe 11     只用 D3D10、D3D11、Direct2D（d3d12.dll 一次都不装）
//   both.exe … full 再加独占全屏：切过去、上屏、切回来（会占一下屏幕）。把从工厂列出来的显示器交给 D3D11 的交换链；和 D3D12
//                   混着用时列出来的是我们的显示器，DXMT 会当成自己的来用，也不许崩
// 每步一行「名字 答案」，全成功最后一行是「RESULT ok」、退出码 0。
#include <windows.h>
#include <d3d10_1.h>
#include <d3d11.h>
#include <d3d12.h>
#include <d2d1.h>
#include <dxgi1_6.h>
#include <stdio.h>
#include <string.h>

static int bad;
static void line(const char *name, HRESULT hr, bool right = true)
{
    bool ok = SUCCEEDED(hr) && right;
    if (!ok) bad++;
    printf("%s %08lx%s\n", name, hr, ok ? "" : right ? " 错" : " 错：答成功，值不对");
    fflush(stdout);
}
static HWND window(const wchar_t *title)
{
    static bool registered;
    WNDCLASSW kind = {};
    kind.lpfnWndProc = DefWindowProcW;
    kind.hInstance = GetModuleHandleW(NULL);
    kind.lpszClassName = L"keainie-both";
    if (!registered) registered = RegisterClassW(&kind) != 0;
    HWND made = CreateWindowW(kind.lpszClassName, title, WS_OVERLAPPEDWINDOW, 80, 80, 480, 320, NULL, NULL, kind.hInstance, NULL);
    ShowWindow(made, SW_SHOWNOACTIVATE);
    return made;
}
static void pump()
{
    MSG message;
    while (PeekMessageW(&message, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&message);
}
typedef HRESULT(WINAPI *factory_fn)(REFIID, void **);
template <class F> static F from(const wchar_t *dll, const char *name) { return (F)(void *)GetProcAddress(LoadLibraryW(dll), name); }
static PFN_D3D11_CREATE_DEVICE create11;
typedef HRESULT(WINAPI *create10_fn)(IDXGIAdapter *, D3D10_DRIVER_TYPE, HMODULE, UINT, D3D10_FEATURE_LEVEL1, UINT, ID3D10Device1 **);

// 清一遍、上屏、读回一个像素：证明 D3D11 的交换链真在画
static HRESULT draw(ID3D11Device *device, ID3D11DeviceContext *context, IDXGISwapChain *chain, bool &right)
{
    ID3D11Texture2D *back = NULL, *copy = NULL;
    ID3D11RenderTargetView *view = NULL;
    HRESULT hr = chain->GetBuffer(0, IID_PPV_ARGS(&back));
    if (FAILED(hr)) return hr;
    hr = device->CreateRenderTargetView(back, NULL, &view);
    const float color[4] = { 0.2f, 0.4f, 0.8f, 1 };
    if (SUCCEEDED(hr)) context->ClearRenderTargetView(view, color);
    D3D11_TEXTURE2D_DESC desc;
    back->GetDesc(&desc);
    desc.Usage = D3D11_USAGE_STAGING, desc.BindFlags = 0, desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ, desc.MiscFlags = 0;
    if (SUCCEEDED(hr)) hr = device->CreateTexture2D(&desc, NULL, &copy);
    D3D11_MAPPED_SUBRESOURCE map;
    if (SUCCEEDED(hr)) context->CopyResource(copy, back), hr = context->Map(copy, 0, D3D11_MAP_READ, 0, &map);
    if (SUCCEEDED(hr)) {
        const BYTE *pixel = (const BYTE *)map.pData;
        right = pixel[0] == 51 && pixel[1] == 102 && pixel[2] == 204;
        context->Unmap(copy, 0);
        hr = chain->Present(0, 0);
    }
    if (copy) copy->Release();
    if (view) view->Release();
    back->Release();
    return hr;
}

static DWORD WINAPI make_many(void *arg)
{
    LONG failed = 0;
    for (int i = 0; i < 20; i++) {
        IDXGIFactory1 *factory = NULL;
        IDXGIAdapter1 *adapter = NULL;
        ID3D11Device *device = NULL;
        HRESULT hr = from<factory_fn>(L"dxgi.dll", "CreateDXGIFactory1")(IID_PPV_ARGS(&factory));
        if (SUCCEEDED(hr)) hr = factory->EnumAdapters1(0, &adapter);
        if (SUCCEEDED(hr)) hr = create11(adapter, D3D_DRIVER_TYPE_UNKNOWN, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &device, NULL, NULL);
        if (FAILED(hr)) failed++;
        if (device) device->Release();
        if (adapter) adapter->Release();
        if (factory) factory->Release();
    }
    InterlockedExchangeAdd((LONG *)arg, failed);
    return 0;
}

int main(int count, char **words)
{
    bool only11 = false, full = false;
    for (int i = 1; i < count; i++) only11 |= !strcmp(words[i], "11"), full |= !strcmp(words[i], "full");
    CoInitialize(NULL);
    create11 = from<PFN_D3D11_CREATE_DEVICE>(L"d3d11.dll", "D3D11CreateDevice");
    // 两条线程同时头一次要那份 dxgi
    LONG failed = 0;
    HANDLE threads[2] = { CreateThread(NULL, 0, make_many, &failed, 0, NULL), CreateThread(NULL, 0, make_many, &failed, 0, NULL) };
    WaitForMultipleObjects(2, threads, TRUE, INFINITE);
    line("two_threads", S_OK, failed == 0);

    IDXGIFactory4 *factory = NULL;
    IDXGIAdapter1 *adapter = NULL;
    line("factory", from<factory_fn>(L"dxgi.dll", "CreateDXGIFactory1")(IID_PPV_ARGS(&factory)));
    line("adapter", factory->EnumAdapters1(0, &adapter));
    DXGI_ADAPTER_DESC1 about = {};
    adapter->GetDesc1(&about);

    ID3D12Device *device12 = NULL;
    ID3D12CommandQueue *queue = NULL;
    IDXGISwapChain1 *chain12 = NULL;
    DXGI_SWAP_CHAIN_DESC1 want = {};
    want.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    want.SampleDesc.Count = 1;
    want.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    want.BufferCount = 2;
    want.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    // 建 D3D12 设备以前就列显示器（游戏常这样）：顺着它往上找到的工厂，等下要建得出 D3D12 的交换链
    IDXGIOutput *output = NULL;
    IDXGIAdapter *above = NULL;
    IDXGIFactory2 *top = NULL;
    if (!only11) {
#ifdef LATE // 虚幻引擎那样延迟装 d3d12.dll 的：列显卡、显示器的时候它还没装
        line("not_loaded_yet", S_OK, !GetModuleHandleW(L"d3d12.dll"));
#else
        LoadLibraryW(L"d3d12.dll");
#endif
        HRESULT up = adapter->EnumOutputs(0, &output);
        if (SUCCEEDED(up)) up = output->GetParent(IID_PPV_ARGS(&above));
        if (SUCCEEDED(up)) up = above->GetParent(IID_PPV_ARGS(&top));
        line("output_up", up);
#ifdef LATE
        line("d3d12_device", D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, IID_PPV_ARGS(&device12)));
#else
        line("d3d12_device", from<PFN_D3D12_CREATE_DEVICE>(L"d3d12.dll", "D3D12CreateDevice")(adapter, D3D_FEATURE_LEVEL_11_0, IID_PPV_ARGS(&device12)));
#endif
        LUID luid = device12->GetAdapterLuid();
        line("d3d12_luid", S_OK, !memcmp(&luid, &about.AdapterLuid, sizeof luid));
        D3D12_COMMAND_QUEUE_DESC direct = {};
        line("d3d12_queue", device12->CreateCommandQueue(&direct, IID_PPV_ARGS(&queue)));
        line("d3d12_chain", (top ? top : factory)->CreateSwapChainForHwnd(queue, window(L"D3D12"), &want, NULL, NULL, &chain12));
        if (chain12) line("d3d12_present", chain12->Present(0, 0));
    }

    ID3D11Device *device = NULL;
    ID3D11DeviceContext *context = NULL;
    line("d3d11_device", create11(adapter, D3D_DRIVER_TYPE_UNKNOWN, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &device, NULL, &context));
    IDXGIDevice *as_dxgi = NULL;
    IDXGIAdapter *behind = NULL, *found = NULL;
    DXGI_ADAPTER_DESC same = {};
    HRESULT hr = device ? device->QueryInterface(IID_PPV_ARGS(&as_dxgi)) : E_FAIL;
    if (SUCCEEDED(hr)) hr = as_dxgi->GetAdapter(&behind);
    if (SUCCEEDED(hr)) hr = behind->GetDesc(&same);
    line("d3d11_luid", hr, !memcmp(&same.AdapterLuid, &about.AdapterLuid, sizeof(LUID)));
    // 从工厂列出来的和从 D3D11 设备反查到的是同一块显卡：名字、编号都一样（DXMT 会照设置报成别家的）
    // 延迟装 d3d12.dll 的要等建过 D3D11 设备才认得出，所以这里再问一遍
    if (only11) {
        DXGI_ADAPTER_DESC1 again = {};
        hr = adapter->GetDesc1(&again);
        line("d3d11_same_card", hr, same.VendorId == again.VendorId && same.DeviceId == again.DeviceId && !wcscmp(same.Description, again.Description));
    }
    line("d3d11_find", factory->EnumAdapterByLuid(same.AdapterLuid, IID_PPV_ARGS(&found)));

    HWND seen = window(L"D3D11");
    IDXGISwapChain1 *chain = NULL;
    IDXGISwapChain *old_chain = NULL;
    bool right = false;
    hr = factory->CreateSwapChainForHwnd(device, seen, &want, NULL, NULL, &chain);
    line("d3d11_chain", hr);
    if (chain) hr = draw(device, context, chain, right), line("d3d11_draw", hr, right);
    DXGI_SWAP_CHAIN_DESC old = {};
    old.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    old.SampleDesc.Count = 1;
    old.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    old.BufferCount = 1;
    old.OutputWindow = window(L"D3D11 old");
    old.Windowed = TRUE;
    line("d3d11_old_chain", factory->CreateSwapChain(device, &old, &old_chain));
    if (old_chain) right = false, hr = draw(device, context, old_chain, right), line("d3d11_old_draw", hr, right);

    if (full && chain) {
        if (!output) line("output", adapter->EnumOutputs(0, &output));
        line("full_enter", chain->SetFullscreenState(TRUE, output));
        // 亮度曲线：独占全屏时调得了，设进去的读得回来（调成原样，屏幕不变）
        DXGI_GAMMA_CONTROL_CAPABILITIES can = {};
        DXGI_GAMMA_CONTROL curve = {}, back = {};
        hr = output->GetGammaControlCapabilities(&can); // 先调用、再看填出来的数：放在一个调用里，哪个先算说不准
        line("gamma_can", hr, can.NumGammaControlPoints > 1);
        curve.Scale.Red = curve.Scale.Green = curve.Scale.Blue = 1;
        for (UINT i = 0; i < can.NumGammaControlPoints; i++) curve.GammaCurve[i].Red = curve.GammaCurve[i].Green = curve.GammaCurve[i].Blue = can.ControlPointPositions[i];
        line("gamma_set", output->SetGammaControl(&curve));
        hr = output->GetGammaControl(&back);
        line("gamma_get", hr, can.NumGammaControlPoints > 1 && back.GammaCurve[1].Red == can.ControlPointPositions[1]);
        for (int i = 0; i < 3; i++) pump(), Sleep(50);
        line("full_resize", chain->ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, 0));
        for (int i = 0; i < 3; i++) hr = chain->Present(0, 0), pump();
        line("full_present", hr);
        line("full_leave", chain->SetFullscreenState(FALSE, NULL));
    }
    if (output) output->Release();

    // 两份 dxgi 并存着没有：看我们那份有没有把 DXMT 的装进来，自己不去装（图形没设成 keainie-d3d12 的环境里文件也可能留着）
    HMODULE other = GetModuleHandleW(L"dxgi-d3d11.dll");
    // DXMT 的 nvapi、nvngx 拿这个编号问它的 dxgi「NVIDIA 的扩展开没开」。DXMT_ENABLE_NVEXT=1 时它答成功，问我们的也得成功（不转过去的话是失败）
    wchar_t on[4] = L"";
    if (other && GetEnvironmentVariableW(L"DXMT_ENABLE_NVEXT", on, 4)) {
        static const GUID nvext = { 0xba0af616, 0x4a43, 0x4259, { 0x81, 0x5c, 0xdb, 0x3b, 0x89, 0x82, 0x99, 0x05 } };
        typedef HRESULT(WINAPI * debug_fn)(UINT, REFIID, void **);
        void *none = NULL;
        debug_fn direct = (debug_fn)(void *)GetProcAddress(other, "DXGIGetDebugInterface1");
        line("nvext_dxmt", direct ? direct(0, nvext, &none) : E_FAIL);
        line("nvext", from<debug_fn>(L"dxgi.dll", "DXGIGetDebugInterface1")(0, nvext, &none));
    }

    // 文档：只问得了 D3D10 的接口
    LARGE_INTEGER version = {};
    hr = adapter->CheckInterfaceSupport(__uuidof(ID3D10Device), &version);
    line("check_d3d10", hr, version.QuadPart != 0);
    line("check_no_version", adapter->CheckInterfaceSupport(__uuidof(ID3D10Device), NULL));
    ID3D10Device1 *device10 = NULL;
    line("d3d10_device", from<create10_fn>(L"d3d10_1.dll", "D3D10CreateDevice1")(adapter, D3D10_DRIVER_TYPE_HARDWARE, NULL, D3D10_CREATE_DEVICE_BGRA_SUPPORT,
                                                                                            D3D10_FEATURE_LEVEL_10_0, D3D10_1_SDK_VERSION, &device10));
    // Direct2D 往窗口里画：Wine 的 d2d1 底下是 D3D10 的设备
    typedef HRESULT(WINAPI * d2d_fn)(D2D1_FACTORY_TYPE, REFIID, const D2D1_FACTORY_OPTIONS *, void **);
    ID2D1Factory *d2d = NULL;
    ID2D1HwndRenderTarget *target = NULL;
    hr = from<d2d_fn>(L"d2d1.dll", "D2D1CreateFactory")(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory), NULL, (void **)&d2d);
    line("d2d_factory", hr);
    if (d2d) {
        D2D1_RENDER_TARGET_PROPERTIES plain = {};
        plain.pixelFormat.format = DXGI_FORMAT_B8G8R8A8_UNORM;
        plain.pixelFormat.alphaMode = D2D1_ALPHA_MODE_IGNORE;
        D2D1_HWND_RENDER_TARGET_PROPERTIES where = {};
        where.hwnd = window(L"Direct2D");
        where.pixelSize.width = 320, where.pixelSize.height = 200;
        hr = d2d->CreateHwndRenderTarget(&plain, &where, &target);
        line("d2d_target", hr);
    }
    if (target) {
        const D2D1_COLOR_F color = { 0.8f, 0.4f, 0.2f, 1 };
        target->BeginDraw();
        target->Clear(&color);
        line("d2d_draw", target->EndDraw());
    }
    if (top) top->Release();
    if (above) above->Release();
    // D3D11 用过一轮以后，D3D12 的还照样上屏
    if (chain12) line("d3d12_still", chain12->Present(0, 0));
    pump();
    // 环境没设成 keainie-d3d12 的话两份 dxgi 不会并存，前面全对也不算数
    line("other_dxgi", S_OK, GetModuleHandleW(L"dxgi-d3d11.dll") != NULL);
    printf("RESULT %s\n", bad ? "bad" : "ok");
    fflush(stdout);
    return bad ? 1 : 0;
}
