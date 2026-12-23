// SPDX-License-Identifier: MIT
// Keainie 自己写的 dxgi.dll（里程碑 M7b 第 ① 关）：工厂和显卡。接口照公开文档（DXGI 的参考：CreateDXGIFactory2、
// IDXGIFactory1::EnumAdapters1、IDXGIAdapter1::GetDesc1、DXGI_ADAPTER_DESC1）和 mingw-w64 的公开头文件。
// 显卡只有一块：Mac 的默认 Metal 设备。没做到的方法答 E_NOTIMPL 并说一行（stubs-dxgi.h）。
#include "common.h"
#include <dxgi1_6.h>
#include <d3d10_1.h>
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

// DXMT 那份 dxgi 里同一块屏的显示器，没有就是空（后面「D3D10、D3D11 的程序」那节）
struct DxmtOutput : IDXGIOutput6 {
    virtual ~DxmtOutput() {} // 它的析构占着前两格
    virtual const void *__stdcall gamma() = 0; // 它自己的交换链每次上屏要的亮度曲线（它的 src/dxgi/dxgi_output.hpp）
};
static DxmtOutput *dxmt_output(HMONITOR monitor);
static bool d3d12_made();
static bool d3d11_now(); // 现在只在用 D3D11（后面的 only_d3d11）
static bool said_gamma; // 说过没有

struct Output final : Com<Stub_IDXGIOutput6> {
    IDXGIAdapter *adapter;
    HMONITOR monitor;
    DxmtOutput *twin = NULL;
    Output(IDXGIAdapter *parent, HMONITOR which) : adapter(parent), monitor(which) { adapter->AddRef(); }
    ~Output()
    {
        if (twin) twin->Release();
        adapter->Release();
    }
    // 亮度曲线（文档「IDXGIOutput::SetGammaControl」，独占全屏才管用）：D3D12 的还没做；拿我们的显示器去给 D3D11 的交换链用的程序，转给 DXMT
    // 那份 dxgi 同一块屏的，它的交换链上屏时从 dxmt_gamma 这一格取
    DxmtOutput *other()
    {
        if (!twin)
            if (DxmtOutput *found = dxmt_output(monitor))
                if (InterlockedCompareExchangePointer((void **)&twin, found, NULL)) found->Release(); // 别的线程先放好了
        return twin;
    }
    const void *__stdcall dxmt_gamma() override { return other() ? twin->gamma() : NULL; }
    HRESULT KGPU_HOOKED GetGammaControlCapabilities(DXGI_GAMMA_CONTROL_CAPABILITIES *out) override
    {
        return other() ? twin->GetGammaControlCapabilities(out) : Stub_IDXGIOutput6::GetGammaControlCapabilities(out);
    }
    HRESULT KGPU_HOOKED SetGammaControl(const DXGI_GAMMA_CONTROL *want) override
    {
        if (!other()) return Stub_IDXGIOutput6::SetGammaControl(want);
        if (d3d12_made()) kgpu_not_done(said_gamma, "D3D12 独占全屏的亮度曲线（只有 D3D11 的交换链会照着调）");
        return twin->SetGammaControl(want);
    }
    HRESULT KGPU_HOOKED GetGammaControl(DXGI_GAMMA_CONTROL *out) override { return other() ? twin->GetGammaControl(out) : Stub_IDXGIOutput6::GetGammaControl(out); }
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
    // 普通的 sRGB 显示器：8 位、G22 P709，色度坐标是 sRGB 的三原色和 D65 白点。只在用 D3D11 的照 DXMT 的答：它的交换链会 HDR
    HRESULT __stdcall GetDesc1(DXGI_OUTPUT_DESC1 *desc) override
    {
        if (!desc) return E_INVALIDARG;
        if (d3d11_now() && other()) return twin->GetDesc1(desc);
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
    // 找最接近的模式：宽高差得最少的，再挑刷新率最近的；格式没给就用 R8G8B8A8。文档：宽高、刷新率没给（0）的按桌面现在的来。
    // 以前没给就当差多少都行，答成列表里头一个（400x300），DXMT 切独占全屏时真拿它去改屏幕的分辨率
    template <class Mode> HRESULT closest(const Mode *want, Mode *got)
    {
        if (!want || !got) return E_INVALIDARG;
        if (!want->Width != !want->Height) return DXGI_ERROR_INVALID_CALL; // 文档：宽高要么都给，要么都不给
        DXGI_FORMAT format = want->Format ? want->Format : DXGI_FORMAT_R8G8B8A8_UNORM;
        DXGI_MODE_DESC1 all[512];
        UINT n = modes(format, all, ARRAYSIZE(all));
        if (!n) return DXGI_ERROR_NOT_FOUND;
        if (n > ARRAYSIZE(all)) n = ARRAYSIZE(all);
        MONITORINFOEXW info;
        info.cbSize = sizeof info;
        DEVMODEW desk = {};
        desk.dmSize = sizeof desk;
        if (!GetMonitorInfoW(monitor, &info) || !EnumDisplaySettingsW(info.szDevice, ENUM_CURRENT_SETTINGS, &desk)) desk.dmPelsWidth = desk.dmPelsHeight = desk.dmDisplayFrequency = 0;
        UINT best = 0;
        double best_cost = 1e30;
        const double want_width = want->Width ? want->Width : desk.dmPelsWidth, want_height = want->Height ? want->Height : desk.dmPelsHeight;
        double want_rate = want->RefreshRate.Denominator ? (double)want->RefreshRate.Numerator / want->RefreshRate.Denominator : 0;
        if (!want_rate && desk.dmDisplayFrequency > 1) want_rate = desk.dmDisplayFrequency;
        for (UINT i = 0; i < n; i++) {
            double dw = want_width ? all[i].Width - want_width : 0, dh = want_height ? all[i].Height - want_height : 0;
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

// ---- D3D10、D3D11 的程序 ----
// 我们只做 D3D12。同一个环境里 D3D10、D3D11 用 DXMT 的（https://github.com/3Shain/dxmt），它的 d3d11.dll 只认自己那份 dxgi 的显卡和工厂。
// 那份 dxgi 改了名放在环境的 system32 里（启动器放的，keainie-wine 的 place_d3d11_dxgi），这里要用到才装：问显卡要 DXMT 的私有接口、
// 拿 D3D11 的设备建交换链、没装 d3d12.dll 的程序列显示器、调显示器的亮度。进程里没有 d3d11.dll 的一次都不会装它
struct Other {
    IDXGIFactory2 *factory;
    IDXGIAdapter *adapter;
};
// DXMT 自己两个 dll 之间用的显卡接口（它的 src/dxgi/dxgi_interfaces.h），它的 d3d11 对显卡只要这一个；我们只转手，不用里面的东西
static const GUID DXMT_ADAPTER = { 0xacdf3ef1, 0xb33a, 0x4cb6, { 0x97, 0xbd, 0x1c, 0x19, 0x74, 0x82, 0x7e, 0x6d } };

extern "C" HRESULT KGPU_HOOKED CreateDXGIFactory2(UINT flags, REFIID iid, void **factory);

static bool d3d11_here() { return GetModuleHandleW(L"d3d11.dll") || GetModuleHandleW(L"d3d10core.dll"); }

// 这个进程建过 D3D12 设备没有：d3d12.dll 建的时候立一个带进程号的事件
static bool d3d12_made()
{
    wchar_t name[64];
    kgpu_device_event_name(name, 64);
    HANDLE created = OpenEventW(SYNCHRONIZE, FALSE, name);
    if (created) CloseHandle(created);
    return created != NULL;
}

// 主程序的导入表、延迟导入表里有没有 d3d12.dll（两张表的样子见公开的 PE 格式说明「The .idata Section」「Delay-Load Import Tables」）
static bool imports_d3d12()
{
    const BYTE *base = (const BYTE *)GetModuleHandleW(NULL);
    const IMAGE_NT_HEADERS *nt = (const IMAGE_NT_HEADERS *)(base + ((const IMAGE_DOS_HEADER *)base)->e_lfanew);
    const DWORD size = nt->OptionalHeader.SizeOfImage;
    const IMAGE_DATA_DIRECTORY &now = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT], &late = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_DELAY_IMPORT];
    auto is = [&](DWORD name) { return name && name < size && !lstrcmpiA((const char *)base + name, "d3d12.dll"); };
    for (DWORD at = now.VirtualAddress; at && at + sizeof(IMAGE_IMPORT_DESCRIPTOR) <= size; at += sizeof(IMAGE_IMPORT_DESCRIPTOR)) {
        const DWORD name = ((const IMAGE_IMPORT_DESCRIPTOR *)(base + at))->Name;
        if (!name) break;
        if (is(name)) return true;
    }
    const DWORD end = late.VirtualAddress + late.Size < size ? late.VirtualAddress + late.Size : size; // binutils 写的这张表末尾没有空的一项
    for (DWORD at = late.VirtualAddress; at && at + sizeof(IMAGE_DELAYLOAD_DESCRIPTOR) <= end; at += sizeof(IMAGE_DELAYLOAD_DESCRIPTOR)) {
        const IMAGE_DELAYLOAD_DESCRIPTOR *one = (const IMAGE_DELAYLOAD_DESCRIPTOR *)(base + at);
        if (!one->DllNameRVA) break;
        if (one->Attributes.RvaBased && is(one->DllNameRVA)) return true;
    }
    return false;
}
// 会不会用 D3D12：装上了，或者主程序写着要（虚幻引擎是延迟装的，列显卡、显示器的时候还没装）。半路自己 LoadLibrary 的，装上以前看不出来
static bool wants_d3d12()
{
    static const bool imported = imports_d3d12();
    return imported || GetModuleHandleW(L"d3d12.dll");
}

static const Other *other_dxgi()
{
    static INIT_ONCE once = INIT_ONCE_STATIC_INIT;
    static Other other; // 开着到进程结束
    if (!d3d11_here()) return NULL; // 以后可能会装，先不记
    BOOL pending = FALSE;
    if (!InitOnceBeginInitialize(&once, 0, &pending, NULL)) return NULL;
    if (pending) {
        // 它一装上就把整个进程的 Metal 着色器缓存换个位置；D3D12 已经在用默认的了，别半路换掉
        if (wants_d3d12()) SetEnvironmentVariableW(L"DXMT_USE_DEFAULT_METAL_CACHE", L"1");
        typedef HRESULT(WINAPI * create_fn)(UINT, REFIID, void **);
        HMODULE module = LoadLibraryW(L"dxgi-d3d11.dll");
        create_fn create = module ? (create_fn)(void *)GetProcAddress(module, "CreateDXGIFactory2") : NULL;
        // Wine 按文件里写的名字认「内置」dll，没抹掉记号的那份会装成我们自己，转给自己就没完没了
        if (create == (create_fn)CreateDXGIFactory2) create = NULL;
        if (!create || FAILED(create(0, IID_PPV_ARGS(&other.factory))) || FAILED(other.factory->EnumAdapters(0, &other.adapter))) {
            if (other.factory) other.factory->Release();
            other = {};
            kgpu_say("D3D11 的程序：没有给它用的那份 dxgi（system32 里的 dxgi-d3d11.dll），D3D11 用不了");
        }
        InitOnceComplete(&once, 0, NULL);
    }
    return other.factory ? &other : NULL;
}

// 现在只在用 D3D11：显卡的名字和编号、屏幕的 HDR 都照 DXMT 那份 dxgi 的答。两种都写在导入表里的（虚幻引擎），要等建过 D3D11 设备才知道选的是它
static LONG dxmt_asked; // DXMT 问过我们的显卡要它的私有接口，也就是建过 D3D11 设备
static const Other *only_d3d11()
{
    if (GetModuleHandleW(L"d3d12.dll") || (wants_d3d12() && !dxmt_asked)) return NULL;
    return other_dxgi();
}
static bool d3d11_now() { return only_d3d11() != NULL; }

static DxmtOutput *dxmt_output(HMONITOR monitor)
{
    const Other *other = other_dxgi();
    IDXGIOutput *one = NULL;
    for (UINT i = 0; other && SUCCEEDED(other->adapter->EnumOutputs(i, &one)); i++) {
        DXGI_OUTPUT_DESC desc = {};
        if (SUCCEEDED(one->GetDesc(&desc)) && desc.Monitor == monitor) return static_cast<DxmtOutput *>(one);
        one->Release();
    }
    return NULL;
}

struct Adapter final : Com<Stub_IDXGIAdapter4> {
    IDXGIFactory6 *factory;
    kgpu_device_info info;
    Adapter(IDXGIFactory6 *parent, const kgpu_device_info &found) : factory(parent), info(found) { factory->AddRef(); }
    ~Adapter() { factory->Release(); }
    HRESULT __stdcall QueryInterface(REFIID iid, void **out) override
    {
        if (out && IsEqualGUID(iid, DXMT_ADAPTER))
            if (const Other *other = other_dxgi()) {
                InterlockedExchange(&dxmt_asked, 1);
                return other->adapter->QueryInterface(iid, out);
            }
        return Com::QueryInterface(iid, out);
    }
    bool is(REFIID iid) override { return one_of<IDXGIObject, IDXGIAdapter, IDXGIAdapter1, IDXGIAdapter2, IDXGIAdapter3, IDXGIAdapter4>(iid); }
    HRESULT __stdcall GetParent(REFIID iid, void **parent) override { return factory->QueryInterface(iid, parent); }
    HRESULT __stdcall EnumOutputs(UINT index, IDXGIOutput **out) override
    {
        if (!out) return E_INVALIDARG;
        *out = NULL;
        // 不用 D3D12 的 D3D11 程序，给 DXMT 那份 dxgi 的显示器：它的交换链切独占全屏时把给它的当成自己的来用，屏幕支持 HDR 的它也会报。
        // 会用的一律给我们的：程序常在建 D3D12 设备以前就列显示器，拿到 DXMT 的，HDR 报得和我们的交换链对不上，顺着它往上找到的工厂也
        // 建不了 D3D12 的交换链
        if (const Other *other = wants_d3d12() ? NULL : other_dxgi()) return other->adapter->EnumOutputs(index, out);
        Monitors monitors;
        if (index >= monitors.count) return DXGI_ERROR_NOT_FOUND;
        Output *made = new (std::nothrow) Output(this, monitors.list[index]);
        if (!made) return E_OUTOFMEMORY;
        *out = made;
        return S_OK;
    }
    KGPU_PRIVATE_DATA
    // 文档「IDXGIAdapter::CheckInterfaceSupport」：只问得了 D3D10 的，顺便给驱动的版本号；问 D3D11 起的答 DXGI_ERROR_UNSUPPORTED
    // （探针 adapter_interface）。D3D10 的设备、Direct2D 画窗口都先问它
    HRESULT __stdcall CheckInterfaceSupport(REFGUID which, LARGE_INTEGER *version) override
    {
        if (version) version->QuadPart = 0;
        if (!IsEqualGUID(which, __uuidof(IDXGIDevice)) && !IsEqualGUID(which, __uuidof(ID3D10Device)) && !IsEqualGUID(which, __uuidof(ID3D10Device1)))
            return DXGI_ERROR_UNSUPPORTED;
        if (version) version->HighPart = 31 << 16, version->LowPart = 1; // 31.0.0.1：31 是 WDDM 3.1 的驱动用的头一个数
        return S_OK;
    }

    // 四个版本的描述开头一样，后面各多几项；先填最长的，再照各自的长度拷
    void describe(DXGI_ADAPTER_DESC3 &desc)
    {
        memset(&desc, 0, sizeof desc);
        memcpy(desc.Description, info.name, sizeof desc.Description);
        desc.Description[127] = 0;
        desc.VendorId = 0x106b; // 苹果的 PCI 厂商号
        // DXMT 会照程序、照用户的设置（DXMT_CONFIG）报成别家的显卡，它的 D3D11 设备那头反查到的也是那样，两头要一致
        DXGI_ADAPTER_DESC as = {};
        if (const Other *other = only_d3d11(); other && SUCCEEDED(other->adapter->GetDesc(&as))) {
            memcpy(desc.Description, as.Description, sizeof desc.Description);
            desc.VendorId = as.VendorId, desc.DeviceId = as.DeviceId, desc.SubSysId = as.SubSysId, desc.Revision = as.Revision;
        }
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
        if (!d3d12_made()) return E_INVALIDARG; // 还没建过设备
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
    bool oldest; // CreateDXGIFactory 建的
    Factory(UINT creation_flags, bool from_oldest) : flags(creation_flags), oldest(from_oldest) {}
    bool is(REFIID iid) override
    {
        // 真 Windows：CreateDXGIFactory 建的不认 IDXGIFactory1，更新的反而都认（探针 factory_old）
        if (oldest && IsEqualGUID(iid, __uuidof(IDXGIFactory1))) return false;
        return one_of<IDXGIObject, IDXGIFactory, IDXGIFactory1, IDXGIFactory2, IDXGIFactory3, IDXGIFactory4, IDXGIFactory5, IDXGIFactory6, IDXGIFactory7>(iid);
    }
    HRESULT __stdcall QueryInterface(REFIID iid, void **out) override
    {
        if (out && IsEqualGUID(iid, KGPU_FIRST_ADAPTER)) return adapter(0, __uuidof(IDXGIAdapter), out);
        return Com::QueryInterface(iid, out);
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
    HRESULT KGPU_HOOKED EnumAdapters(UINT index, IDXGIAdapter **out) override { return adapter(index, __uuidof(IDXGIAdapter), (void **)out); }
    HRESULT KGPU_HOOKED EnumAdapters1(UINT index, IDXGIAdapter1 **out) override { return adapter(index, __uuidof(IDXGIAdapter1), (void **)out); }
    HRESULT KGPU_HOOKED EnumAdapterByGpuPreference(UINT index, DXGI_GPU_PREFERENCE, REFIID iid, void **out) override { return adapter(index, iid, out); }
    // 文档「IDXGIFactory4::EnumAdapterByLuid」：按 LUID 找回显卡（程序常拿 ID3D12Device::GetAdapterLuid 的数来找），找不到答 DXGI_ERROR_NOT_FOUND
    HRESULT KGPU_HOOKED EnumAdapterByLuid(LUID luid, REFIID iid, void **out) override
    {
        LUID ours = kgpu_adapter_luid();
        if (luid.LowPart == ours.LowPart && luid.HighPart == ours.HighPart) return adapter(0, iid, out);
        if (out) *out = NULL;
        return DXGI_ERROR_NOT_FOUND;
    }
    KGPU_PRIVATE_DATA
    // 软件适配器（WARP）我们没有：答没找到
    HRESULT KGPU_HOOKED EnumWarpAdapter(REFIID, void **out) override
    {
        if (out) *out = NULL;
        return DXGI_ERROR_NOT_FOUND;
    }
    BOOL KGPU_HOOKED IsCurrent() override { return TRUE; }
    UINT KGPU_HOOKED GetCreationFlags() override { return flags; }

    // 拿 D3D10、D3D11 的设备建交换链：转给它那份 dxgi 的工厂。文档：D3D11 起给设备，D3D12 给的是命令队列，认 IDXGIDevice 就分得开
    static IDXGIFactory2 *for_d3d11(IUnknown *owner)
    {
        IUnknown *device = NULL;
        if (!owner || FAILED(owner->QueryInterface(__uuidof(IDXGIDevice), (void **)&device))) return NULL;
        device->Release();
        const Other *other = other_dxgi();
        return other ? other->factory : NULL;
    }

    // 交换链在 d3d12.dll 里做（后备缓冲是 D3D12 的资源、Present 要按队列的次序交），这里转过去
    HRESULT KGPU_HOOKED CreateSwapChainForHwnd(IUnknown *owner, HWND window, const DXGI_SWAP_CHAIN_DESC1 *desc, const DXGI_SWAP_CHAIN_FULLSCREEN_DESC *full,
                                               IDXGIOutput *output, IDXGISwapChain1 **out) override
    {
        if (IDXGIFactory2 *there = for_d3d11(owner)) return there->CreateSwapChainForHwnd(owner, window, desc, full, NULL, out); // 显示器可能是我们的，它认不得，不给
        return for_d3d12(owner, window, desc, out);
    }
    HRESULT for_d3d12(IUnknown *owner, HWND window, const DXGI_SWAP_CHAIN_DESC1 *desc, IDXGISwapChain1 **out)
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
        if (FAILED(hr)) kgpu_trace("建交换链答 %08lx", hr);
        return hr;
    }
    HRESULT KGPU_HOOKED CreateSwapChain(IUnknown *owner, DXGI_SWAP_CHAIN_DESC *old, IDXGISwapChain **out) override
    {
        if (out) *out = NULL;
        if (!old || !out) return DXGI_ERROR_INVALID_CALL;
        if (IDXGIFactory2 *there = for_d3d11(owner)) return there->CreateSwapChain(owner, old, out);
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
        return for_d3d12(owner, old->OutputWindow, &desc, (IDXGISwapChain1 **)out);
    }
    // 真 Windows（探针 swap_tearing）：允许撕裂答 TRUE；结构大小不对答 DXGI_ERROR_INVALID_CALL
    HRESULT KGPU_HOOKED CheckFeatureSupport(DXGI_FEATURE feature, void *data, UINT size) override
    {
        if (feature != DXGI_FEATURE_PRESENT_ALLOW_TEARING || !data || size != sizeof(BOOL)) return DXGI_ERROR_INVALID_CALL;
        *(BOOL *)data = TRUE;
        return S_OK;
    }
    // Alt+Enter 这些快捷键我们不管全屏切换：记下就行
    HRESULT KGPU_HOOKED MakeWindowAssociation(HWND window, UINT) override
    {
        associated = window;
        return S_OK;
    }
    HRESULT KGPU_HOOKED GetWindowAssociation(HWND *window) override
    {
        if (!window) return DXGI_ERROR_INVALID_CALL;
        *window = associated;
        return S_OK;
    }
    HWND associated = NULL;
};

static HRESULT make_factory(UINT flags, bool oldest, REFIID iid, void **factory)
{
    kgpu_trace("建工厂 标志 %08x", flags);
    if (!factory) return E_INVALIDARG;
    *factory = NULL;
    Factory *made = new (std::nothrow) Factory(flags, oldest);
    if (!made) return E_OUTOFMEMORY;
    HRESULT hr = made->QueryInterface(iid, factory);
    made->Release();
    return hr;
}
extern "C" HRESULT KGPU_HOOKED CreateDXGIFactory2(UINT flags, REFIID iid, void **factory) { return make_factory(flags, false, iid, factory); }
extern "C" HRESULT KGPU_HOOKED CreateDXGIFactory1(REFIID iid, void **factory) { return make_factory(0, false, iid, factory); }
extern "C" HRESULT KGPU_HOOKED CreateDXGIFactory(REFIID iid, void **factory) { return make_factory(0, true, iid, factory); }
// DXMT 的 nvapi、nvngx 拿这个私有编号问它的 dxgi「NVIDIA 的扩展开没开」（它的 src/dxgi/dxgi_interfaces.h），转过去
static const GUID DXMT_NVEXT = { 0xba0af616, 0x4a43, 0x4259, { 0x81, 0x5c, 0xdb, 0x3b, 0x89, 0x82, 0x99, 0x05 } };
extern "C" HRESULT WINAPI DXGIGetDebugInterface1(UINT flags, REFIID iid, void **out)
{
    if (IsEqualGUID(iid, DXMT_NVEXT) && other_dxgi()) {
        typedef HRESULT(WINAPI * debug_fn)(UINT, REFIID, void **);
        debug_fn ask = (debug_fn)(void *)GetProcAddress(GetModuleHandleW(L"dxgi-d3d11.dll"), "DXGIGetDebugInterface1");
        if (ask) return ask(flags, iid, out);
    }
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
