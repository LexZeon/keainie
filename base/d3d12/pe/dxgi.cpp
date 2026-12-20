// SPDX-License-Identifier: MIT
// Keainie 自己写的 dxgi.dll（里程碑 M7b 第 ① 关）：工厂和显卡。接口照公开文档（DXGI 的参考：CreateDXGIFactory2、
// IDXGIFactory1::EnumAdapters1、IDXGIAdapter1::GetDesc1、DXGI_ADAPTER_DESC1）和 mingw-w64 的公开头文件。
// 显卡只有一块：Mac 的默认 Metal 设备。没做到的方法答 E_NOTIMPL 并说一行（stubs-dxgi.h）。
#include "common.h"
#include <dxgi1_6.h>
#include "stubs-dxgi.h"

struct Factory;

struct Adapter final : Com<Stub_IDXGIAdapter4> {
    IDXGIFactory6 *factory;
    kgpu_device_info info;
    Adapter(IDXGIFactory6 *parent, const kgpu_device_info &found) : factory(parent), info(found) { factory->AddRef(); }
    ~Adapter() { factory->Release(); }
    bool is(REFIID iid) override { return one_of<IDXGIObject, IDXGIAdapter, IDXGIAdapter1, IDXGIAdapter2, IDXGIAdapter3, IDXGIAdapter4>(iid); }
    HRESULT __stdcall GetParent(REFIID iid, void **parent) override { return factory->QueryInterface(iid, parent); }

    // 四个版本的描述开头一样，后面各多几项；先填最长的，再照各自的长度拷
    void describe(DXGI_ADAPTER_DESC3 &desc)
    {
        memset(&desc, 0, sizeof desc);
        memcpy(desc.Description, info.name, sizeof desc.Description);
        desc.Description[127] = 0;
        desc.VendorId = 0x106b; // 苹果的 PCI 厂商号
        // 苹果芯片上显存和内存是同一块：把系统建议这块显卡最多用的量报成专用显存，程序拿它当预算
        desc.DedicatedVideoMemory = (SIZE_T)info.recommended_bytes;
        desc.AdapterLuid.LowPart = 1;
    }
    HRESULT __stdcall GetDesc(DXGI_ADAPTER_DESC *desc) override
    {
        if (!desc) return E_INVALIDARG;
        DXGI_ADAPTER_DESC3 full;
        describe(full);
        memcpy(desc->Description, full.Description, sizeof desc->Description);
        desc->VendorId = full.VendorId;
        desc->DeviceId = full.DeviceId;
        desc->SubSysId = full.SubSysId;
        desc->Revision = full.Revision;
        desc->DedicatedVideoMemory = full.DedicatedVideoMemory;
        desc->DedicatedSystemMemory = full.DedicatedSystemMemory;
        desc->SharedSystemMemory = full.SharedSystemMemory;
        desc->AdapterLuid = full.AdapterLuid;
        return S_OK;
    }
    HRESULT __stdcall GetDesc1(DXGI_ADAPTER_DESC1 *desc) override
    {
        if (!desc) return E_INVALIDARG;
        HRESULT hr = GetDesc((DXGI_ADAPTER_DESC *)desc);
        desc->Flags = 0;
        return hr;
    }
    HRESULT __stdcall GetDesc2(DXGI_ADAPTER_DESC2 *desc) override
    {
        if (!desc) return E_INVALIDARG;
        HRESULT hr = GetDesc1((DXGI_ADAPTER_DESC1 *)desc);
        desc->GraphicsPreemptionGranularity = DXGI_GRAPHICS_PREEMPTION_DMA_BUFFER_BOUNDARY;
        desc->ComputePreemptionGranularity = DXGI_COMPUTE_PREEMPTION_DMA_BUFFER_BOUNDARY;
        return hr;
    }
    HRESULT __stdcall GetDesc3(DXGI_ADAPTER_DESC3 *desc) override
    {
        if (!desc) return E_INVALIDARG;
        describe(*desc);
        return S_OK;
    }
};

struct Factory final : Com<Stub_IDXGIFactory7> {
    UINT flags;
    explicit Factory(UINT creation_flags) : flags(creation_flags) {}
    bool is(REFIID iid) override
    {
        return one_of<IDXGIObject, IDXGIFactory, IDXGIFactory1, IDXGIFactory2, IDXGIFactory3, IDXGIFactory4, IDXGIFactory5, IDXGIFactory6, IDXGIFactory7>(iid);
    }
    HRESULT adapter(UINT index, REFIID iid, void **out)
    {
        if (!out) return E_INVALIDARG;
        *out = NULL;
        kgpu_device_info info;
        if (index != 0 || kgpu_call(KGPU_DEVICE_INFO, &info) < 0 || !info.found) return DXGI_ERROR_NOT_FOUND;
        Adapter *made = new (std::nothrow) Adapter(this, info);
        if (!made) return E_OUTOFMEMORY;
        HRESULT hr = made->QueryInterface(iid, out);
        made->Release();
        return hr;
    }
    HRESULT __stdcall EnumAdapters(UINT index, IDXGIAdapter **out) override { return adapter(index, __uuidof(IDXGIAdapter), (void **)out); }
    HRESULT __stdcall EnumAdapters1(UINT index, IDXGIAdapter1 **out) override { return adapter(index, __uuidof(IDXGIAdapter1), (void **)out); }
    HRESULT __stdcall EnumAdapterByGpuPreference(UINT index, DXGI_GPU_PREFERENCE, REFIID iid, void **out) override { return adapter(index, iid, out); }
    // 软件适配器（WARP）我们没有：答没找到
    HRESULT __stdcall EnumWarpAdapter(REFIID, void **out) override
    {
        if (out) *out = NULL;
        return DXGI_ERROR_NOT_FOUND;
    }
    BOOL __stdcall IsCurrent() override { return TRUE; }
    UINT __stdcall GetCreationFlags() override { return flags; }
};

extern "C" HRESULT WINAPI CreateDXGIFactory2(UINT flags, REFIID iid, void **factory)
{
    kgpu_trace("CreateDXGIFactory2 标志 %08x", flags);
    if (!factory) return E_INVALIDARG;
    *factory = NULL;
    Factory *made = new (std::nothrow) Factory(flags);
    if (!made) return E_OUTOFMEMORY;
    HRESULT hr = made->QueryInterface(iid, factory);
    made->Release();
    return hr;
}
extern "C" HRESULT WINAPI CreateDXGIFactory1(REFIID iid, void **factory) { return CreateDXGIFactory2(0, iid, factory); }
extern "C" HRESULT WINAPI CreateDXGIFactory(REFIID iid, void **factory) { return CreateDXGIFactory2(0, iid, factory); }
extern "C" HRESULT WINAPI DXGIGetDebugInterface1(UINT, REFIID, void **out)
{
    if (out) *out = NULL;
    return E_NOINTERFACE;
}
extern "C" HRESULT WINAPI DXGIDeclareAdapterRemovalSupport(void) { return S_OK; }

extern "C" BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, void *)
{
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(self);
        kgpu_attach(self);
    }
    return TRUE;
}
