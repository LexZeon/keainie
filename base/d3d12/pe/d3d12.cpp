// SPDX-License-Identifier: MIT
// Keainie 自己写的 d3d12.dll（里程碑 M7b 第 ① 关）：建设备、如实报功能、命令队列、命令列表、围栏、清屏、回读。
// 依据只有公开文档（Direct3D 12 的参考：D3D12CreateDevice、ID3D12Device 各方法、D3D12_FEATURE 各项的结构）和 mingw-w64 的公开头文件；
// 行为拿 tools/d3d12-probe 在真 Windows 上的答案对。没做到的方法答 E_NOTIMPL 并说一行（stubs-d3d12.h），不装作成功。
// 画图的命令先录成一串（../kgpu.h 的 KGPU_OP_*），ExecuteCommandLists 时整串交给 Mac 那一半，一次过桥。
#include "common.h"
#include <d3d12.h>
#include "stubs-d3d12.h"

// 我们现在如实做到的级别。每做完一批功能再往上提，不先报高的
static const D3D_FEATURE_LEVEL HIGHEST_LEVEL = D3D_FEATURE_LEVEL_11_0;
static const D3D_SHADER_MODEL HIGHEST_SHADER_MODEL = D3D_SHADER_MODEL_5_1;

// 一个像素几个字节；0 是这种格式还不认（数照公开文档「DXGI_FORMAT enumeration」，和 Mac 那一半的 pixel_format 是同一批）
static UINT bytes_per_pixel(DXGI_FORMAT format)
{
    switch (format) {
    case DXGI_FORMAT_R32G32B32A32_FLOAT: return 16;
    case DXGI_FORMAT_R16G16B16A16_FLOAT: return 8;
    case DXGI_FORMAT_R10G10B10A2_UNORM:
    case DXGI_FORMAT_R8G8B8A8_UNORM:
    case DXGI_FORMAT_R8G8B8A8_UNORM_SRGB:
    case DXGI_FORMAT_B8G8R8A8_UNORM:
    case DXGI_FORMAT_B8G8R8A8_UNORM_SRGB:
    case DXGI_FORMAT_R32_FLOAT: return 4;
    case DXGI_FORMAT_R8_UNORM: return 1;
    default: return 0;
    }
}

// 每个对象都有的：SetName 只是调试用的名字，收下
#define KGPU_OBJECT \
    HRESULT __stdcall SetName(LPCWSTR) override { return S_OK; }

struct Resource final : Com<Stub_ID3D12Resource> {
    D3D12_RESOURCE_DESC desc;
    uint64_t object = 0;   // Mac 那一半的纹理或缓冲
    uint64_t contents = 0; // 程序能直接读写的缓冲：内容的地址
    ~Resource() { kgpu_drop(object); }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12Resource>(iid); }
    KGPU_OBJECT
    bool buffer() const { return desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER; }
    D3D12_RESOURCE_DESC *__stdcall GetDesc(D3D12_RESOURCE_DESC *__ret) override
    {
        *__ret = desc;
        return __ret;
    }
    HRESULT __stdcall Map(UINT subresource, const D3D12_RANGE *, void **data) override
    {
        if (!buffer() || subresource != 0 || !contents) return E_INVALIDARG;
        if (data) *data = (void *)(uintptr_t)contents;
        return S_OK;
    }
    void __stdcall Unmap(UINT, const D3D12_RANGE *) override {}
};

// 描述符堆里的一格。渲染目标视图：哪张纹理的哪一层
struct Slot {
    uint64_t texture;
    uint32_t mip, layer;
    DXGI_FORMAT format;
    uint32_t reserved[3];
};

struct DescriptorHeap final : Com<Stub_ID3D12DescriptorHeap> {
    D3D12_DESCRIPTOR_HEAP_DESC desc;
    Slot *slots = NULL;
    ~DescriptorHeap() { HeapFree(GetProcessHeap(), 0, slots); }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12DescriptorHeap>(iid); }
    KGPU_OBJECT
    D3D12_DESCRIPTOR_HEAP_DESC *__stdcall GetDesc(D3D12_DESCRIPTOR_HEAP_DESC *__ret) override
    {
        *__ret = desc;
        return __ret;
    }
    D3D12_CPU_DESCRIPTOR_HANDLE *__stdcall GetCPUDescriptorHandleForHeapStart(D3D12_CPU_DESCRIPTOR_HANDLE *__ret) override
    {
        __ret->ptr = (SIZE_T)slots;
        return __ret;
    }
};

struct Fence final : Com<Stub_ID3D12Fence> {
    CRITICAL_SECTION lock;
    UINT64 value;
    struct Waiter {
        UINT64 value;
        HANDLE event;
    } waiters[64];
    UINT waiting = 0;
    explicit Fence(UINT64 initial) : value(initial) { InitializeCriticalSection(&lock); }
    ~Fence() { DeleteCriticalSection(&lock); }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12Fence>(iid); }
    KGPU_OBJECT
    UINT64 __stdcall GetCompletedValue() override
    {
        EnterCriticalSection(&lock);
        UINT64 now = value;
        LeaveCriticalSection(&lock);
        return now;
    }
    HRESULT __stdcall SetEventOnCompletion(UINT64 wanted, HANDLE event) override
    {
        EnterCriticalSection(&lock);
        HRESULT hr = S_OK;
        if (value >= wanted) {
            if (event) SetEvent(event);
        } else if (!event || waiting == sizeof waiters / sizeof waiters[0]) {
            // 文档：event 给 NULL 是等到那个值再回来。交出去的现在都在 Signal 里等完了，到不了这里；到了说明还有没做的
            hr = E_NOTIMPL;
        } else {
            waiters[waiting++] = { wanted, event };
        }
        LeaveCriticalSection(&lock);
        return hr;
    }
    HRESULT __stdcall Signal(UINT64 reached) override
    {
        EnterCriticalSection(&lock);
        value = reached;
        UINT kept = 0;
        for (UINT i = 0; i < waiting; i++) {
            if (waiters[i].value <= reached) SetEvent(waiters[i].event);
            else waiters[kept++] = waiters[i];
        }
        waiting = kept;
        LeaveCriticalSection(&lock);
        return S_OK;
    }
};

struct CommandAllocator final : Com<Stub_ID3D12CommandAllocator> {
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12CommandAllocator>(iid); }
    KGPU_OBJECT
    HRESULT __stdcall Reset() override { return S_OK; }
};

struct CommandList final : Com<Stub_ID3D12GraphicsCommandList> {
    D3D12_COMMAND_LIST_TYPE type;
    uint8_t *stream = NULL;
    size_t used = 0, room = 0;
    bool open = true, broken = false;
    explicit CommandList(D3D12_COMMAND_LIST_TYPE kind) : type(kind) {}
    ~CommandList() { HeapFree(GetProcessHeap(), 0, stream); }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12CommandList, ID3D12GraphicsCommandList>(iid); }
    KGPU_OBJECT
    D3D12_COMMAND_LIST_TYPE __stdcall GetType() override { return type; }

    // 往命令串后面接一条；内存不够就把这张列表记成坏的，Close 时答出来
    template <class Op> Op *push(uint32_t op)
    {
        if (used + sizeof(Op) > room) {
            size_t bigger = room ? room * 2 : 4096;
            void *moved = stream ? HeapReAlloc(GetProcessHeap(), 0, stream, bigger) : HeapAlloc(GetProcessHeap(), 0, bigger);
            if (!moved) {
                broken = true;
                return NULL;
            }
            stream = (uint8_t *)moved;
            room = bigger;
        }
        Op *made = (Op *)(stream + used);
        memset(made, 0, sizeof *made);
        made->head.op = op;
        made->head.bytes = sizeof(Op);
        used += sizeof(Op);
        return made;
    }
    HRESULT __stdcall Close() override
    {
        if (!open) return E_FAIL;
        open = false;
        return broken ? E_OUTOFMEMORY : S_OK;
    }
    HRESULT __stdcall Reset(ID3D12CommandAllocator *, ID3D12PipelineState *) override
    {
        if (open) return E_FAIL;
        open = true;
        broken = false;
        used = 0;
        return S_OK;
    }
    // 渲染目标视图的内容在调用的这一刻就读出来（文档：CPU 描述符在记录命令时取用）
    void __stdcall ClearRenderTargetView(D3D12_CPU_DESCRIPTOR_HANDLE view, const FLOAT colour[4], UINT rect_count, const D3D12_RECT *) override
    {
        const Slot *slot = (const Slot *)view.ptr;
        if (rect_count) {
            static bool said;
            kgpu_not_done(said, "ClearRenderTargetView 只清几块矩形");
        }
        if (auto *op = push<kgpu_op_clear_color>(KGPU_OP_CLEAR_COLOR)) {
            op->texture = slot->texture;
            op->mip = slot->mip;
            op->layer = slot->layer;
            memcpy(op->rgba, colour, sizeof op->rgba);
        }
    }
    // Metal 自己管资源在什么状态，用不着转换
    void __stdcall ResourceBarrier(UINT, const D3D12_RESOURCE_BARRIER *) override {}
    // 先做两种：整层纹理拷进缓冲、缓冲里的一层拷进纹理（上传、回读都是这样走的）
    void __stdcall CopyTextureRegion(const D3D12_TEXTURE_COPY_LOCATION *to, UINT x, UINT y, UINT z, const D3D12_TEXTURE_COPY_LOCATION *from,
                                     const D3D12_BOX *box) override
    {
        Resource *source = static_cast<Resource *>(from->pResource), *target = static_cast<Resource *>(to->pResource);
        bool to_buffer = from->Type == D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX && !source->buffer() &&
                         to->Type == D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT && target->buffer();
        bool to_texture = from->Type == D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT && source->buffer() &&
                          to->Type == D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX && !target->buffer();
        Resource *texture = to_buffer ? source : target;
        UINT subresource = to_buffer ? from->SubresourceIndex : to->SubresourceIndex;
        if ((!to_buffer && !to_texture) || z || box || (to_buffer && (x || y)) || texture->desc.DepthOrArraySize > 1) {
            static bool said;
            kgpu_not_done(said, "CopyTextureRegion 除了缓冲和纹理之间整层拷以外的");
            return;
        }
        const D3D12_PLACED_SUBRESOURCE_FOOTPRINT &placed = to_buffer ? to->PlacedFootprint : from->PlacedFootprint;
        if (auto *op = push<kgpu_op_copy_texture_to_buffer>(to_buffer ? KGPU_OP_COPY_TEXTURE_TO_BUFFER : KGPU_OP_COPY_BUFFER_TO_TEXTURE)) {
            op->texture = texture->object;
            op->buffer = (to_buffer ? target : source)->object;
            op->buffer_offset = placed.Offset;
            op->mip = subresource;
            op->x = x;
            op->y = y;
            op->width = placed.Footprint.Width;
            op->height = placed.Footprint.Height;
            op->row_pitch = placed.Footprint.RowPitch;
        }
    }
};

struct CommandQueue final : Com<Stub_ID3D12CommandQueue> {
    D3D12_COMMAND_QUEUE_DESC desc;
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12CommandQueue>(iid); }
    KGPU_OBJECT
    D3D12_COMMAND_QUEUE_DESC *__stdcall GetDesc(D3D12_COMMAND_QUEUE_DESC *__ret) override
    {
        *__ret = desc;
        return __ret;
    }
    void __stdcall ExecuteCommandLists(UINT count, ID3D12CommandList *const *lists) override
    {
        for (UINT i = 0; i < count; i++) {
            CommandList *list = static_cast<CommandList *>(static_cast<ID3D12GraphicsCommandList *>(lists[i]));
            if (list->open || list->broken || !list->used) continue;
            kgpu_execute args = { (uint64_t)(uintptr_t)list->stream, list->used, 0, 0 };
            kgpu_call(KGPU_EXECUTE, &args);
        }
    }
    // 第一版：在这里等交出去的都画完，再把围栏推到那个值。慢但不错；以后改成 Mac 那一半画完了再回来推
    HRESULT __stdcall Signal(ID3D12Fence *fence, UINT64 value) override
    {
        if (!fence) return E_INVALIDARG;
        kgpu_call(KGPU_WAIT_IDLE, NULL);
        return fence->Signal(value);
    }
};

struct Device final : Com<Stub_ID3D12Device> {
    kgpu_device_info info;
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12Device>(iid); }
    KGPU_OBJECT
    UINT __stdcall GetNodeCount() override { return 1; }
    HRESULT __stdcall GetDeviceRemovedReason() override { return S_OK; }

    template <class T> static HRESULT made(T *object, REFIID iid, void **out)
    {
        if (!object) return E_OUTOFMEMORY;
        HRESULT hr = object->QueryInterface(iid, out);
        object->Release();
        return hr;
    }
    HRESULT __stdcall CreateCommandQueue(const D3D12_COMMAND_QUEUE_DESC *desc, REFIID iid, void **out) override
    {
        if (!desc || !out) return E_INVALIDARG;
        CommandQueue *queue = new (std::nothrow) CommandQueue;
        if (queue) queue->desc = *desc;
        return made(queue, iid, out);
    }
    HRESULT __stdcall CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE, REFIID iid, void **out) override
    {
        if (!out) return E_INVALIDARG;
        return made(new (std::nothrow) CommandAllocator, iid, out);
    }
    HRESULT __stdcall CreateCommandList(UINT, D3D12_COMMAND_LIST_TYPE type, ID3D12CommandAllocator *allocator, ID3D12PipelineState *, REFIID iid,
                                        void **out) override
    {
        if (!allocator || !out) return E_INVALIDARG;
        return made(new (std::nothrow) CommandList(type), iid, out);
    }
    HRESULT __stdcall CreateFence(UINT64 initial, D3D12_FENCE_FLAGS, REFIID iid, void **out) override
    {
        if (!out) return E_INVALIDARG;
        return made(new (std::nothrow) Fence(initial), iid, out);
    }
    HRESULT __stdcall CreateDescriptorHeap(const D3D12_DESCRIPTOR_HEAP_DESC *desc, REFIID iid, void **out) override
    {
        if (!desc || !out) return E_INVALIDARG;
        DescriptorHeap *heap = new (std::nothrow) DescriptorHeap;
        if (heap) {
            heap->desc = *desc;
            heap->slots = (Slot *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof(Slot) * (desc->NumDescriptors ? desc->NumDescriptors : 1));
            if (!heap->slots) {
                heap->Release();
                heap = NULL;
            }
        }
        return made(heap, iid, out);
    }
    UINT __stdcall GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE) override { return sizeof(Slot); }
    void __stdcall CreateRenderTargetView(ID3D12Resource *resource, const D3D12_RENDER_TARGET_VIEW_DESC *desc, D3D12_CPU_DESCRIPTOR_HANDLE to) override
    {
        Slot *slot = (Slot *)to.ptr;
        memset(slot, 0, sizeof *slot);
        if (!resource) return;
        Resource *target = static_cast<Resource *>(resource);
        slot->texture = target->object;
        slot->format = desc ? desc->Format : target->desc.Format;
        if (desc && desc->ViewDimension == D3D12_RTV_DIMENSION_TEXTURE2D) slot->mip = desc->Texture2D.MipSlice;
        if (desc && desc->ViewDimension == D3D12_RTV_DIMENSION_TEXTURE2DARRAY) {
            slot->mip = desc->Texture2DArray.MipSlice;
            slot->layer = desc->Texture2DArray.FirstArraySlice;
        }
    }
    HRESULT __stdcall CreateCommittedResource(const D3D12_HEAP_PROPERTIES *heap, D3D12_HEAP_FLAGS, const D3D12_RESOURCE_DESC *desc, D3D12_RESOURCE_STATES,
                                              const D3D12_CLEAR_VALUE *, REFIID iid, void **out) override
    {
        if (!heap || !desc) return E_INVALIDARG;
        if (out) *out = NULL;
        Resource *resource = new (std::nothrow) Resource;
        if (!resource) return E_OUTOFMEMORY;
        resource->desc = *desc;
        NTSTATUS status;
        if (desc->Dimension == D3D12_RESOURCE_DIMENSION_BUFFER) {
            bool visible = heap->Type == D3D12_HEAP_TYPE_UPLOAD || heap->Type == D3D12_HEAP_TYPE_READBACK ||
                           (heap->Type == D3D12_HEAP_TYPE_CUSTOM && heap->CPUPageProperty != D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE);
            kgpu_buffer_create args = { desc->Width, visible, 0, 0, 0 };
            status = kgpu_call(KGPU_BUFFER_CREATE, &args);
            resource->object = args.buffer;
            resource->contents = args.contents;
        } else {
            kgpu_texture_create args = {};
            args.dxgi_format = desc->Format;
            args.width = (uint32_t)desc->Width;
            args.height = desc->Height;
            args.depth_or_layers = desc->DepthOrArraySize;
            args.mips = desc->MipLevels;
            args.samples = desc->SampleDesc.Count;
            args.dimension = desc->Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE1D ? 1 : desc->Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D ? 3 : 2;
            args.use = KGPU_USE_SHADER_READ;
            if (desc->Flags & D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET) args.use |= KGPU_USE_RENDER_TARGET;
            if (desc->Flags & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) args.use |= KGPU_USE_SHADER_WRITE;
            status = kgpu_call(KGPU_TEXTURE_CREATE, &args);
            resource->object = args.texture;
            if (resource->desc.MipLevels == 0) resource->desc.MipLevels = 1;
        }
        if (status < 0 || !resource->object) {
            resource->Release();
            if (status == (NTSTATUS)0xC00000BB) {
                static bool said;
                kgpu_not_done(said, "CreateCommittedResource 这种格式或维数");
                return E_NOTIMPL;
            }
            return E_OUTOFMEMORY;
        }
        if (!out) { // 文档：ppvResource 给 NULL 只试建不建得成，答 S_FALSE
            resource->Release();
            return S_FALSE;
        }
        return made(resource, iid, out);
    }
    // 纹理的每个子资源拷进缓冲时怎么摆：行距对齐到 256（D3D12_TEXTURE_DATA_PITCH_ALIGNMENT），每个子资源的起点对齐到 512
    // （D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT）。先做不压缩的二维格式；别的格式各项答全 1（文档：描述不合法时这样答）
    void __stdcall GetCopyableFootprints(const D3D12_RESOURCE_DESC *desc, UINT first, UINT count, UINT64 base, D3D12_PLACED_SUBRESOURCE_FOOTPRINT *layouts,
                                         UINT *row_counts, UINT64 *row_sizes, UINT64 *total) override
    {
        UINT pixel = desc->Dimension == D3D12_RESOURCE_DIMENSION_BUFFER ? 1 : bytes_per_pixel(desc->Format);
        UINT mips = desc->MipLevels ? desc->MipLevels : 1;
        UINT64 at = base, end = base;
        for (UINT i = 0; i < count; i++) {
            UINT mip = (first + i) % mips;
            UINT64 width = desc->Width >> mip ? desc->Width >> mip : 1;
            UINT height = desc->Dimension == D3D12_RESOURCE_DIMENSION_BUFFER ? 1 : (desc->Height >> mip ? desc->Height >> mip : 1);
            if (!pixel || desc->Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D) {
                if (layouts) memset(&layouts[i], 0xff, sizeof layouts[i]);
                if (row_counts) row_counts[i] = ~0u;
                if (row_sizes) row_sizes[i] = ~0ull;
                end = ~0ull;
                continue;
            }
            UINT64 row = width * pixel;
            UINT pitch = desc->Dimension == D3D12_RESOURCE_DIMENSION_BUFFER ? (UINT)row : (UINT)((row + 255) & ~255ull);
            if (i) at = (end + 511) & ~511ull;
            if (layouts) {
                layouts[i].Offset = at;
                layouts[i].Footprint.Format = desc->Dimension == D3D12_RESOURCE_DIMENSION_BUFFER ? DXGI_FORMAT_UNKNOWN : desc->Format;
                layouts[i].Footprint.Width = (UINT)width;
                layouts[i].Footprint.Height = height;
                layouts[i].Footprint.Depth = 1;
                layouts[i].Footprint.RowPitch = pitch;
            }
            if (row_counts) row_counts[i] = height;
            if (row_sizes) row_sizes[i] = row;
            end = at + (UINT64)pitch * (height - 1) + row; // 最后一行只算到有内容的地方
        }
        if (total) *total = end == ~0ull ? end : end - base;
    }

    HRESULT __stdcall CheckFeatureSupport(D3D12_FEATURE feature, void *data, UINT size) override
    {
        HRESULT hr = check_feature(feature, data, size);
        if (kgpu_tracing()) {
            // 头一个 4 字节多半是程序填的问法（哪一级着色器模型、哪种格式），一起记下
            UINT first = data && size >= 4 ? *(const UINT *)data : 0;
            kgpu_trace("CheckFeatureSupport 第 %u 项 大小 %u 答 %08lx 头四字节 %08x", (UINT)feature, size, hr, first);
        }
        return hr;
    }
    HRESULT check_feature(D3D12_FEATURE feature, void *data, UINT size)
    {
        if (!data) return E_INVALIDARG;
        // 每一项先核对结构的大小（文档：大小不对答 E_INVALIDARG）
#define FEATURE(Type, name) \
    if (size != sizeof(Type)) return E_INVALIDARG; \
    Type *name = (Type *)data;
        switch (feature) {
        case D3D12_FEATURE_FEATURE_LEVELS: {
            FEATURE(D3D12_FEATURE_DATA_FEATURE_LEVELS, levels)
            if (!levels->NumFeatureLevels || !levels->pFeatureLevelsRequested) return E_INVALIDARG;
            D3D_FEATURE_LEVEL best = (D3D_FEATURE_LEVEL)0;
            for (UINT i = 0; i < levels->NumFeatureLevels; i++) {
                D3D_FEATURE_LEVEL asked = levels->pFeatureLevelsRequested[i];
                if (asked <= HIGHEST_LEVEL && asked > best) best = asked;
            }
            levels->MaxSupportedFeatureLevel = best;
            return S_OK;
        }
        case D3D12_FEATURE_SHADER_MODEL: {
            FEATURE(D3D12_FEATURE_DATA_SHADER_MODEL, model)
            // 真 Windows 实测（2022 的运行库只认到 6.2，问 6.7、6.6、6.5 都答成功、改成 6.2）：问得再新也只是改小，不报错
            if (model->HighestShaderModel > HIGHEST_SHADER_MODEL) model->HighestShaderModel = HIGHEST_SHADER_MODEL;
            return S_OK;
        }
        case D3D12_FEATURE_ROOT_SIGNATURE: {
            FEATURE(D3D12_FEATURE_DATA_ROOT_SIGNATURE, root)
            if (root->HighestVersion > D3D_ROOT_SIGNATURE_VERSION_1_0) root->HighestVersion = D3D_ROOT_SIGNATURE_VERSION_1_0;
            return S_OK;
        }
        case D3D12_FEATURE_D3D12_OPTIONS: {
            FEATURE(D3D12_FEATURE_DATA_D3D12_OPTIONS, options)
            memset(options, 0, sizeof *options);
            options->ResourceBindingTier = D3D12_RESOURCE_BINDING_TIER_1;
            options->ResourceHeapTier = D3D12_RESOURCE_HEAP_TIER_1;
            return S_OK;
        }
        case D3D12_FEATURE_ARCHITECTURE: {
            FEATURE(D3D12_FEATURE_DATA_ARCHITECTURE, arch)
            if (arch->NodeIndex) return E_INVALIDARG;
            arch->TileBasedRenderer = TRUE;
            arch->UMA = info.unified_memory;
            arch->CacheCoherentUMA = info.unified_memory;
            return S_OK;
        }
        case D3D12_FEATURE_ARCHITECTURE1: {
            FEATURE(D3D12_FEATURE_DATA_ARCHITECTURE1, arch)
            if (arch->NodeIndex) return E_INVALIDARG;
            arch->TileBasedRenderer = TRUE;
            arch->UMA = info.unified_memory;
            arch->CacheCoherentUMA = info.unified_memory;
            arch->IsolatedMMU = TRUE;
            return S_OK;
        }
        case D3D12_FEATURE_GPU_VIRTUAL_ADDRESS_SUPPORT: {
            FEATURE(D3D12_FEATURE_DATA_GPU_VIRTUAL_ADDRESS_SUPPORT, address)
            address->MaxGPUVirtualAddressBitsPerResource = 40;
            address->MaxGPUVirtualAddressBitsPerProcess = 40;
            return S_OK;
        }
        case D3D12_FEATURE_FORMAT_SUPPORT: {
            FEATURE(D3D12_FEATURE_DATA_FORMAT_SUPPORT, format)
            format->Support1 = D3D12_FORMAT_SUPPORT1_NONE;
            format->Support2 = D3D12_FORMAT_SUPPORT2_NONE;
            if (bytes_per_pixel(format->Format))
                format->Support1 = D3D12_FORMAT_SUPPORT1_TEXTURE2D | D3D12_FORMAT_SUPPORT1_RENDER_TARGET;
            return S_OK;
        }
        // 这几组里的功能现在一样都没做：如实答全 0
#define NOTHING_YET(which, Type) \
    case which: { \
        FEATURE(Type, nothing) \
        memset(nothing, 0, sizeof *nothing); \
        return S_OK; \
    }
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS1, D3D12_FEATURE_DATA_D3D12_OPTIONS1)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS2, D3D12_FEATURE_DATA_D3D12_OPTIONS2)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS3, D3D12_FEATURE_DATA_D3D12_OPTIONS3)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS4, D3D12_FEATURE_DATA_D3D12_OPTIONS4)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS5, D3D12_FEATURE_DATA_D3D12_OPTIONS5)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS6, D3D12_FEATURE_DATA_D3D12_OPTIONS6)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS7, D3D12_FEATURE_DATA_D3D12_OPTIONS7)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS9, D3D12_FEATURE_DATA_D3D12_OPTIONS9)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS11, D3D12_FEATURE_DATA_D3D12_OPTIONS11)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS12, D3D12_FEATURE_DATA_D3D12_OPTIONS12)
        default: {
            static bool said;
            kgpu_not_done(said, "CheckFeatureSupport 这一项");
            return E_INVALIDARG;
        }
        }
    }
};

static HRESULT create_device(D3D_FEATURE_LEVEL minimum, REFIID iid, void **out);

extern "C" HRESULT WINAPI D3D12CreateDevice(IUnknown *, D3D_FEATURE_LEVEL minimum, REFIID iid, void **out)
{
    HRESULT hr = create_device(minimum, iid, out);
    kgpu_trace("D3D12CreateDevice 最低 %04x %s 答 %08lx", (UINT)minimum, out ? "要建" : "只问", hr);
    return hr;
}

static HRESULT create_device(D3D_FEATURE_LEVEL minimum, REFIID iid, void **out)
{
    if (out) *out = NULL;
    // 文档：最低级别不能低于 11_0；显卡到不了要的级别就建不成
    if (minimum < D3D_FEATURE_LEVEL_11_0) return E_INVALIDARG;
    kgpu_device_info info;
    if (kgpu_call(KGPU_DEVICE_INFO, &info) < 0 || !info.found) return DXGI_ERROR_UNSUPPORTED;
    if (minimum > HIGHEST_LEVEL) return DXGI_ERROR_UNSUPPORTED;
    if (!out) return S_FALSE; // 文档：ppDevice 给 NULL 只问建不建得成
    Device *device = new (std::nothrow) Device;
    if (!device) return E_OUTOFMEMORY;
    device->info = info;
    HRESULT hr = device->QueryInterface(iid, out);
    device->Release();
    return hr;
}

// 调试层我们没有
extern "C" HRESULT WINAPI D3D12GetDebugInterface(REFIID iid, void **out)
{
    if (out) *out = NULL;
    kgpu_trace_iid("D3D12GetDebugInterface", iid);
    return E_NOINTERFACE;
}

// d3d12.dll 别的有文档的导出函数：还没做，如实答 E_NOTIMPL、说一行。先占住名字，免得程序一导入就装不上
#define NOT_DONE_EXPORT(name, arguments) \
    extern "C" HRESULT WINAPI name arguments \
    { \
        static bool said; \
        kgpu_not_done(said, #name); \
        return E_NOTIMPL; \
    }
NOT_DONE_EXPORT(D3D12SerializeRootSignature, (const D3D12_ROOT_SIGNATURE_DESC *, D3D_ROOT_SIGNATURE_VERSION, ID3DBlob **, ID3DBlob **))
NOT_DONE_EXPORT(D3D12CreateRootSignatureDeserializer, (LPCVOID, SIZE_T, REFIID, void **))
NOT_DONE_EXPORT(D3D12SerializeVersionedRootSignature, (const D3D12_VERSIONED_ROOT_SIGNATURE_DESC *, ID3DBlob **, ID3DBlob **))
NOT_DONE_EXPORT(D3D12CreateVersionedRootSignatureDeserializer, (LPCVOID, SIZE_T, REFIID, void **))
NOT_DONE_EXPORT(D3D12EnableExperimentalFeatures, (UINT, const IID *, void *, UINT *))
extern "C" HRESULT WINAPI D3D12GetInterface(REFCLSID which, REFIID iid, void **out)
{
    if (out) *out = NULL;
    kgpu_trace_iid("D3D12GetInterface 类", which);
    kgpu_trace_iid("D3D12GetInterface 接口", iid);
    return E_NOINTERFACE;
}

extern "C" BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, void *)
{
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(self);
        kgpu_attach(self);
    }
    return TRUE;
}
