// SPDX-License-Identifier: MIT
// 文档「Windows Advanced Rasterization Platform (WARP) Guide」「DXGI_ADAPTER_DESC1」：
// 用 EnumWarpAdapter 取和按序号找，再比较两条 D3D11 建设备的路，读回同一块 DXGI 表面上的颜色。
// x86_64-w64-mingw32-gcc -O1 -static warp.c -o warp.exe -ld3d11 -ldxgi -ldxguid -ld2d1 -lole32
#define COBJMACROS
#include <windows.h>
#include <dxgi1_6.h>
#include <d3d11.h>
#include <initguid.h>
#include <d2d1_1.h>
#include <stdio.h>

static void describe(const char *name, IDXGIAdapter1 *a, DXGI_ADAPTER_DESC1 *d) {
    char text[512] = {0};
    HRESULT hr = IDXGIAdapter1_GetDesc1(a, d);
    WideCharToMultiByte(CP_UTF8, 0, d->Description, -1, text, sizeof text, NULL, NULL);
    printf("WARP/%s\t%08lx [%s] %04x %04x %x %x %llu %llu %llu %08lx:%08lx %x\n",
           name, hr, text, d->VendorId, d->DeviceId, d->SubSysId, d->Revision,
           (unsigned long long)d->DedicatedVideoMemory, (unsigned long long)d->DedicatedSystemMemory,
           (unsigned long long)d->SharedSystemMemory, d->AdapterLuid.HighPart, d->AdapterLuid.LowPart, d->Flags);
}

// 文档「CreateDxgiSurfaceRenderTarget」「CopyResource」「Map」：画纯红，BGRA 的四格应当是 00 00 ff ff。
static void draw(const char *name, ID3D11Device *dev, ID3D11DeviceContext *dc) {
    ID3D11Texture2D *tex = NULL, *cpu = NULL;
    IDXGISurface *surface = NULL;
    ID2D1Factory *factory = NULL;
    ID2D1RenderTarget *target = NULL;
    D3D11_TEXTURE2D_DESC desc = {4,4,1,1,DXGI_FORMAT_B8G8R8A8_UNORM,{1,0},
                                D3D11_USAGE_DEFAULT,D3D11_BIND_RENDER_TARGET,0,0};
    D2D1_RENDER_TARGET_PROPERTIES props = {0};
    props.pixelFormat.format = desc.Format;
    props.pixelFormat.alphaMode = D2D1_ALPHA_MODE_PREMULTIPLIED;
    D2D1_COLOR_F red = {1,0,0,1};
    D3D11_MAPPED_SUBRESOURCE mapped;
    HRESULT hr = ID3D11Device_CreateTexture2D(dev, &desc, NULL, &tex);
    if (SUCCEEDED(hr)) hr = ID3D11Texture2D_QueryInterface(tex, &IID_IDXGISurface, (void **)&surface);
    if (SUCCEEDED(hr)) hr = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &IID_ID2D1Factory, NULL, (void **)&factory);
    if (SUCCEEDED(hr)) hr = ID2D1Factory_CreateDxgiSurfaceRenderTarget(factory, surface, &props, &target);
    printf("WARP/%s表面\t%08lx\n", name, hr);
    if (SUCCEEDED(hr)) {
        ID2D1RenderTarget_BeginDraw(target);
        ID2D1RenderTarget_Clear(target, &red);
        hr = ID2D1RenderTarget_EndDraw(target, NULL, NULL);
        printf("WARP/%s画\t%08lx\n", name, hr);
    }
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    if (SUCCEEDED(hr)) {
        hr = ID3D11Device_CreateTexture2D(dev, &desc, NULL, &cpu);
        if (FAILED(hr)) printf("WARP/%s暂存\t%08lx\n", name, hr);
    }
    if (SUCCEEDED(hr)) {
        ID3D11DeviceContext_CopyResource(dc, (ID3D11Resource *)cpu, (ID3D11Resource *)tex);
        hr = ID3D11DeviceContext_Map(dc, (ID3D11Resource *)cpu, 0, D3D11_MAP_READ, 0, &mapped);
        printf("WARP/%s读\t%08lx", name, hr);
        if (SUCCEEDED(hr)) {
            BYTE *p = mapped.pData;
            printf(" %02x %02x %02x %02x", p[0],p[1],p[2],p[3]);
            ID3D11DeviceContext_Unmap(dc, (ID3D11Resource *)cpu, 0);
        }
        puts("");
    }
    if (cpu) ID3D11Texture2D_Release(cpu);
    if (target) ID2D1RenderTarget_Release(target);
    if (factory) ID2D1Factory_Release(factory);
    if (surface) IDXGISurface_Release(surface);
    if (tex) ID3D11Texture2D_Release(tex);
}

static void device(const char *name, IDXGIAdapter *a) {
    ID3D11Device *dev = NULL;
    ID3D11DeviceContext *dc = NULL;
    IDXGIDevice *dx = NULL;
    IDXGIAdapter *used = NULL;
    ID2D1Device *d2d = NULL;
    D3D_FEATURE_LEVEL level = 0;
    HRESULT hr = D3D11CreateDevice(a, a ? D3D_DRIVER_TYPE_UNKNOWN : D3D_DRIVER_TYPE_WARP, NULL,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &dev, &level, &dc);
    printf("WARP/%s11\t%08lx %x\n", name, hr, level);
    if (FAILED(hr)) return;
    hr = ID3D11Device_QueryInterface(dev, &IID_IDXGIDevice, (void **)&dx);
    if (SUCCEEDED(hr)) {
        if (SUCCEEDED(IDXGIDevice_GetAdapter(dx, &used))) {
            IDXGIAdapter1 *one = NULL;
            DXGI_ADAPTER_DESC1 d = {0};
            if (SUCCEEDED(IDXGIAdapter_QueryInterface(used, &IID_IDXGIAdapter1, (void **)&one))) {
                describe(name, one, &d);
                IDXGIAdapter1_Release(one);
            }
            IDXGIAdapter_Release(used);
        }
        typedef HRESULT (WINAPI *Create)(IDXGIDevice *, const void *, ID2D1Device **);
        Create create = (Create)GetProcAddress(GetModuleHandleW(L"d2d1.dll"), "D2D1CreateDevice");
        hr = create ? create(dx, NULL, &d2d) : HRESULT_FROM_WIN32(ERROR_PROC_NOT_FOUND);
        if (d2d) IUnknown_Release((IUnknown *)d2d);
        IDXGIDevice_Release(dx);
    }
    printf("WARP/%sD2D\t%08lx\n", name, hr);
    draw(name, dev, dc);
    ID3D11DeviceContext_Release(dc);
    ID3D11Device_Release(dev);
}

int main(void) {
    IDXGIFactory4 *f = NULL;
    IDXGIAdapter1 *warp = NULL;
    DXGI_ADAPTER_DESC1 d = {0};
    HRESULT init = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    HRESULT hr = CreateDXGIFactory1(&IID_IDXGIFactory4, (void **)&f);
    printf("WARP/工厂\t%08lx\n", hr);
    if (f) {
        hr = IDXGIFactory4_EnumWarpAdapter(f, &IID_IDXGIAdapter1, (void **)&warp);
        printf("WARP/取\t%08lx\n", hr);
        if (warp) {
            IDXGIOutput *out = NULL;
            IDXGIAdapter1 *again = NULL;
            describe("描述", warp, &d);
            printf("WARP/输出0\t%08lx\n", IDXGIAdapter1_EnumOutputs(warp, 0, &out));
            if (out) IDXGIOutput_Release(out);
            hr = IDXGIFactory4_EnumAdapterByLuid(f, d.AdapterLuid, &IID_IDXGIAdapter1, (void **)&again);
            printf("WARP/按号\t%08lx\n", hr);
            if (again) {
                DXGI_ADAPTER_DESC1 other = {0};
                describe("按号描述", again, &other);
                IDXGIAdapter1_Release(again);
            }
        }
        for (UINT i = 0; ; ++i) {
            IDXGIAdapter *a = NULL;
            DXGI_ADAPTER_DESC desc = {0};
            hr = IDXGIFactory4_EnumAdapters(f, i, &a);
            if (FAILED(hr)) { printf("WARP/列完\t%u %08lx\n", i, hr); break; }
            hr = IDXGIAdapter_GetDesc(a, &desc);
            printf("WARP/列%u\t%08lx %04x %04x %d\n", i, hr, desc.VendorId, desc.DeviceId,
                   warp && !memcmp(&desc.AdapterLuid, &d.AdapterLuid, sizeof(LUID)));
            IDXGIAdapter_Release(a);
        }
        if (warp) {
            device("指定", (IDXGIAdapter *)warp);
            IDXGIAdapter1_Release(warp);
        }
        IDXGIFactory4_Release(f);
    }
    device("类型", NULL);
    if (SUCCEEDED(init)) CoUninitialize();
    puts("END");
}
