// SPDX-License-Identifier: MIT
// 合成画布（文档「IDXGIFactory2::CreateSwapChainForComposition」）：画面不进窗口，交给合成器（DirectComposition）摆。
// 后备缓冲是 Direct3D 12 的贴图；往合成器那边交的是另开的一个 Direct3D 11 设备的合成画布，规矩（能不能撕、等几拍、改大小……）也由它答。
// 两头只用公开的接口接：十一那边建两张共用的贴图，十二交的时候把后备那张拷进去、推一个共用的围栏，十一等到了再拷进它的后备、交出去。
// 照真 Windows Server 2022、2025（tools/nt-answers/twenty/share12.cpp 的 comp、chain）。
// 代价是每张多拷两回、多一个围栏来回：M2 Max 上 1280×720 不限速时每秒 154 张、占半个核（窗口画布按拍子 119 张、0.17 个核）
#pragma once
#include <d3d11_4.h>

// 合成器（dcomp）和 dxgi 拿画布时问一句「真正交画面的是哪张」：GetBuffer(0, 这个号)。答里头那张，往后它们只跟它打交道，
// 这边放掉了画面也还在。别的画布不认这个号
static const GUID SHOWN_CHAIN = { 0x8d1f6a04, 0x2b5e, 0x4c37, { 0xa1, 0x4f, 0x6e, 0x0b, 0x93, 0xd2, 0x58, 0x7c } };
// DXMT 的合成画布另答一个「给我句柄」的接口（它的 src/dxgi/chain_handle.hpp），转给里头那张
static const GUID CHAIN_HANDLE = { 0x7652c85a, 0x0df5, 0x4567, { 0xbc, 0xdd, 0x81, 0x76, 0xa3, 0x32, 0xb9, 0x9b } };

typedef HRESULT(WINAPI *CreateD3D11)(IDXGIAdapter *, D3D_DRIVER_TYPE, HMODULE, UINT, const D3D_FEATURE_LEVEL *, UINT, UINT, ID3D11Device **, D3D_FEATURE_LEVEL *, ID3D11DeviceContext **);

template <class T> inline void let_go(T *&p)
{
    if (p) p->Release();
    p = NULL;
}

struct ComposedChain final : Com<Stub_IDXGISwapChain4> {
    enum { LENT = 2, SLOTS = 4 };
    IUnknown *factory = NULL;
    CommandQueue *queue = NULL;
    IDXGISwapChain4 *inner = NULL; // 十一那边的合成画布
    DXGI_SWAP_CHAIN_DESC1 desc = {};
    Resource *buffers[DXGI_MAX_SWAP_CHAIN_BUFFERS] = {};
    UINT index = 0;
    ID3D11Device5 *device11 = NULL;
    ID3D11DeviceContext4 *context = NULL;
    ID3D11Texture2D *lent[LENT] = {};   // 共用的那两张，十一看到的
    ID3D12Resource *lent12[LENT] = {}; // 十二看到的
    // 画好了（十二推、十一等）、拿走了（十一推、十二等）
    ID3D12Fence *drawn = NULL, *taken = NULL;
    ID3D11Fence *drawn11 = NULL, *taken11 = NULL;
    UINT64 frame = 0;
    ID3D12CommandAllocator *rooms[SLOTS] = {};
    ID3D12GraphicsCommandList *list = NULL;
    SRWLOCK lock = SRWLOCK_INIT;

    ~ComposedChain()
    {
        if (drawn && frame) drawn->SetEventOnCompletion(frame, NULL); // 命令还在用贴图
        let_go(list);
        for (auto *&each : rooms) let_go(each);
        drop_buffers();
        for (auto *&each : lent12) let_go(each);
        for (auto *&each : lent) let_go(each);
        let_go(drawn11), let_go(taken11), let_go(drawn), let_go(taken);
        let_go(inner), let_go(context), let_go(device11);
        if (queue) queue->Release();
        let_go(factory);
    }
    bool is(REFIID iid) override { return one_of<IDXGIObject, IDXGIDeviceSubObject, IDXGISwapChain, IDXGISwapChain1, IDXGISwapChain2, IDXGISwapChain3, IDXGISwapChain4>(iid); }
    HRESULT __stdcall QueryInterface(REFIID iid, void **out) override
    {
        if (out && IsEqualGUID(iid, CHAIN_HANDLE)) return inner->QueryInterface(iid, out);
        return Com<Stub_IDXGISwapChain4>::QueryInterface(iid, out);
    }
    KGPU_PRIVATE_DATA
    void drop_buffers()
    {
        for (Resource *&each : buffers) let_go(each);
    }
    HRESULT make_buffers()
    {
        ID3D12Device *device = NULL;
        HRESULT hr = kgpu_get_device(IID_PPV_ARGS(&device));
        if (FAILED(hr)) return hr;
        inner->GetDesc1(&desc);
        D3D12_HEAP_PROPERTIES heap = { D3D12_HEAP_TYPE_DEFAULT, D3D12_CPU_PAGE_PROPERTY_UNKNOWN, D3D12_MEMORY_POOL_UNKNOWN, 0, 0 };
        D3D12_RESOURCE_DESC texture = {};
        texture.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
        texture.Width = desc.Width, texture.Height = desc.Height;
        texture.DepthOrArraySize = texture.MipLevels = 1;
        texture.Format = desc.Format;
        texture.SampleDesc.Count = 1;
        texture.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        for (UINT i = 0; i < desc.BufferCount && SUCCEEDED(hr); i++) {
            ID3D12Resource *made = NULL;
            hr = device->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &texture, D3D12_RESOURCE_STATE_PRESENT, NULL, IID_PPV_ARGS(&made));
            if (made) {
                buffers[i] = static_cast<Resource *>(static_cast<ID3D12Resource2 *>(made));
                buffers[i]->heap_flags = D3D12_HEAP_FLAG_ALLOW_DISPLAY | D3D12_HEAP_FLAG_SHARED | D3D12_HEAP_FLAG_DENY_BUFFERS | D3D12_HEAP_FLAG_DENY_NON_RT_DS_TEXTURES;
            }
        }
        for (UINT i = 0; i < LENT && SUCCEEDED(hr); i++) {
            D3D11_TEXTURE2D_DESC shared = { desc.Width, desc.Height, 1, 1, desc.Format, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE, 0,
                                            D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE };
            let_go(lent12[i]), let_go(lent[i]);
            hr = device11->CreateTexture2D(&shared, NULL, &lent[i]);
            IDXGIResource1 *shares = NULL;
            HANDLE handle = NULL;
            if (SUCCEEDED(hr)) hr = lent[i]->QueryInterface(IID_PPV_ARGS(&shares));
            if (SUCCEEDED(hr)) hr = shares->CreateSharedHandle(NULL, DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE, NULL, &handle);
            if (SUCCEEDED(hr)) hr = device->OpenSharedHandle(handle, IID_PPV_ARGS(&lent12[i]));
            if (handle) CloseHandle(handle);
            let_go(shares);
        }
        device->Release();
        index = 0;
        return hr;
    }
    HRESULT share_fence(ID3D12Device *device, ID3D12Fence **twelve, ID3D11Fence **eleven)
    {
        HANDLE handle = NULL;
        HRESULT hr = device->CreateFence(0, D3D12_FENCE_FLAG_SHARED, IID_PPV_ARGS(twelve));
        if (SUCCEEDED(hr)) hr = device->CreateSharedHandle(*twelve, NULL, GENERIC_ALL, NULL, &handle);
        if (SUCCEEDED(hr)) hr = device11->OpenSharedFence(handle, IID_PPV_ARGS(eleven));
        if (handle) CloseHandle(handle);
        return hr;
    }
    HRESULT start(IDXGIFactory2 *maker, const DXGI_SWAP_CHAIN_DESC1 *wanted)
    {
        HMODULE d3d11 = LoadLibraryW(L"d3d11.dll");
        CreateD3D11 create = d3d11 ? (CreateD3D11)(void *)GetProcAddress(d3d11, "D3D11CreateDevice") : NULL;
        if (!create) return DXGI_ERROR_INVALID_CALL;
        IDXGIAdapter1 *adapter = NULL;
        HRESULT hr = maker->EnumAdapters1(0, &adapter);
        if (FAILED(hr)) return hr;
        ID3D11Device *plain = NULL;
        ID3D11DeviceContext *first = NULL;
        IDXGISwapChain1 *made = NULL;
        ID3D12Device *device = NULL;
        hr = create(adapter, D3D_DRIVER_TYPE_UNKNOWN, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &plain, NULL, &first);
        if (SUCCEEDED(hr)) hr = plain->QueryInterface(IID_PPV_ARGS(&device11));
        if (SUCCEEDED(hr)) hr = first->QueryInterface(IID_PPV_ARGS(&context));
        if (SUCCEEDED(hr)) hr = maker->CreateSwapChainForComposition(plain, wanted, NULL, &made);
        if (SUCCEEDED(hr)) hr = made->QueryInterface(IID_PPV_ARGS(&inner));
        if (SUCCEEDED(hr)) hr = kgpu_get_device(IID_PPV_ARGS(&device));
        if (SUCCEEDED(hr)) hr = share_fence(device, &drawn, &drawn11);
        if (SUCCEEDED(hr)) hr = share_fence(device, &taken, &taken11);
        for (auto *&each : rooms)
            if (SUCCEEDED(hr)) hr = device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&each));
        if (SUCCEEDED(hr)) hr = device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, rooms[0], NULL, IID_PPV_ARGS(&list));
        if (SUCCEEDED(hr)) hr = list->Close();
        if (SUCCEEDED(hr)) hr = make_buffers();
        let_go(device), let_go(made), let_go(first), let_go(plain), let_go(adapter);
        return hr;
    }
    // 后备那张送到十一的后备缓冲里
    HRESULT carry()
    {
        const UINT64 turn = ++frame;
        const UINT at = (UINT)(turn % LENT);
        ID3D12CommandAllocator *room = rooms[turn % SLOTS];
        if (turn > SLOTS) drawn->SetEventOnCompletion(turn - SLOTS, NULL); // 这一格的命令还在跑就等
        HRESULT hr = room->Reset();
        if (SUCCEEDED(hr)) hr = list->Reset(room, NULL);
        if (FAILED(hr)) return hr;
        D3D12_RESOURCE_BARRIER turns[2] = {};
        for (UINT i = 0; i < 2; i++) {
            turns[i].Transition.pResource = i ? lent12[at] : static_cast<ID3D12Resource *>(buffers[index]);
            turns[i].Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
            turns[i].Transition.StateBefore = D3D12_RESOURCE_STATE_COMMON;
            turns[i].Transition.StateAfter = i ? D3D12_RESOURCE_STATE_COPY_DEST : D3D12_RESOURCE_STATE_COPY_SOURCE;
        }
        list->ResourceBarrier(2, turns);
        list->CopyResource(lent12[at], buffers[index]);
        for (auto &each : turns) each.Transition.StateBefore = each.Transition.StateAfter, each.Transition.StateAfter = D3D12_RESOURCE_STATE_COMMON;
        list->ResourceBarrier(2, turns);
        hr = list->Close();
        if (FAILED(hr)) return hr;
        if (turn > LENT) queue->Wait(taken, turn - LENT); // 上回借出去的那张还没拿走
        ID3D12CommandList *all[] = { list };
        queue->ExecuteCommandLists(1, all);
        queue->Signal(drawn, turn);
        ID3D11Texture2D *back = NULL;
        hr = inner->GetBuffer(0, IID_PPV_ARGS(&back));
        if (FAILED(hr)) return hr;
        context->Wait(drawn11, turn);
        context->CopyResource(back, lent[at]);
        context->Signal(taken11, turn);
        back->Release();
        return S_OK;
    }
    HRESULT __stdcall Present1(UINT interval, UINT flags, const DXGI_PRESENT_PARAMETERS *parameters) override
    {
        // 只试一试的不交；规矩（隔几拍、没说能撕的不许撕……）先问里头那张
        DXGI_PRESENT_PARAMETERS none = {};
        HRESULT hr = inner->Present1(interval, flags | DXGI_PRESENT_TEST, parameters ? parameters : &none);
        if (FAILED(hr) || (flags & DXGI_PRESENT_TEST)) return hr;
        AcquireSRWLockExclusive(&lock);
        hr = carry();
        if (SUCCEEDED(hr)) hr = inner->Present1(interval, flags, parameters ? parameters : &none);
        if (SUCCEEDED(hr)) index = (index + 1) % desc.BufferCount;
        ReleaseSRWLockExclusive(&lock);
        return device_hung ? DXGI_ERROR_DEVICE_REMOVED : hr;
    }
    HRESULT __stdcall Present(UINT interval, UINT flags) override { return Present1(interval, flags, NULL); }
    HRESULT __stdcall GetBuffer(UINT which, REFIID iid, void **out) override
    {
        if (out && !which && IsEqualGUID(iid, SHOWN_CHAIN)) {
            *out = inner;
            inner->AddRef();
            return S_OK;
        }
        if (!out || which >= desc.BufferCount || !buffers[which]) return DXGI_ERROR_INVALID_CALL;
        return buffers[which]->QueryInterface(iid, out);
    }
    HRESULT __stdcall ResizeBuffers(UINT count, UINT width, UINT height, DXGI_FORMAT format, UINT flags) override
    {
        for (Resource *each : buffers)
            if (each && each->refs > 1) return DXGI_ERROR_INVALID_CALL;
        AcquireSRWLockExclusive(&lock);
        HRESULT hr = inner->ResizeBuffers(count, width, height, format, flags);
        if (SUCCEEDED(hr)) {
            if (frame) drawn->SetEventOnCompletion(frame, NULL);
            drop_buffers();
            hr = make_buffers();
        }
        ReleaseSRWLockExclusive(&lock);
        return hr;
    }
    HRESULT __stdcall ResizeBuffers1(UINT count, UINT width, UINT height, DXGI_FORMAT format, UINT flags, const UINT *, IUnknown *const *) override
    {
        return ResizeBuffers(count, width, height, format, flags);
    }
    UINT __stdcall GetCurrentBackBufferIndex() override { return index; }
    HRESULT __stdcall GetDevice(REFIID iid, void **out) override { return kgpu_get_device(iid, out); }
    HRESULT __stdcall GetParent(REFIID iid, void **out) override { return factory->QueryInterface(iid, out); }
    // 别的都归里头那张答
    HRESULT __stdcall SetFullscreenState(WINBOOL full, IDXGIOutput *output) override { return inner->SetFullscreenState(full, output); }
    HRESULT __stdcall GetFullscreenState(WINBOOL *full, IDXGIOutput **output) override { return inner->GetFullscreenState(full, output); }
    HRESULT __stdcall GetDesc(DXGI_SWAP_CHAIN_DESC *out) override { return inner->GetDesc(out); }
    HRESULT __stdcall ResizeTarget(const DXGI_MODE_DESC *mode) override { return inner->ResizeTarget(mode); }
    HRESULT __stdcall GetContainingOutput(IDXGIOutput **output) override { return inner->GetContainingOutput(output); }
    HRESULT __stdcall GetFrameStatistics(DXGI_FRAME_STATISTICS *out) override { return inner->GetFrameStatistics(out); }
    HRESULT __stdcall GetLastPresentCount(UINT *out) override { return inner->GetLastPresentCount(out); }
    HRESULT __stdcall GetDesc1(DXGI_SWAP_CHAIN_DESC1 *out) override { return inner->GetDesc1(out); }
    HRESULT __stdcall GetFullscreenDesc(DXGI_SWAP_CHAIN_FULLSCREEN_DESC *out) override { return inner->GetFullscreenDesc(out); }
    HRESULT __stdcall GetHwnd(HWND *out) override { return inner->GetHwnd(out); }
    HRESULT __stdcall GetCoreWindow(REFIID iid, void **out) override { return inner->GetCoreWindow(iid, out); }
    WINBOOL __stdcall IsTemporaryMonoSupported() override { return inner->IsTemporaryMonoSupported(); }
    HRESULT __stdcall GetRestrictToOutput(IDXGIOutput **out) override { return inner->GetRestrictToOutput(out); }
    HRESULT __stdcall SetBackgroundColor(const DXGI_RGBA *color) override { return inner->SetBackgroundColor(color); }
    HRESULT __stdcall GetBackgroundColor(DXGI_RGBA *color) override { return inner->GetBackgroundColor(color); }
    HRESULT __stdcall SetRotation(DXGI_MODE_ROTATION turn) override { return inner->SetRotation(turn); }
    HRESULT __stdcall GetRotation(DXGI_MODE_ROTATION *turn) override { return inner->GetRotation(turn); }
    HRESULT __stdcall SetSourceSize(UINT width, UINT height) override { return inner->SetSourceSize(width, height); }
    HRESULT __stdcall GetSourceSize(UINT *width, UINT *height) override { return inner->GetSourceSize(width, height); }
    HRESULT __stdcall SetMaximumFrameLatency(UINT n) override { return inner->SetMaximumFrameLatency(n); }
    HRESULT __stdcall GetMaximumFrameLatency(UINT *n) override { return inner->GetMaximumFrameLatency(n); }
    HANDLE __stdcall GetFrameLatencyWaitableObject() override { return inner->GetFrameLatencyWaitableObject(); }
    HRESULT __stdcall SetMatrixTransform(const DXGI_MATRIX_3X2_F *matrix) override { return inner->SetMatrixTransform(matrix); }
    HRESULT __stdcall GetMatrixTransform(DXGI_MATRIX_3X2_F *matrix) override { return inner->GetMatrixTransform(matrix); }
    HRESULT __stdcall CheckColorSpaceSupport(DXGI_COLOR_SPACE_TYPE space, UINT *support) override { return inner->CheckColorSpaceSupport(space, support); }
    HRESULT __stdcall SetColorSpace1(DXGI_COLOR_SPACE_TYPE space) override { return inner->SetColorSpace1(space); }
    HRESULT __stdcall SetHDRMetaData(DXGI_HDR_METADATA_TYPE type, UINT size, void *data) override { return inner->SetHDRMetaData(type, size, data); }
};

static HRESULT compose(IUnknown *factory, IUnknown *owner, const DXGI_SWAP_CHAIN_DESC1 *desc, IDXGISwapChain1 **out)
{
    // 真 Windows：宽高是 0、给的不是画图的队列，不动 *out；别的错先清成空
    ID3D12CommandQueue *given = NULL;
    if (!desc->Width || !desc->Height || FAILED(owner->QueryInterface(IID_PPV_ARGS(&given)))) return DXGI_ERROR_INVALID_CALL;
    CommandQueue *queue = static_cast<CommandQueue *>(given);
    IDXGIFactory2 *maker = NULL;
    HRESULT hr = queue->desc.Type == D3D12_COMMAND_LIST_TYPE_DIRECT ? factory->QueryInterface(IID_PPV_ARGS(&maker)) : DXGI_ERROR_INVALID_CALL;
    if (SUCCEEDED(hr)) {
        *out = NULL;
        const bool writes = desc->BufferUsage & DXGI_USAGE_UNORDERED_ACCESS; // 后备不能乱序写：Direct3D 12 的画布都不行
        ComposedChain *chain = writes ? NULL : new (std::nothrow) ComposedChain;
        hr = chain ? S_OK : writes ? DXGI_ERROR_INVALID_CALL : E_OUTOFMEMORY;
        if (chain) {
            chain->factory = factory, factory->AddRef();
            chain->queue = queue, queue->AddRef();
            hr = chain->start(maker, desc);
            if (SUCCEEDED(hr)) hr = chain->QueryInterface(IID_PPV_ARGS(out));
            kgpu_trace("建合成画布 %ux%u 格式 %u 缓冲 %u 个，答 %08lx", desc->Width, desc->Height, desc->Format, desc->BufferCount, hr);
            chain->Release();
        }
        maker->Release();
    }
    given->Release();
    return hr;
}
