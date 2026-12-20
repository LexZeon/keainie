// SPDX-License-Identifier: MIT
// Keainie 自己写的 dxgi.dll（里程碑 M7b 第 ① 关）：工厂和显卡。接口照公开文档（DXGI 的参考：CreateDXGIFactory2、
// IDXGIFactory1::EnumAdapters1、IDXGIAdapter1::GetDesc1、DXGI_ADAPTER_DESC1）和 mingw-w64 的公开头文件。
// 显卡只有一块：Mac 的默认 Metal 设备。没做到的方法答 E_NOTIMPL 并说一行（stubs-dxgi.h）。
#include "common.h"
#include <dxgi1_6.h>
#include "stubs-dxgi.h"

struct Factory;

// ---- 显示器（文档：IDXGIAdapter::EnumOutputs、IDXGIOutput::GetDesc、IDXGIOutput6::GetDesc1、GetDisplayModeList、WaitForVBlank）----
// 一个显示器一个（照 EnumDisplayMonitors），主屏排第一。CI 上的真 Windows 只有 WARP、没有显示器，这里按文档做（探针的 info_outputs 只记不比）
struct Monitors {
    HMONITOR list[16];
    UINT count = 0;
    static BOOL CALLBACK add(HMONITOR monitor, HDC, LPRECT, LPARAM self)
    {
        Monitors *m = (Monitors *)self;
        if (m->count < ARRAYSIZE(m->list)) m->list[m->count++] = monitor;
        return TRUE;
    }
    Monitors()
    {
        EnumDisplayMonitors(NULL, NULL, add, (LPARAM)this);
        for (UINT i = 1; i < count; i++) { // 主屏放第一个
            MONITORINFO info = { sizeof info };
            if (GetMonitorInfoW(list[i], &info) && (info.dwFlags & MONITORINFOF_PRIMARY)) {
                HMONITOR primary = list[i];
                list[i] = list[0];
                list[0] = primary;
            }
        }
    }
};

struct Output final : Com<Stub_IDXGIOutput6> {
    IDXGIAdapter *adapter;
    HMONITOR monitor;
    Output(IDXGIAdapter *parent, HMONITOR which) : adapter(parent), monitor(which) { adapter->AddRef(); }
    ~Output() { adapter->Release(); }
    bool is(REFIID iid) override { return one_of<IDXGIObject, IDXGIOutput, IDXGIOutput1, IDXGIOutput2, IDXGIOutput3, IDXGIOutput4, IDXGIOutput5, IDXGIOutput6>(iid); }
    HRESULT __stdcall GetParent(REFIID iid, void **parent) override { return adapter->QueryInterface(iid, parent); }
    KGPU_PRIVATE_DATA
    HRESULT __stdcall GetDesc(DXGI_OUTPUT_DESC *desc) override
    {
        if (!desc) return E_INVALIDARG;
        memset(desc, 0, sizeof *desc);
        MONITORINFOEXW info;
        info.cbSize = sizeof info;
        if (!GetMonitorInfoW(monitor, &info)) return DXGI_ERROR_DEVICE_REMOVED;
        memcpy(desc->DeviceName, info.szDevice, sizeof desc->DeviceName);
        desc->DesktopCoordinates = info.rcMonitor;
        desc->AttachedToDesktop = TRUE;
        desc->Rotation = DXGI_MODE_ROTATION_IDENTITY;
        desc->Monitor = monitor;
        return S_OK;
    }
    // 普通的 sRGB 显示器：8 位、G22 P709，色度坐标是 sRGB 的三原色和 D65 白点
    HRESULT __stdcall GetDesc1(DXGI_OUTPUT_DESC1 *desc) override
    {
        if (!desc) return E_INVALIDARG;
        memset(desc, 0, sizeof *desc);
        HRESULT hr = GetDesc((DXGI_OUTPUT_DESC *)desc);
        if (FAILED(hr)) return hr;
        desc->BitsPerColor = 8;
        desc->ColorSpace = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
        desc->RedPrimary[0] = 0.64f, desc->RedPrimary[1] = 0.33f;
        desc->GreenPrimary[0] = 0.30f, desc->GreenPrimary[1] = 0.60f;
        desc->BluePrimary[0] = 0.15f, desc->BluePrimary[1] = 0.06f;
        desc->WhitePoint[0] = 0.3127f, desc->WhitePoint[1] = 0.3290f;
        desc->MinLuminance = 0.5f;
        desc->MaxLuminance = 270.0f;
        desc->MaxFullFrameLuminance = 270.0f;
        return S_OK;
    }
    static bool mode_format(DXGI_FORMAT format)
    {
        return format == DXGI_FORMAT_R8G8B8A8_UNORM || format == DXGI_FORMAT_R8G8B8A8_UNORM_SRGB || format == DXGI_FORMAT_B8G8R8A8_UNORM ||
               format == DXGI_FORMAT_B8G8R8A8_UNORM_SRGB || format == DXGI_FORMAT_R10G10B10A2_UNORM || format == DXGI_FORMAT_R16G16B16A16_FLOAT;
    }
    // 显示模式：照 EnumDisplaySettings 列这块显示器的，宽高和刷新率一样的只留一个
    UINT modes(DXGI_FORMAT format, DXGI_MODE_DESC1 *list, UINT room)
    {
        if (!mode_format(format)) return 0;
        MONITORINFOEXW info;
        info.cbSize = sizeof info;
        if (!GetMonitorInfoW(monitor, &info)) return 0;
        UINT n = 0;
        DEVMODEW mode = {};
        mode.dmSize = sizeof mode;
        for (DWORD i = 0; EnumDisplaySettingsW(info.szDevice, i, &mode); i++) {
            UINT refresh = mode.dmDisplayFrequency > 1 ? mode.dmDisplayFrequency : 60;
            bool seen = false;
            DXGI_MODE_DESC1 one = {};
            one.Width = mode.dmPelsWidth;
            one.Height = mode.dmPelsHeight;
            one.RefreshRate.Numerator = refresh;
            one.RefreshRate.Denominator = 1;
            one.Format = format;
            one.ScanlineOrdering = DXGI_MODE_SCANLINE_ORDER_PROGRESSIVE;
            one.Scaling = DXGI_MODE_SCALING_UNSPECIFIED;
            for (UINT k = 0; k < n && k < room && list; k++)
                if (list[k].Width == one.Width && list[k].Height == one.Height && list[k].RefreshRate.Numerator == refresh) seen = true;
            if (seen) continue;
            if (list && n < room) list[n] = one;
            n++;
        }
        if (!n) { // 一个都列不出来：至少给当前的
            if (list && room) {
                memset(list, 0, sizeof *list);
                list->Width = (UINT)(info.rcMonitor.right - info.rcMonitor.left);
                list->Height = (UINT)(info.rcMonitor.bottom - info.rcMonitor.top);
                list->RefreshRate.Numerator = 60;
                list->RefreshRate.Denominator = 1;
                list->Format = format;
                list->ScanlineOrdering = DXGI_MODE_SCANLINE_ORDER_PROGRESSIVE;
            }
            n = 1;
        }
        return n;
    }
    // 文档：desc 给 NULL 答个数；给了但装不下答 DXGI_ERROR_MORE_DATA（装得下的照装）
    template <class Mode> HRESULT list_modes(DXGI_FORMAT format, UINT *count, Mode *desc)
    {
        if (!count) return E_INVALIDARG;
        DXGI_MODE_DESC1 all[512];
        UINT n = modes(format, all, ARRAYSIZE(all));
        if (n > ARRAYSIZE(all)) n = ARRAYSIZE(all);
        if (!desc) {
            *count = n;
            return S_OK;
        }
        UINT give = *count < n ? *count : n;
        for (UINT i = 0; i < give; i++) memcpy(&desc[i], &all[i], sizeof desc[i]);
        *count = give;
        return give < n ? DXGI_ERROR_MORE_DATA : S_OK;
    }
    HRESULT __stdcall GetDisplayModeList(DXGI_FORMAT format, UINT, UINT *count, DXGI_MODE_DESC *desc) override { return list_modes(format, count, desc); }
    HRESULT __stdcall GetDisplayModeList1(DXGI_FORMAT format, UINT, UINT *count, DXGI_MODE_DESC1 *desc) override { return list_modes(format, count, desc); }
    // 找最接近的模式：宽高差得最少的，再挑刷新率最近的；格式没给就用 R8G8B8A8
    template <class Mode> HRESULT closest(const Mode *want, Mode *got)
    {
        if (!want || !got) return E_INVALIDARG;
        DXGI_FORMAT format = want->Format ? want->Format : DXGI_FORMAT_R8G8B8A8_UNORM;
        DXGI_MODE_DESC1 all[512];
        UINT n = modes(format, all, ARRAYSIZE(all));
        if (!n) return DXGI_ERROR_NOT_FOUND;
        if (n > ARRAYSIZE(all)) n = ARRAYSIZE(all);
        UINT best = 0;
        double best_cost = 1e30;
        double want_rate = want->RefreshRate.Denominator ? (double)want->RefreshRate.Numerator / want->RefreshRate.Denominator : 0;
        for (UINT i = 0; i < n; i++) {
            double dw = want->Width ? (double)all[i].Width - want->Width : 0, dh = want->Height ? (double)all[i].Height - want->Height : 0;
            double dr = want_rate ? all[i].RefreshRate.Numerator - want_rate : 0;
            double cost = (dw * dw + dh * dh) * 1000.0 + dr * dr;
            if (cost < best_cost) best_cost = cost, best = i;
        }
        memcpy(got, &all[best], sizeof *got);
        return S_OK;
    }
    HRESULT __stdcall FindClosestMatchingMode(const DXGI_MODE_DESC *want, DXGI_MODE_DESC *got, IUnknown *) override { return closest(want, got); }
    HRESULT __stdcall FindClosestMatchingMode1(const DXGI_MODE_DESC1 *want, DXGI_MODE_DESC1 *got, IUnknown *) override { return closest(want, got); }
    // 等下一次垂直同步：按这块显示器的刷新率算下一次在什么时候
    HRESULT __stdcall WaitForVBlank() override
    {
        MONITORINFOEXW info;
        info.cbSize = sizeof info;
        DEVMODEW mode = {};
        mode.dmSize = sizeof mode;
        DWORD refresh = 60;
        if (GetMonitorInfoW(monitor, &info) && EnumDisplaySettingsW(info.szDevice, ENUM_CURRENT_SETTINGS, &mode) && mode.dmDisplayFrequency > 1)
            refresh = mode.dmDisplayFrequency;
        LARGE_INTEGER now, frequency;
        QueryPerformanceCounter(&now);
        QueryPerformanceFrequency(&frequency);
        LONGLONG period = frequency.QuadPart / refresh, left = period - now.QuadPart % period;
        Sleep((DWORD)(left * 1000 / frequency.QuadPart));
        return S_OK;
    }
    HRESULT __stdcall CheckOverlaySupport(DXGI_FORMAT, IUnknown *, UINT *flags) override
    {
        if (flags) *flags = 0;
        return DXGI_ERROR_UNSUPPORTED;
    }
    HRESULT __stdcall CheckHardwareCompositionSupport(UINT *flags) override
    {
        if (!flags) return E_INVALIDARG;
        *flags = 0;
        return S_OK;
    }
};

struct Adapter final : Com<Stub_IDXGIAdapter4> {
    IDXGIFactory6 *factory;
    kgpu_device_info info;
    Adapter(IDXGIFactory6 *parent, const kgpu_device_info &found) : factory(parent), info(found) { factory->AddRef(); }
    ~Adapter() { factory->Release(); }
    bool is(REFIID iid) override { return one_of<IDXGIObject, IDXGIAdapter, IDXGIAdapter1, IDXGIAdapter2, IDXGIAdapter3, IDXGIAdapter4>(iid); }
    HRESULT __stdcall GetParent(REFIID iid, void **parent) override { return factory->QueryInterface(iid, parent); }
    HRESULT __stdcall EnumOutputs(UINT index, IDXGIOutput **out) override
    {
        if (!out) return E_INVALIDARG;
        *out = NULL;
        Monitors monitors;
        if (index >= monitors.count) return DXGI_ERROR_NOT_FOUND;
        Output *made = new (std::nothrow) Output(this, monitors.list[index]);
        if (!made) return E_OUTOFMEMORY;
        *out = made;
        return S_OK;
    }
    KGPU_PRIVATE_DATA

    // 四个版本的描述开头一样，后面各多几项；先填最长的，再照各自的长度拷
    void describe(DXGI_ADAPTER_DESC3 &desc)
    {
        memset(&desc, 0, sizeof desc);
        memcpy(desc.Description, info.name, sizeof desc.Description);
        desc.Description[127] = 0;
        desc.VendorId = 0x106b; // 苹果的 PCI 厂商号
        // 苹果芯片上显存和内存是同一块：把系统建议这块显卡最多用的量报成专用显存，程序拿它当预算
        desc.DedicatedVideoMemory = (SIZE_T)info.recommended_bytes;
        desc.AdapterLuid = kgpu_adapter_luid();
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

    // 显存预算（文档「IDXGIAdapter3::QueryVideoMemoryInfo」）。苹果芯片上显存就是内存，只有「本地」一组：
    // 预算是系统建议这块显卡最多用的量，用了多少问 Metal 这个进程现在占了多少；「非本地」答 0（没有另一块显存可以溢出去）
    UINT64 reservation[2] = {};
    HRESULT __stdcall QueryVideoMemoryInfo(UINT node, DXGI_MEMORY_SEGMENT_GROUP group, DXGI_QUERY_VIDEO_MEMORY_INFO *out) override
    {
        if (!out || node != 0 || (group != DXGI_MEMORY_SEGMENT_GROUP_LOCAL && group != DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL)) return E_INVALIDARG;
        memset(out, 0, sizeof *out);
        out->CurrentReservation = reservation[group];
        if (group == DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL) return S_OK;
        kgpu_device_info now;
        if (kgpu_call(KGPU_DEVICE_INFO, &now) >= 0 && now.found) info = now;
        out->Budget = info.recommended_bytes;
        out->CurrentUsage = info.allocated_bytes;
        out->AvailableForReservation = info.recommended_bytes / 2;
        return S_OK;
    }
    HRESULT __stdcall SetVideoMemoryReservation(UINT node, DXGI_MEMORY_SEGMENT_GROUP group, UINT64 bytes) override
    {
        if (node != 0 || (group != DXGI_MEMORY_SEGMENT_GROUP_LOCAL && group != DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL)) return E_INVALIDARG;
        DXGI_QUERY_VIDEO_MEMORY_INFO now;
        QueryVideoMemoryInfo(node, group, &now);
        if (bytes > now.AvailableForReservation) return E_INVALIDARG;
        wchar_t name[64];
        kgpu_device_event_name(name, 64);
        HANDLE created = OpenEventW(SYNCHRONIZE, FALSE, name);
        if (!created) return E_INVALIDARG; // 还没建过设备
        CloseHandle(created);
        reservation[group] = bytes;
        return S_OK;
    }
    // 预算变了通知谁：我们的预算不会变（系统建议的量是定的），收下不用
    HRESULT __stdcall RegisterVideoMemoryBudgetChangeNotificationEvent(HANDLE event, DWORD *cookie) override
    {
        if (!event || !cookie) return E_INVALIDARG;
        *cookie = 1;
        return S_OK;
    }
    void __stdcall UnregisterVideoMemoryBudgetChangeNotification(DWORD) override {}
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
    // 文档「IDXGIFactory4::EnumAdapterByLuid」：按 LUID 找回显卡（程序常拿 ID3D12Device::GetAdapterLuid 的数来找），找不到答 DXGI_ERROR_NOT_FOUND
    HRESULT __stdcall EnumAdapterByLuid(LUID luid, REFIID iid, void **out) override
    {
        LUID ours = kgpu_adapter_luid();
        if (luid.LowPart == ours.LowPart && luid.HighPart == ours.HighPart) return adapter(0, iid, out);
        if (out) *out = NULL;
        return DXGI_ERROR_NOT_FOUND;
    }
    KGPU_PRIVATE_DATA
    // 软件适配器（WARP）我们没有：答没找到
    HRESULT __stdcall EnumWarpAdapter(REFIID, void **out) override
    {
        if (out) *out = NULL;
        return DXGI_ERROR_NOT_FOUND;
    }
    BOOL __stdcall IsCurrent() override { return TRUE; }
    UINT __stdcall GetCreationFlags() override { return flags; }

    // 交换链在 d3d12.dll 里做（后备缓冲是 D3D12 的资源、Present 要按队列的次序交），这里转过去
    HRESULT __stdcall CreateSwapChainForHwnd(IUnknown *owner, HWND window, const DXGI_SWAP_CHAIN_DESC1 *desc, const DXGI_SWAP_CHAIN_FULLSCREEN_DESC *,
                                             IDXGIOutput *, IDXGISwapChain1 **out) override
    {
        typedef HRESULT(WINAPI * create_fn)(IUnknown *, IUnknown *, HWND, const DXGI_SWAP_CHAIN_DESC1 *, IDXGISwapChain1 **);
        HMODULE d3d12 = GetModuleHandleW(L"d3d12.dll");
        create_fn create = d3d12 ? (create_fn)(void *)GetProcAddress(d3d12, "KeainieCreateSwapChain") : NULL;
        if (out) *out = NULL;
        if (!create) {
            kgpu_say("建交换链：程序没用我们的 d3d12.dll（只做 D3D12 的交换链）");
            return DXGI_ERROR_INVALID_CALL;
        }
        HRESULT hr = create(this, owner, window, desc, out);
        if (FAILED(hr)) kgpu_trace("CreateSwapChainForHwnd 答 %08lx", hr);
        return hr;
    }
    HRESULT __stdcall CreateSwapChain(IUnknown *owner, DXGI_SWAP_CHAIN_DESC *old, IDXGISwapChain **out) override
    {
        if (out) *out = NULL;
        if (!old || !out) return DXGI_ERROR_INVALID_CALL;
        DXGI_SWAP_CHAIN_DESC1 desc = {};
        desc.Width = old->BufferDesc.Width;
        desc.Height = old->BufferDesc.Height;
        desc.Format = old->BufferDesc.Format;
        desc.SampleDesc = old->SampleDesc;
        desc.BufferUsage = old->BufferUsage;
        desc.BufferCount = old->BufferCount;
        desc.Scaling = DXGI_SCALING_STRETCH;
        desc.SwapEffect = old->SwapEffect;
        desc.Flags = old->Flags;
        return CreateSwapChainForHwnd(owner, old->OutputWindow, &desc, NULL, NULL, (IDXGISwapChain1 **)out);
    }
    // 真 Windows（探针 swap_tearing）：允许撕裂答 TRUE；结构大小不对答 DXGI_ERROR_INVALID_CALL
    HRESULT __stdcall CheckFeatureSupport(DXGI_FEATURE feature, void *data, UINT size) override
    {
        if (feature != DXGI_FEATURE_PRESENT_ALLOW_TEARING || !data || size != sizeof(BOOL)) return DXGI_ERROR_INVALID_CALL;
        *(BOOL *)data = TRUE;
        return S_OK;
    }
    // Alt+Enter 这些快捷键我们不管全屏切换：记下就行
    HRESULT __stdcall MakeWindowAssociation(HWND window, UINT) override
    {
        associated = window;
        return S_OK;
    }
    HRESULT __stdcall GetWindowAssociation(HWND *window) override
    {
        if (!window) return DXGI_ERROR_INVALID_CALL;
        *window = associated;
        return S_OK;
    }
    HWND associated = NULL;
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
