// SPDX-License-Identifier: MIT
// Keainie 自己写的 d3d12.dll（里程碑 M7b）：建设备、如实报功能、命令队列、命令列表、围栏、清屏、回读；
// 根签名（序列化、建）、图形管线状态（DXIL 交给 Mac 那一半翻成 Metal）、画三角形要的那几条命令。
// 依据只有公开文档（Direct3D 12 的参考：D3D12CreateDevice、ID3D12Device 各方法、D3D12_FEATURE 各项的结构）和 mingw-w64 的公开头文件；
// 行为拿 tools/d3d12-probe 在真 Windows 上的答案对。没做到的方法答 E_NOTIMPL 并说一行（stubs-d3d12.h），不装作成功。
// 画图的命令先录成一串（../kgpu.h 的 KGPU_OP_*），ExecuteCommandLists 时整串交给 Mac 那一半，一次过桥。
#include "common.h"
#include "shared.h"
#include <d3d11_4.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include "stubs-d3d12.h"
#include "dxbc.h"
#include <initializer_list>
#include <type_traits>

// 报到哪一级（ADR 0315）。照文档抠字眼，我们连 11_0 都没做全，可 D3D12 没有更低的可报。报现在的游戏要看的最少那一组：12_0、6.6、绑定 2 档、
// 带类型的资源上和描述符堆里的 64 位原子。前面几样影之刃零缺一样就弹窗退出；描述符堆那样缺了照样开，可是虚拟几何整个不走，树干、竹子、房子都不画
// （v5-74 只看开不开，漏了；v5-77 按画面和一帧画几条重量的）。少报了也画得一样的才不报：12_1、绑定 3 档、组内共享的 64 位原子、当独立显卡。
// 报了还没做全的（程序真用到时建管线、建资源当场失败，日志里说缺什么；几样不出声的列在 BACKLOG 的 B127）：
//   12_0：按块分配的资源（TiledResourcesTier 照实答 0）、逻辑运算（照实答 0）；取最小、最大的过滤（先当平均的用，日志里说）；
//   绑定 2 档：资源数组（着色器里 t[i] 这种，从描述符堆里直接取的行）；
//   6.x：QuadReadLaneAt、WaveMatch、WaveMultiPrefix、IsHelperLane；WaveSize（照显卡自己的道数跑，没说）；
//   64 位原子：只有不要原值的。纹理上取大、取小（苹果第 8 代显卡就只有这两样），缓冲上再加上加、与、或、异或（拆成两半做）。
//     拆成两半的不是一个整的：有线程同时在同一格上各做一种的可能算错。一个着色器里看着像有的，日志里说一声；两次 Dispatch 之间的看不出来。
// 哪一项答什么、为什么，逐条在 tools/d3d12-probe/answers/claims.tsv，ours.sh 每次对
static const D3D_FEATURE_LEVEL HIGHEST_LEVEL = D3D_FEATURE_LEVEL_12_0;
static const D3D_SHADER_MODEL HIGHEST_SHADER_MODEL = D3D_SHADER_MODEL_6_6;
static const UINT ADDRESS_BITS = 40; // 一个资源、一个进程的显卡地址有几位（OPTIONS 和 GPU_VIRTUAL_ADDRESS_SUPPORT 答同一个数）

// 一个像素几个字节；0 是这种格式还不认（数照公开文档「DXGI_FORMAT enumeration」，和 Mac 那一半的 pixel_format 是同一批）
// 每块几字节、块宽、哪一类（表在 ../formats.h，两半共用）；表里没有的答 false
struct FormatInfo {
    UINT bytes, block, kind;
};
static bool format_info(DXGI_FORMAT format, FormatInfo &info)
{
    switch ((UINT)format) {
#define F(number, name, bytes, block, metal, kind) \
    case number: info = { bytes, block, kind }; return true;
#include "../formats.h"
#undef F
    default: info = {}; return false;
    }
}

#include "../format_uses.h"

// 不压缩的格式一个像素几字节；块压缩和不认的答 0
static UINT bytes_per_pixel(DXGI_FORMAT format)
{
    FormatInfo info;
    return format_info(format, info) && info.block == 1 ? info.bytes : 0;
}

// 深度带模板的有两面，子资源号先数完所有 mip、所有层的深度，再数模板（文档「Subresources」的 plane slice；探针 planar_）
static bool two_faces(DXGI_FORMAT format) { return (format >= 19 && format <= 22) || (format >= 44 && format <= 47); }

// mip 0 级给 0 时有几级：最长的一边一直减半到 1
static UINT full_chain(const D3D12_RESOURCE_DESC &desc)
{
    UINT64 longest = desc.Width;
    if (desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE1D && desc.Height > longest) longest = desc.Height;
    if (desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D && desc.DepthOrArraySize > longest) longest = desc.DepthOrArraySize;
    UINT levels = 1;
    while (longest > 1) longest >>= 1, levels++;
    return levels;
}

// 深度模板格式，以及建深度纹理常用的无类型格式（Mac 那一半的 depth_format 认的同一批）
static bool depth_format(DXGI_FORMAT format)
{
    switch (format) {
    case DXGI_FORMAT_D32_FLOAT:
    case DXGI_FORMAT_R32_TYPELESS:
    case DXGI_FORMAT_D32_FLOAT_S8X24_UINT:
    case DXGI_FORMAT_R32G8X24_TYPELESS:
    case DXGI_FORMAT_D24_UNORM_S8_UINT:
    case DXGI_FORMAT_R24G8_TYPELESS:
    case DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS: // 这四种平时只当视图的格式，拿来建深度缓冲真 Windows 也答行（探针 deep_create_）
    case DXGI_FORMAT_X32_TYPELESS_G8X24_UINT:
    case DXGI_FORMAT_R24_UNORM_X8_TYPELESS:
    case DXGI_FORMAT_X24_TYPELESS_G8_UINT:
    case DXGI_FORMAT_D16_UNORM:
    case DXGI_FORMAT_R16_TYPELESS: return true;
    default: return false;
    }
}

// 每个对象都有的：SetName 只是调试用的名字，收下
// 调试名存在哪个 GUID 下（公开 SDK 的 d3dcommon.h 里叫 WKPDID_D3DDebugObjectNameW）：探针 private_name 在真 Windows 上 SetName 以后读回来对过
static const GUID kgpu_debug_name = { 0x4cca5fd8, 0x921f, 0x42c8, { 0x85, 0x66, 0x70, 0xca, 0xf2, 0xa9, 0xb7, 0x41 } };
#define KGPU_OBJECT \
    KGPU_PRIVATE_DATA \
    HRESULT __stdcall SetName(LPCWSTR name) override \
    { \
        return private_data.put(kgpu_debug_name, name ? (UINT)(lstrlenW(name) + 1) * sizeof(WCHAR) : 0, name, NULL); \
    }
// 设备的子对象：GetDevice 给回建它的设备（一块显卡只有一个设备，见 create_device）；
// 子对象活着就拿着设备的一个引用（真 Windows 实测：探针 device_identity 建一个围栏，设备的引用数多 1）
static HRESULT kgpu_get_device(REFIID iid, void **out);
static IUnknown *kgpu_hold_device();
struct DeviceRef {
    IUnknown *device = kgpu_hold_device();
    DeviceRef() = default;
    DeviceRef(const DeviceRef &) = delete;
    ~DeviceRef()
    {
        if (device) device->Release();
    }
};
#define KGPU_CHILD \
    KGPU_OBJECT \
    DeviceRef device_ref; \
    HRESULT __stdcall GetDevice(REFIID iid, void **out) override { return kgpu_get_device(iid, out); }

struct Heap;
// GetHeapProperties 答的标志里总说清这块内存放的是哪一类；GetDesc 的对齐给 0 的填上默认的（share12/align，真 Windows 两版一样）
inline D3D12_HEAP_FLAGS heap_holds(const D3D12_RESOURCE_DESC &desc)
{
    if (desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER) return D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS;
    return desc.Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL) ? D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES
                                                                                                          : D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES;
}
inline UINT64 usual_alignment(const D3D12_RESOURCE_DESC &desc)
{
    return desc.SampleDesc.Count > 1 ? D3D12_DEFAULT_MSAA_RESOURCE_PLACEMENT_ALIGNMENT : D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT;
}

struct Resource final : Com<Stub_ID3D12Resource2> {
    D3D12_RESOURCE_DESC desc;
    D3D12_HEAP_PROPERTIES heap_properties = {};
    D3D12_HEAP_FLAGS heap_flags = D3D12_HEAP_FLAG_NONE;
    IUnknown *heap = NULL; // 放置资源：它所在的堆（文档：放置资源拿着堆的引用）
    uint64_t object = 0;   // Mac 那一半的纹理或缓冲
    uint64_t contents = 0; // 程序能直接读写的缓冲：内容的地址
    uint64_t gpu_address = 0;
    bool direct = false; // 贴图：CPU 直接读写得了
    kmt::Handle shared = 0; // 共用的：内核那一头的号
    ~Resource()
    {
        if (shared) {
            const kmt::Calls &calls = kmt::calls_for(kgpu_adapter_luid());
            const kmt::Destroy gone = { calls.owner, shared, NULL, 0 };
            calls.destroy(&gone);
        }
        kgpu_drop(object);
        if (heap) heap->Release();
    }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12Resource, ID3D12Resource1, ID3D12Resource2>(iid); }
    HRESULT __stdcall GetHeapProperties(D3D12_HEAP_PROPERTIES *properties, D3D12_HEAP_FLAGS *flags) override
    {
        if (properties) *properties = heap_properties;
        if (flags) *flags = heap_flags;
        return S_OK;
    }
    KGPU_CHILD
    bool buffer() const { return desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER; }
    D3D12_RESOURCE_DESC *__stdcall GetDesc(D3D12_RESOURCE_DESC *__ret) override
    {
        *__ret = desc;
        return __ret;
    }
    HRESULT __stdcall Map(UINT subresource, const D3D12_RANGE *, void **data) override
    {
        // 自定义堆里 CPU 看得见的贴图：摆法不公开，只能给 NULL、用 WriteToSubresource 读写（文档「ID3D12Resource::Map」；探针 custom_texture）
        if (!buffer()) return direct && !data ? S_OK : E_INVALIDARG;
        if (subresource != 0 || !contents) return E_INVALIDARG;
        if (data) *data = (void *)(uintptr_t)contents;
        return S_OK;
    }
    void __stdcall Unmap(UINT, const D3D12_RANGE *) override {}
    HRESULT bytes(UINT subresource, const D3D12_BOX *box, void *data, UINT row_pitch, UINT slice_pitch, bool write)
    {
        const UINT mips = desc.MipLevels ? desc.MipLevels : 1;
        const bool volume = desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
        if (buffer() || !direct || !data || subresource >= mips * (volume ? 1u : desc.DepthOrArraySize)) return E_INVALIDARG;
        if (box && (box->right <= box->left || box->bottom <= box->top || box->back <= box->front)) return S_OK; // 空盒子什么都不做
        kgpu_texture_bytes args = {};
        args.texture = object;
        args.data = (uint64_t)(uintptr_t)data;
        args.row_pitch = row_pitch, args.slice_pitch = slice_pitch;
        args.mip = subresource % mips, args.layer = volume ? 0 : subresource / mips;
        args.width = args.height = args.depth = 0xffffffff; // 到边上为止
        if (box) args.x = box->left, args.y = box->top, args.z = box->front, args.width = box->right - box->left, args.height = box->bottom - box->top, args.depth = box->back - box->front;
        args.write = write;
        return kgpu_call(KGPU_TEXTURE_BYTES, &args) < 0 ? E_INVALIDARG : S_OK;
    }
    HRESULT __stdcall WriteToSubresource(UINT subresource, const D3D12_BOX *box, const void *data, UINT row_pitch, UINT slice_pitch) override
    {
        return bytes(subresource, box, (void *)data, row_pitch, slice_pitch, true);
    }
    HRESULT __stdcall ReadFromSubresource(void *data, UINT row_pitch, UINT slice_pitch, UINT subresource, const D3D12_BOX *box) override
    {
        return bytes(subresource, box, data, row_pitch, slice_pitch, false);
    }
    // 文档：缓冲答它的 GPU 虚拟地址，纹理答 0
    D3D12_GPU_VIRTUAL_ADDRESS __stdcall GetGPUVirtualAddress() override { return buffer() ? gpu_address : 0; }
};

// 堆：Mac 那一半的放置堆，资源按偏移放进去
struct Heap final : Com<Stub_ID3D12Heap1> {
    D3D12_HEAP_DESC desc;
    uint64_t object = 0;
    ~Heap() { kgpu_drop(object); }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12Heap, ID3D12Heap1>(iid); }
    KGPU_CHILD
    D3D12_HEAP_DESC *__stdcall GetDesc(D3D12_HEAP_DESC *__ret) override
    {
        *__ret = desc;
        return __ret;
    }
};

// 查询堆：遮挡、时间戳在 Mac 那一半（kgpu.h 的 kgpu_query_heap_create）；管线统计还没做，解析出来全 0
struct QueryHeap final : Com<Stub_ID3D12QueryHeap> {
    D3D12_QUERY_HEAP_TYPE type;
    uint64_t object = 0;
    ~QueryHeap() { kgpu_drop(object); }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12QueryHeap>(iid); }
    KGPU_CHILD
};

// 命令签名（ExecuteIndirect 用）：现在做一条参数只有一个画、带索引画或算的（参数摆法 D3D12 和 Metal 一样）
struct CommandSignature final : Com<Stub_ID3D12CommandSignature> {
    uint32_t kind = 0, stride = 0, extra_count = 0;
    kgpu_indirect_extra *extra = NULL; // 画、算前面还要换的
    ~CommandSignature() { HeapFree(GetProcessHeap(), 0, extra); }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12CommandSignature>(iid); }
    KGPU_CHILD
};

// 一块字节：序列化的根签名、出错的说明
struct Blob final : Com<Stub_ID3D10Blob> {
    void *data = NULL;
    SIZE_T size = 0;
    ~Blob() { HeapFree(GetProcessHeap(), 0, data); }
    bool is(REFIID iid) override { return one_of<ID3D10Blob>(iid); }
    LPVOID __stdcall GetBufferPointer() override { return data; }
    SIZE_T __stdcall GetBufferSize() override { return size; }
    static Blob *make(SIZE_T bytes)
    {
        Blob *blob = new (std::nothrow) Blob;
        if (!blob) return NULL;
        blob->data = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, bytes ? bytes : 1);
        if (!blob->data) {
            blob->Release();
            return NULL;
        }
        blob->size = bytes;
        return blob;
    }
};

// 根签名：序列化的 RTS0 段交给 Mac 那一半读，画图、计算之前它照着找着色器要的资源
struct RootSignature final : Com<Stub_ID3D12RootSignature> {
    uint32_t version = 0, parameters = 0, samplers = 0, flags = 0;
    uint64_t content[2] = {}; // RTS0 段的摘要：两个内容一样的根签名，对管线来说就是同一个
    uint64_t object = 0; // Mac 那一半读好的根签名（带静态采样器）
    uint8_t kinds[64] = {}, constants[64] = {}; // 每个参数是哪一种（D3D12_ROOT_PARAMETER_TYPE），根常量有几个；建命令签名时要对
    ~RootSignature() { kgpu_drop(object); }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12RootSignature>(iid); }
    KGPU_CHILD
};

// 128 位的摘要：两条道各吃一遍，一次 8 个字节。用来认「是不是同一条管线」，也用来看存下来的东西坏没坏；不防有心人（他能动的只有自己程序的缓存）。
// 每建一条管线都要算，所以要快：MD5 那种一秒几百 MB 的，几万条管线要多花好几秒
struct Digest {
    uint64_t a = 0x9e3779b97f4a7c15ull, b = 0xc2b2ae3d27d4eb4full;
    void eat(uint64_t word)
    {
        a = (a ^ word) * 0xff51afd7ed558ccdull;
        a ^= a >> 32;
        b = (b + word) * 0xc4ceb9fe1a85ec53ull;
        b ^= b >> 29;
    }
    void eat(const void *data, SIZE_T size)
    {
        const uint8_t *at = (const uint8_t *)data;
        eat((uint64_t)size); // 长度也算进去：前一段的尾巴和后一段的头不会混
        uint64_t word;
        for (; size >= 8; at += 8, size -= 8) memcpy(&word, at, 8), eat(word);
        if (!size) return;
        word = 0;
        memcpy(&word, at, size);
        eat(word);
    }
    bool operator==(const Digest &other) const { return a == other.a && b == other.b; }
    bool operator!=(const Digest &other) const { return !(*this == other); }
};

// 管线库记着哪条管线，但不占它的引用：程序放掉最后一个，管线就没了（真 Windows 这时 Release 答 0，探针 library_late）。
// 管线没了的时候把 state 清掉；这一小块谁都不用了才还
struct PipelineState;
struct Remembered {
    LONG refs;
    PipelineState *state; // 拿着 remembered_lock 读写
};
static CRITICAL_SECTION remembered_lock = { (PRTL_CRITICAL_SECTION_DEBUG)-1, -1, 0, 0, 0, 0 };
static void forget(Remembered *one)
{
    if (one && !InterlockedDecrement(&one->refs)) HeapFree(GetProcessHeap(), 0, one);
}

struct PipelineState final : Com<Stub_ID3D12PipelineState> {
    uint64_t object = 0;
    Digest identity; // 照什么建的：着色器的字节、根签名的内容、各种状态。GetCachedBlob、管线库靠它认
    bool compute = false;
    Remembered *remembered = NULL; // 进过管线库的才有
    ~PipelineState()
    {
        if (remembered) {
            EnterCriticalSection(&remembered_lock);
            remembered->state = NULL;
            LeaveCriticalSection(&remembered_lock);
            forget(remembered);
        }
        kgpu_drop(object);
    }
    // 给库记的那一份；没内存答 NULL，库就当不知道有这一条，要的时候重建
    Remembered *remember()
    {
        EnterCriticalSection(&remembered_lock);
        if (!remembered && (remembered = (Remembered *)HeapAlloc(GetProcessHeap(), 0, sizeof *remembered))) *remembered = { 1, this };
        Remembered *one = remembered;
        if (one) InterlockedIncrement(&one->refs);
        LeaveCriticalSection(&remembered_lock);
        return one;
    }
    // 还活着就多拿一个引用给出去
    static PipelineState *alive(Remembered *one)
    {
        if (!one) return NULL;
        EnterCriticalSection(&remembered_lock);
        PipelineState *state = one->state && one->state->add_ref_if_alive() ? one->state : NULL;
        LeaveCriticalSection(&remembered_lock);
        return state;
    }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12PipelineState>(iid); }
    KGPU_CHILD
    HRESULT __stdcall GetCachedBlob(ID3DBlob **out) override;
};

// GetCachedBlob 给出去的一小块。翻好的着色器我们自己存在盘上（unix/store.h），程序不拿这一块也一样快，所以里头只有「这是照什么建的」：
// 程序把它随建管线的描述交回来，对得上才收，对不上、截短、改过的都答 E_INVALIDARG（探针 cached_blob_use）
struct CachedPipeline {
    uint32_t magic, scheme;
    Digest identity, check; // check 是前面几样的摘要：改了哪一位都看得出来
    static const uint32_t MAGIC = 0x4e50414b; // KAPN
    // 身份怎么算的，算法一改就加一。旧的交回来答 D3D12_ERROR_DRIVER_VERSION_MISMATCH（文档：换了驱动程序，存下来的不能用了，重建一份）
    static const uint32_t SCHEME = 1;
    void seal()
    {
        check = Digest();
        check.eat(this, offsetof(CachedPipeline, check));
    }
    static HRESULT fits(const D3D12_CACHED_PIPELINE_STATE &given, const Digest &identity)
    {
        if (!given.pCachedBlob) return S_OK; // 没给地址的，长度写了多少都当没给
        CachedPipeline kept, again;
        if (given.CachedBlobSizeInBytes != sizeof kept) return E_INVALIDARG;
        memcpy(&kept, given.pCachedBlob, sizeof kept);
        if (kept.magic != MAGIC) return E_INVALIDARG;
        if (kept.scheme != SCHEME) return D3D12_ERROR_DRIVER_VERSION_MISMATCH;
        again = kept, again.seal();
        return again.check == kept.check && kept.identity == identity ? S_OK : E_INVALIDARG;
    }
};
HRESULT __stdcall PipelineState::GetCachedBlob(ID3DBlob **out)
{
    if (!out) return E_INVALIDARG;
    *out = NULL;
    CachedPipeline kept = { CachedPipeline::MAGIC, CachedPipeline::SCHEME, identity, {} };
    kept.seal();
    Blob *blob = Blob::make(sizeof kept);
    if (!blob) return E_OUTOFMEMORY;
    memcpy(blob->data, &kept, sizeof kept);
    *out = blob;
    return S_OK;
}

// 从管线库里拿的时候带着这个走建管线那条路：描述算出来的身份对不上就不给；库里已经有建好的就给那一条，不再建
struct Wanted {
    Digest identity;
    PipelineState *live = NULL;
};

// 描述符堆里的一格就是 ../kgpu.h 的 kgpu_descriptor（32 字节）：Mac 那一半交命令时照地址直接读
typedef kgpu_descriptor Slot;
static_assert(sizeof(Slot) == 32, "描述符一格 32 字节，和真 Windows 答的一样");

// 着色器看得见的堆按 64K 对齐、整块地分配，Mac 那一半把这块内存直接包成 Metal 缓冲（memory），着色器按下标读（无绑定）
struct DescriptorHeap final : Com<Stub_ID3D12DescriptorHeap> {
    D3D12_DESCRIPTOR_HEAP_DESC desc;
    Slot *slots = NULL;
    uint64_t memory = 0;
    bool whole = false; // slots 是 VirtualAlloc 的
    ~DescriptorHeap()
    {
        kgpu_drop(memory);
        if (whole) VirtualFree(slots, 0, MEM_RELEASE);
        else HeapFree(GetProcessHeap(), 0, slots);
    }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12DescriptorHeap>(iid); }
    KGPU_CHILD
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
    // 着色器看得见的堆：GPU 句柄也是这一格的地址（同一个进程，Mac 那一半直接读）；看不见的堆答 0（文档：没有 GPU 句柄）
    D3D12_GPU_DESCRIPTOR_HANDLE *__stdcall GetGPUDescriptorHandleForHeapStart(D3D12_GPU_DESCRIPTOR_HANDLE *__ret) override
    {
        __ret->ptr = (desc.Flags & D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE) ? (UINT64)(uintptr_t)slots : 0;
        return __ret;
    }
};

// GPU 卡住了（Mac 那一半发现交出去的命令太久没做完，见 unix/gpu.mm「GPU 卡住的保险」）：照 Windows 上 GPU 没反应被系统重置以后的样子答——
// GetDeviceRemovedReason 答 DXGI_ERROR_DEVICE_HUNG，Present 答 DXGI_ERROR_DEVICE_REMOVED，围栏走到 UINT64_MAX
// （文档「ID3D12Fence::GetCompletedValue」：设备没了答 UINT64_MAX），等着的都放行，程序自己收场
static LONG device_hung;
static void mark_hung()
{
    if (InterlockedExchange(&device_hung, 1) == 0) kgpu_trace("GPU 卡住了：交出去的命令太久没做完，不再往 GPU 交，报设备挂起（DXGI_ERROR_DEVICE_HUNG）");
}

// 一次等好几个围栏（SetEventOnMultipleFenceCompletion）：每个围栏上各挂一处，共用一个这个。left 是还差几处，正好减到 0 的那一次设事件，
// 再往下减的不设，所以事件只响一次。等全到的从个数数起，等任一个的从 1 数起
struct Gate {
    LONG left, refs;
    HANDLE event;
    void drop()
    {
        if (!InterlockedDecrement(&refs)) HeapFree(GetProcessHeap(), 0, this);
    }
    void reached()
    {
        if (!InterlockedDecrement(&left)) SetEvent(event);
        drop();
    }
};

struct Fence final : Com<Stub_ID3D12Fence1> {
    CRITICAL_SECTION lock;
    UINT64 value;
    // 队列上的 Signal 轮到了、前面的命令都交给 GPU 了，GPU 还没做完：值迟早会到这里，promised_by 是要等的那一号
    UINT64 promised;
    uint64_t promised_by = 0;
    struct Waiter {
        UINT64 value;
        HANDLE event;
        bool early; // 不用等到值真的到，说好了会到就行（队列上的 Wait）
        Gate *gate; // 不是 NULL：几个围栏一起等的，到了记一笔，不看 event
        void reached() const
        {
            if (gate) gate->reached();
            else SetEvent(event);
        }
    };
    Waiter *waiters = NULL; // 挂了几个不设上限，满了就翻倍
    UINT waiting = 0, room = 0;
    // 共用的（D3D12_FENCE_FLAG_SHARED，或者从句柄开出来的）：底下另有一个 Metal 事件，几头都推它、都等它。
    // 这一头推的同时推它；别的一头推了，watcher 那条线程等到了再记到 value 上
    D3D12_FENCE_FLAGS flags = D3D12_FENCE_FLAG_NONE;
    kmt::Handle shared = 0;
    uint64_t event = 0;
    HANDLE watcher = NULL;
    explicit Fence(UINT64 initial) : value(initial), promised(initial) { InitializeCriticalSection(&lock); }
    ~Fence()
    {
        if (watcher) {
            tell(KGPU_EVENT_STOP, 0);
            WaitForSingleObject(watcher, INFINITE);
            CloseHandle(watcher);
        }
        kgpu_drop(event);
        if (shared) kmt::calls_for(kgpu_adapter_luid()).destroy_sync(&shared);
        for (UINT i = 0; i < waiting; i++)
            if (waiters[i].gate) waiters[i].gate->drop();
        HeapFree(GetProcessHeap(), 0, waiters);
        DeleteCriticalSection(&lock);
    }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12Fence, ID3D12Fence1>(iid); }
    KGPU_CHILD
    D3D12_FENCE_FLAGS __stdcall GetCreationFlags() override { return flags; }
    void tell(uint32_t what, UINT64 about)
    {
        kgpu_event args = {};
        args.what = what, args.event = event, args.value = about;
        kgpu_call(KGPU_EVENT, &args);
    }
    void reach(UINT64 reached) // 别的一头推到了
    {
        EnterCriticalSection(&lock);
        if (value < reached) value = reached;
        if (promised < value) promised = value, promised_by = 0;
        wake();
        LeaveCriticalSection(&lock);
    }
    static DWORD WINAPI watch(void *raw)
    {
        Fence *fence = (Fence *)raw; // 析构时先叫停、等它走
        kgpu_event wait = {};
        wait.what = KGPU_EVENT_WAIT, wait.event = fence->event, wait.value = fence->value;
        for (;;) {
            const UINT64 before = wait.value;
            if (kgpu_call(KGPU_EVENT, &wait) < 0 || wait.value <= before) return 0;
            fence->reach(wait.value);
        }
    }
    // 底下换成共用的事件：`object` 是别人建好的那一个，0 是新建
    bool on_event(uint64_t &object)
    {
        kgpu_event args = {};
        args.what = KGPU_EVENT_NEW, args.object = object, args.value = value;
        if (kgpu_call(KGPU_EVENT, &args) < 0) return false;
        event = args.event, object = args.object;
        value = promised = args.value;
        watcher = CreateThread(NULL, 65536, watch, this, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL);
        return watcher != NULL;
    }
    UINT64 __stdcall GetCompletedValue() override
    {
        EnterCriticalSection(&lock);
        UINT64 now = value;
        LeaveCriticalSection(&lock);
        return now;
    }
    bool hang(UINT64 wanted, HANDLE event, bool early = false, Gate *gate = NULL) // 调用方拿着锁
    {
        if (waiting == room) { // 等任一个的，别的围栏先到了，这里挂着的就没用了：先清掉，不然每帧这么等一次会越挂越多
            UINT kept = 0;
            for (UINT i = 0; i < waiting; i++) {
                if (waiters[i].gate && InterlockedCompareExchange(&waiters[i].gate->left, 0, 0) <= 0) waiters[i].gate->drop();
                else waiters[kept++] = waiters[i];
            }
            waiting = kept;
        }
        if (waiting == room) {
            UINT bigger = room ? room * 2 : 16;
            void *moved = waiters ? HeapReAlloc(GetProcessHeap(), 0, waiters, bigger * sizeof *waiters) : HeapAlloc(GetProcessHeap(), 0, bigger * sizeof *waiters);
            if (!moved) return false;
            waiters = (Waiter *)moved;
            room = bigger;
        }
        waiters[waiting++] = { wanted, event, early, gate };
        return true;
    }
    bool join(UINT64 wanted, Gate *gate) // 几个围栏一起等的一处；挂不上答假
    {
        EnterCriticalSection(&lock);
        bool now = value >= wanted, hung = now || hang(wanted, NULL, false, gate);
        LeaveCriticalSection(&lock);
        if (now) gate->reached();
        return hung;
    }
    // 文档：值到了就把事件设上；事件给 NULL 是等到那个值才回来（别的线程推围栏，或者交出去的命令推）
    HRESULT __stdcall SetEventOnCompletion(UINT64 wanted, HANDLE event) override
    {
        EnterCriticalSection(&lock);
        if (value >= wanted) {
            LeaveCriticalSection(&lock);
            if (event) SetEvent(event);
            return S_OK;
        }
        kgpu_fence_note(event ? "挂" : "等", NULL, this, wanted);
        HANDLE mine = event ? NULL : CreateEventW(NULL, TRUE, FALSE, NULL);
        bool hung = (event || mine) && hang(wanted, event ? event : mine);
        LeaveCriticalSection(&lock);
        if (!hung) {
            if (mine) CloseHandle(mine);
            return E_OUTOFMEMORY;
        }
        if (mine) {
            WaitForSingleObject(mine, INFINITE);
            CloseHandle(mine);
        }
        return S_OK;
    }
    HRESULT __stdcall Signal(UINT64 reached) override
    {
        kgpu_fence_note("到", NULL, this, reached);
        EnterCriticalSection(&lock);
        value = reached;
        if (promised < reached) promised = reached, promised_by = 0;
        wake();
        LeaveCriticalSection(&lock);
        if (event) tell(KGPU_EVENT_SIGNAL, reached);
        return S_OK;
    }
    void wake() // 拿着锁调：该叫醒的叫醒
    {
        UINT kept = 0;
        for (UINT i = 0; i < waiting; i++) {
            if (waiters[i].value <= (waiters[i].early ? promised : value)) waiters[i].reached();
            else waiters[kept++] = waiters[i];
        }
        waiting = kept;
    }
    // 队列上的 Signal 轮到了：前面的都交给 GPU 了，最后一号是 ticket
    void promise(UINT64 coming, uint64_t ticket)
    {
        EnterCriticalSection(&lock);
        promised = coming;
        promised_by = ticket;
        wake();
        LeaveCriticalSection(&lock);
    }
    // 队列上的 Wait 用：值到了，或者说好了会到，答真，ticket 是还要 GPU 做完的那一号（0 是已经到了）；都不是就挂上 event
    bool coming(UINT64 wanted, uint64_t &ticket, HANDLE event)
    {
        EnterCriticalSection(&lock);
        bool yes = value >= wanted || promised >= wanted;
        ticket = value >= wanted ? 0 : yes ? promised_by : 0;
        if (!yes && event) hang(wanted, event, true);
        LeaveCriticalSection(&lock);
        return yes;
    }
};

// 说好了、还没推的围栏，所有队列一份账，按说好的先后排。每条队列各有等 GPU 的线程，哪条先等到就把那一号以前的全推掉、照账上的先后推：
// 各推各的，后说好的可能先推，前一个再推就把值盖回去（v5-70：order_queues 连跑 8 遍有 3 遍停在 23、到不了 24），
// 也可能第二个围栏到了、它等过的第一个还没到（真 Windows 上不会：GPU 是按先后推的）
struct Due {
    Fence *fence;
    UINT64 value;
    uint64_t ticket;
    Due *next;
};
static struct DueList {
    CRITICAL_SECTION lock;
    Due *head = NULL, **tail = &head;
    DueList() { InitializeCriticalSection(&lock); }
    bool promise(Fence *fence, UINT64 value, uint64_t ticket)
    {
        Due *due = (Due *)HeapAlloc(GetProcessHeap(), 0, sizeof *due);
        if (!due) return false;
        fence->AddRef();
        *due = { fence, value, ticket, NULL };
        EnterCriticalSection(&lock);
        *tail = due;
        tail = &due->next;
        fence->promise(value, ticket);
        LeaveCriticalSection(&lock);
        return true;
    }
    void done(uint64_t ticket) // GPU 做完了这一号和它以前的
    {
        Due *gone = NULL;
        EnterCriticalSection(&lock);
        for (Due **at = &head; *at;) {
            Due *due = *at;
            if (due->ticket > ticket && !device_hung) {
                at = &due->next;
                continue;
            }
            if (!(*at = due->next)) tail = at;
            due->fence->Signal(device_hung ? UINT64_MAX : due->value);
            due->next = gone;
            gone = due;
        }
        LeaveCriticalSection(&lock);
        while (gone) {
            Due *next = gone->next;
            gone->fence->Release();
            HeapFree(GetProcessHeap(), 0, gone);
            gone = next;
        }
    }
} due_list;

struct CommandAllocator final : Com<Stub_ID3D12CommandAllocator> {
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12CommandAllocator>(iid); }
    KGPU_CHILD
    HRESULT __stdcall Reset() override { return S_OK; }
};

struct CommandList final : Com<Stub_ID3D12GraphicsCommandList7> {
    D3D12_COMMAND_LIST_TYPE type;
    uint8_t *stream = NULL;
    size_t used = 0, room = 0;
    bool open = true, broken = false;
    D3D12_PRIMITIVE_TOPOLOGY topology = D3D_PRIMITIVE_TOPOLOGY_UNDEFINED;
    explicit CommandList(D3D12_COMMAND_LIST_TYPE kind) : type(kind) {}
    ~CommandList() { HeapFree(GetProcessHeap(), 0, stream); }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12CommandList, ID3D12GraphicsCommandList, ID3D12GraphicsCommandList1, ID3D12GraphicsCommandList2,
                      ID3D12GraphicsCommandList3, ID3D12GraphicsCommandList4, ID3D12GraphicsCommandList5, ID3D12GraphicsCommandList6, ID3D12GraphicsCommandList7>(iid); }
    KGPU_CHILD
    D3D12_COMMAND_LIST_TYPE __stdcall GetType() override { return type; }

    // 往命令串后面接一条；内存不够就把这张列表记成坏的，Close 时答出来
    template <class Op> Op *push(uint32_t op, size_t extra = 0)
    {
        size_t bytes = (sizeof(Op) + extra + 7) & ~(size_t)7;
        while (used + bytes > room) {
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
        memset(made, 0, bytes);
        made->head.op = op;
        made->head.bytes = (uint32_t)bytes;
        used += bytes;
        return made;
    }
    HRESULT __stdcall Close() override
    {
        if (!open) return E_FAIL;
        open = false;
        return broken ? E_OUTOFMEMORY : S_OK;
    }
    HRESULT __stdcall Reset(ID3D12CommandAllocator *, ID3D12PipelineState *initial) override
    {
        if (open) return E_FAIL;
        open = true;
        broken = false;
        used = 0;
        ending_count = 0;
        topology = D3D_PRIMITIVE_TOPOLOGY_UNDEFINED; // 文档：Reset 后状态都回到建列表时的样子
        if (initial) SetPipelineState(initial);
        return S_OK;
    }
    // 画图的状态：照记下来，交的时候 Mac 那一半按次序设到 Metal 上
    // 根签名和根参数：图形、计算各一套（compute 为 1 是计算的）
    void set_root(ID3D12RootSignature *root, uint32_t compute)
    {
        if (auto *op = push<kgpu_op_set_root>(KGPU_OP_SET_ROOT)) {
            op->root = root ? static_cast<RootSignature *>(root)->object : 0;
            op->compute = compute;
        }
    }
    void root_constants(uint32_t compute, UINT parameter, UINT count, const void *values, UINT offset)
    {
        if (auto *op = push<kgpu_op_root_constants>(KGPU_OP_ROOT_CONSTANTS, 4 * (size_t)count)) {
            op->compute = compute;
            op->parameter = parameter;
            op->offset = offset;
            op->count = count;
            memcpy(op + 1, values, 4 * (size_t)count);
        }
    }
    void root_value(uint32_t kind, uint32_t compute, UINT parameter, uint64_t value)
    {
        if (auto *op = push<kgpu_op_root_value>(kind)) {
            op->compute = compute;
            op->parameter = parameter;
            op->value = value;
        }
    }
    void __stdcall SetGraphicsRootSignature(ID3D12RootSignature *root) override { set_root(root, 0); }
    void __stdcall SetComputeRootSignature(ID3D12RootSignature *root) override { set_root(root, 1); }
    // 描述符堆：表给的就是格子的地址，用不着记哪个堆；着色器从堆里按下标取资源时才要（记下两块内存）
    void __stdcall SetDescriptorHeaps(UINT count, ID3D12DescriptorHeap *const *heaps) override
    {
        kgpu_op_descriptor_heaps set = {};
        for (UINT i = 0; heaps && i < count; i++) {
            DescriptorHeap *heap = static_cast<DescriptorHeap *>(heaps[i]);
            if (!heap) continue;
            if (heap->desc.Type == D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) set.resources = heap->memory;
            else if (heap->desc.Type == D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER) set.samplers = heap->memory;
        }
        if (auto *op = push<kgpu_op_descriptor_heaps>(KGPU_OP_DESCRIPTOR_HEAPS)) op->resources = set.resources, op->samplers = set.samplers;
    }
    void __stdcall SetGraphicsRoot32BitConstant(UINT parameter, UINT value, UINT offset) override { root_constants(0, parameter, 1, &value, offset); }
    void __stdcall SetComputeRoot32BitConstant(UINT parameter, UINT value, UINT offset) override { root_constants(1, parameter, 1, &value, offset); }
    void __stdcall SetGraphicsRoot32BitConstants(UINT parameter, UINT count, const void *values, UINT offset) override
    {
        root_constants(0, parameter, count, values, offset);
    }
    void __stdcall SetComputeRoot32BitConstants(UINT parameter, UINT count, const void *values, UINT offset) override
    {
        root_constants(1, parameter, count, values, offset);
    }
    void __stdcall SetGraphicsRootDescriptorTable(UINT parameter, D3D12_GPU_DESCRIPTOR_HANDLE table) override
    {
        root_value(KGPU_OP_ROOT_TABLE, 0, parameter, table.ptr);
    }
    void __stdcall SetComputeRootDescriptorTable(UINT parameter, D3D12_GPU_DESCRIPTOR_HANDLE table) override
    {
        root_value(KGPU_OP_ROOT_TABLE, 1, parameter, table.ptr);
    }
    void __stdcall SetGraphicsRootConstantBufferView(UINT parameter, D3D12_GPU_VIRTUAL_ADDRESS at) override { root_value(KGPU_OP_ROOT_VIEW, 0, parameter, at); }
    void __stdcall SetComputeRootConstantBufferView(UINT parameter, D3D12_GPU_VIRTUAL_ADDRESS at) override { root_value(KGPU_OP_ROOT_VIEW, 1, parameter, at); }
    void __stdcall SetGraphicsRootShaderResourceView(UINT parameter, D3D12_GPU_VIRTUAL_ADDRESS at) override { root_value(KGPU_OP_ROOT_VIEW, 0, parameter, at); }
    void __stdcall SetComputeRootShaderResourceView(UINT parameter, D3D12_GPU_VIRTUAL_ADDRESS at) override { root_value(KGPU_OP_ROOT_VIEW, 1, parameter, at); }
    void __stdcall SetGraphicsRootUnorderedAccessView(UINT parameter, D3D12_GPU_VIRTUAL_ADDRESS at) override { root_value(KGPU_OP_ROOT_VIEW, 0, parameter, at); }
    void __stdcall SetComputeRootUnorderedAccessView(UINT parameter, D3D12_GPU_VIRTUAL_ADDRESS at) override { root_value(KGPU_OP_ROOT_VIEW, 1, parameter, at); }
    void __stdcall Dispatch(UINT x, UINT y, UINT z) override
    {
        if (auto *op = push<kgpu_op_dispatch>(KGPU_OP_DISPATCH)) op->x = x, op->y = y, op->z = z;
    }
    void __stdcall CopyBufferRegion(ID3D12Resource *to, UINT64 to_offset, ID3D12Resource *from, UINT64 from_offset, UINT64 bytes) override
    {
        if (auto *op = push<kgpu_op_copy_buffer>(KGPU_OP_COPY_BUFFER)) {
            op->to = static_cast<Resource *>(to)->object;
            op->from = static_cast<Resource *>(from)->object;
            op->to_offset = to_offset;
            op->from_offset = from_offset;
            op->bytes = bytes;
        }
    }
    void __stdcall SetPipelineState(ID3D12PipelineState *state) override
    {
        if (auto *op = push<kgpu_op_set_pipeline>(KGPU_OP_SET_PIPELINE)) op->pipeline = state ? static_cast<PipelineState *>(state)->object : 0;
    }
    void __stdcall IASetPrimitiveTopology(D3D12_PRIMITIVE_TOPOLOGY kind) override { topology = kind; }
    void __stdcall IASetVertexBuffers(UINT start, UINT count, const D3D12_VERTEX_BUFFER_VIEW *views) override
    {
        for (UINT i = 0; i < count; i++) {
            if (start + i >= KGPU_INPUT_SLOTS) {
                static bool said;
                kgpu_not_done(said, "IASetVertexBuffers 第 32 槽以后");
                return;
            }
            if (auto *op = push<kgpu_op_vertex_buffer>(KGPU_OP_VERTEX_BUFFER)) {
                op->slot = start + i;
                if (views) { // 文档：views 给 NULL 是把这几槽解开
                    op->address = views[i].BufferLocation;
                    op->stride = views[i].StrideInBytes;
                    op->size = views[i].SizeInBytes;
                }
            }
        }
    }
    // 一次全换：没给的（给 0 个也一样）那几个视口、裁剪框就没了，画到它们的什么也不画（探针 views_*_shrunk、views_*_zero）
    void __stdcall RSSetViewports(UINT count, const D3D12_VIEWPORT *viewports) override
    {
        static_assert(sizeof(kgpu_viewport) == sizeof(D3D12_VIEWPORT), "两边一样摆");
        if (count > KGPU_MAX_VIEWPORTS || (count && !viewports)) return;
        if (auto *op = push<kgpu_op_viewport>(KGPU_OP_VIEWPORT, count * sizeof(kgpu_viewport))) {
            op->count = count;
            if (count) memcpy(op + 1, viewports, count * sizeof(kgpu_viewport));
        }
    }
    void __stdcall RSSetScissorRects(UINT count, const D3D12_RECT *rects) override
    {
        static_assert(sizeof(kgpu_scissor) == sizeof(D3D12_RECT), "两边一样摆");
        if (count > KGPU_MAX_VIEWPORTS || (count && !rects)) return;
        if (auto *op = push<kgpu_op_scissor>(KGPU_OP_SCISSOR, count * sizeof(kgpu_scissor))) {
            op->count = count;
            if (count) memcpy(op + 1, rects, count * sizeof(kgpu_scissor));
        }
    }
    // 文档「ID3D12GraphicsCommandList::ClearState」：回到刚建出来的样子，再设上给的管线
    void __stdcall ClearState(ID3D12PipelineState *initial) override
    {
        SetPipelineState(initial);
        set_root(NULL, 0), set_root(NULL, 1);
        RSSetViewports(0, NULL), RSSetScissorRects(0, NULL);
        OMSetRenderTargets(0, NULL, FALSE, NULL);
        IASetVertexBuffers(0, KGPU_INPUT_SLOTS, NULL), IASetIndexBuffer(NULL);
        OMSetBlendFactor(NULL), OMSetStencilRef(0);
        SetPredication(NULL, 0, D3D12_PREDICATION_OP_EQUAL_ZERO);
        topology = D3D_PRIMITIVE_TOPOLOGY_UNDEFINED;
    }
    // 渲染目标视图在调用的这一刻读出来。single 为真时 handles[0] 是一串挨着的格子的头一个
    void __stdcall OMSetRenderTargets(UINT count, const D3D12_CPU_DESCRIPTOR_HANDLE *handles, WINBOOL single,
                                      const D3D12_CPU_DESCRIPTOR_HANDLE *depth) override
    {
        if (count > KGPU_MAX_TARGETS) count = KGPU_MAX_TARGETS;
        if (auto *op = push<kgpu_op_set_targets>(KGPU_OP_SET_TARGETS)) {
            op->count = count;
            if (depth) {
                const Slot *slot = (const Slot *)depth->ptr;
                op->depth = slot->object;
                op->depth_mip = slot->mip;
                op->depth_layer = slot->layer;
                op->depth_layer_count = slot->size;
            }
            for (UINT i = 0; i < count; i++) {
                const Slot *slot = single ? (const Slot *)handles[0].ptr + i : (const Slot *)handles[i].ptr;
                op->textures[i] = slot->object;
                op->mips[i] = slot->mip;
                op->layers[i] = slot->layer;
                op->layer_counts[i] = slot->size;
            }
        }
    }
    // 查询（文档「BeginQuery」「EndQuery」「ResolveQueryData」）：遮挡、二值遮挡、管线统计要开始和结束，时间戳只有结束
    void query(ID3D12QueryHeap *heap, D3D12_QUERY_TYPE type, UINT index, bool begin)
    {
        if (!heap) return;
        if (type == D3D12_QUERY_TYPE_SO_STATISTICS_STREAM0 || type == D3D12_QUERY_TYPE_SO_STATISTICS_STREAM1 ||
            type == D3D12_QUERY_TYPE_SO_STATISTICS_STREAM2 || type == D3D12_QUERY_TYPE_SO_STATISTICS_STREAM3 ||
            type == D3D12_QUERY_TYPE_VIDEO_DECODE_STATISTICS) {
            static bool said;
            kgpu_not_done(said, "这种查询（流输出、视频解码统计）");
            return;
        }
        if (auto *op = push<kgpu_op_query>(KGPU_OP_QUERY)) {
            op->heap = static_cast<QueryHeap *>(heap)->object;
            op->begin = begin;
            op->index = index;
        }
    }
    void __stdcall BeginQuery(ID3D12QueryHeap *heap, D3D12_QUERY_TYPE type, UINT index) override { query(heap, type, index, true); }
    void __stdcall EndQuery(ID3D12QueryHeap *heap, D3D12_QUERY_TYPE type, UINT index) override { query(heap, type, index, false); }
    void __stdcall ResolveQueryData(ID3D12QueryHeap *heap, D3D12_QUERY_TYPE type, UINT first, UINT count, ID3D12Resource *to, UINT64 offset) override
    {
        if (!heap || !to) return;
        if (auto *op = push<kgpu_op_resolve_query>(KGPU_OP_RESOLVE_QUERY)) {
            op->heap = static_cast<QueryHeap *>(heap)->object;
            op->buffer = static_cast<Resource *>(to)->object;
            op->offset = offset;
            op->first = first;
            op->count = count;
            op->binary = type == D3D12_QUERY_TYPE_BINARY_OCCLUSION;
        }
    }
    void __stdcall IASetIndexBuffer(const D3D12_INDEX_BUFFER_VIEW *view) override
    {
        if (auto *op = push<kgpu_op_index_buffer>(KGPU_OP_INDEX_BUFFER)) {
            if (!view) return;
            op->address = view->BufferLocation;
            op->size = view->SizeInBytes;
            op->index_bytes = view->Format == DXGI_FORMAT_R16_UINT ? 2 : view->Format == DXGI_FORMAT_R32_UINT ? 4 : 0;
        }
    }
    void __stdcall DrawIndexedInstanced(UINT indices, UINT instances, UINT first_index, INT base_vertex, UINT first_instance) override
    {
        if (auto *op = push<kgpu_op_draw_indexed>(KGPU_OP_DRAW_INDEXED)) {
            op->index_count = indices;
            op->instance_count = instances;
            op->start_index = first_index;
            op->base_vertex = base_vertex;
            op->start_instance = first_instance;
            op->topology = topology;
        }
    }
    void __stdcall ExecuteIndirect(ID3D12CommandSignature *signature, UINT max_count, ID3D12Resource *arguments, UINT64 arguments_offset,
                                   ID3D12Resource *count, UINT64 count_offset) override
    {
        if (!signature || !arguments) return;
        CommandSignature *sig = static_cast<CommandSignature *>(signature);
        if (auto *op = push<kgpu_op_indirect>(KGPU_OP_INDIRECT, sig->extra_count * sizeof(kgpu_indirect_extra))) {
            const auto uploaded = [](ID3D12Resource *one) { return static_cast<Resource *>(one)->heap_properties.Type == D3D12_HEAP_TYPE_UPLOAD; };
            op->cpu_wrote = uploaded(arguments) && (!count || uploaded(count));
            op->extra = sig->extra_count;
            memcpy(op + 1, sig->extra, sig->extra_count * sizeof(kgpu_indirect_extra));
            op->kind = sig->kind;
            op->stride = sig->stride;
            op->max_count = max_count;
            op->topology = topology;
            op->arguments = static_cast<Resource *>(arguments)->object;
            op->arguments_offset = arguments_offset;
            op->count = count ? static_cast<Resource *>(count)->object : 0;
            op->count_offset = count_offset;
        }
    }
    void __stdcall DrawInstanced(UINT vertices, UINT instances, UINT first_vertex, UINT first_instance) override
    {
        if (auto *op = push<kgpu_op_draw>(KGPU_OP_DRAW)) {
            op->vertex_count = vertices;
            op->instance_count = instances;
            op->start_vertex = first_vertex;
            op->start_instance = first_instance;
            op->topology = topology;
        }
    }
    // 渲染目标视图的内容在调用的这一刻就读出来（文档：CPU 描述符在记录命令时取用）
    static void put_rects(int32_t *out, UINT count, const D3D12_RECT *rects)
    {
        for (UINT i = 0; i < count; i++) out[i * 4] = rects[i].left, out[i * 4 + 1] = rects[i].top, out[i * 4 + 2] = rects[i].right, out[i * 4 + 3] = rects[i].bottom;
    }
    void __stdcall ClearRenderTargetView(D3D12_CPU_DESCRIPTOR_HANDLE view, const FLOAT colour[4], UINT rect_count, const D3D12_RECT *rects) override
    {
        const Slot *slot = (const Slot *)view.ptr;
        if (!rects) rect_count = 0;
        if (auto *op = push<kgpu_op_clear_color>(KGPU_OP_CLEAR_COLOR, rect_count * 16)) {
            op->rect_count = rect_count;
            put_rects((int32_t *)(op + 1), rect_count, rects);
            op->texture = slot->object;
            op->mip = slot->mip;
            op->layer = slot->layer;
            op->layers = slot->size;
            memcpy(op->rgba, colour, sizeof op->rgba);
        }
    }
    void __stdcall ClearDepthStencilView(D3D12_CPU_DESCRIPTOR_HANDLE view, D3D12_CLEAR_FLAGS flags, FLOAT depth, UINT8 stencil, UINT rect_count,
                                         const D3D12_RECT *rects) override
    {
        const Slot *slot = (const Slot *)view.ptr;
        if (!rects) rect_count = 0;
        if (auto *op = push<kgpu_op_clear_depth>(KGPU_OP_CLEAR_DEPTH, rect_count * 16)) {
            op->rect_count = rect_count;
            put_rects((int32_t *)(op + 1), rect_count, rects);
            op->texture = slot->object;
            op->mip = slot->mip;
            op->layer = slot->layer;
            op->layers = slot->size;
            op->flags = (uint32_t)flags;
            op->depth = depth;
            op->stencil = stencil;
        }
    }
    // 清可读写视图：视图的内容在调用的这一刻读出来（给的两个句柄指的是同一个视图，读 CPU 那一个）
    void clear_view(D3D12_CPU_DESCRIPTOR_HANDLE view, ID3D12Resource *resource, const void *values, bool is_float, UINT rect_count, const D3D12_RECT *rects)
    {
        const Slot *slot = (const Slot *)view.ptr;
        if (!resource || !slot || !values) return;
        const bool counted = slot->kind == KGPU_DESCRIPTOR_COUNTED_BUFFER;
        if (slot->kind != KGPU_DESCRIPTOR_RW_BUFFER && slot->kind != KGPU_DESCRIPTOR_RW_TEXTURE && !counted) return;
        Resource *target = static_cast<Resource *>(resource);
        if (!rects) rect_count = 0;
        auto *op = push<kgpu_op_clear_view>(KGPU_OP_CLEAR_VIEW, rect_count * 16);
        if (!op) return;
        memcpy(op->values, values, sizeof op->values);
        op->is_float = is_float;
        op->format = slot->format;
        op->rect_count = rect_count;
        put_rects((int32_t *)(op + 1), rect_count, rects);
        if (slot->kind == KGPU_DESCRIPTOR_RW_BUFFER || counted) { // 计数器不跟着清
            op->is_buffer = 1;
            op->object = target->object;
            op->offset = counted ? slot->gpu - target->gpu_address : slot->offset;
            op->bytes = slot->size ? slot->size : target->desc.Width > op->offset ? target->desc.Width - op->offset : 0;
        } else {
            op->object = slot->object;
            op->first_slice = slot->size & 0xffff;
            op->slices = slot->size >> 16;
        }
    }
    void __stdcall ClearUnorderedAccessViewUint(D3D12_GPU_DESCRIPTOR_HANDLE, D3D12_CPU_DESCRIPTOR_HANDLE view, ID3D12Resource *resource, const UINT values[4], UINT rect_count,
                                                const D3D12_RECT *rects) override
    {
        clear_view(view, resource, values, false, rect_count, rects);
    }
    void __stdcall ClearUnorderedAccessViewFloat(D3D12_GPU_DESCRIPTOR_HANDLE, D3D12_CPU_DESCRIPTOR_HANDLE view, ID3D12Resource *resource, const FLOAT values[4], UINT rect_count,
                                                 const D3D12_RECT *rects) override
    {
        clear_view(view, resource, values, true, rect_count, rects);
    }
    // 文档「ID3D12GraphicsCommandList::DiscardResource」：告诉驱动这块内容不用留了，留不留都对。我们留着
    void __stdcall DiscardResource(ID3D12Resource *, const D3D12_DISCARD_REGION *) override {}
    void __stdcall OMSetStencilRef(UINT value) override
    {
        if (auto *op = push<kgpu_op_stencil_ref>(KGPU_OP_STENCIL_REF)) op->value = value;
    }
    // 文档：给 NULL 用 {1, 1, 1, 1}
    void __stdcall OMSetBlendFactor(const FLOAT factor[4]) override
    {
        const FLOAT ones[4] = { 1.0f, 1.0f, 1.0f, 1.0f };
        if (auto *op = push<kgpu_op_blend_factor>(KGPU_OP_BLEND_FACTOR)) memcpy(op->rgba, factor ? factor : ones, sizeof op->rgba);
    }
    // 给调试工具看的记号，没有工具在看就什么也不做
    void __stdcall SetMarker(UINT, const void *, UINT) override {}
    void __stdcall BeginEvent(UINT, const void *, UINT) override {}
    void __stdcall EndEvent() override {}
    // Metal 自己管资源在什么状态，用不着转换；只记有几道，一个计算编码器里的先后照它排（gpu.mm 的 compute_order）
    void __stdcall ResourceBarrier(UINT count, const D3D12_RESOURCE_BARRIER *barriers) override
    {
        if (!used) return; // 列表开头的不记：绑着的资源跨列表由 Metal 排先后（从描述符堆里取的还没排，BACKLOG B125）；也不让没活的列表变成有活的
        kgpu_op_barrier all = {};
        for (UINT i = 0; i < count; i++) {
            if (barriers[i].Flags & D3D12_RESOURCE_BARRIER_FLAG_BEGIN_ONLY) continue; // 分两半的，后一半才算数
            if (barriers[i].Type == D3D12_RESOURCE_BARRIER_TYPE_UAV) all.writes++;
            else if (barriers[i].Type == D3D12_RESOURCE_BARRIER_TYPE_ALIASING) all.aliases++;
            else {
                all.transitions++;
                // 刚画过、清过的要拿去读了：记着没做的清屏得先做掉
                if (barriers[i].Transition.StateBefore & (D3D12_RESOURCE_STATE_RENDER_TARGET | D3D12_RESOURCE_STATE_DEPTH_WRITE)) all.drawn++;
                // 缓冲回到 COMMON 以后能不放屏障就当间接参数读（文档「Common state promotion」），也算
                UINT to = (UINT)barriers[i].Transition.StateAfter;
                const Resource *what = (const Resource *)barriers[i].Transition.pResource;
                if ((to & D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT) || (to == D3D12_RESOURCE_STATE_COMMON && (!what || what->desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER)))
                    all.arguments++;
            }
        }
        if (!all.transitions && !all.writes && !all.aliases) return;
        if (auto *op = push<kgpu_op_barrier>(KGPU_OP_BARRIER)) op->transitions = all.transitions, op->writes = all.writes, op->aliases = all.aliases, op->arguments = all.arguments, op->drawn = all.drawn;
    }
    // 拷纹理（文档「CopyTextureRegion」）：缓冲到纹理、纹理到缓冲、纹理到纹理。盒子给的是源那边的一块，(x, y, z) 是目标那边的起点；
    // 缓冲那边照摆法（PLACED_FOOTPRINT）算：块压缩的坐标按块折成字节
    // 子资源号拆成第几级、第几层；答是哪一面（enum kgpu_plane，没有两面的是 0）
    static UINT split(const Resource *texture, UINT subresource, UINT &mip, UINT &layer)
    {
        const UINT mips = texture->desc.MipLevels ? texture->desc.MipLevels : 1, layers = texture->desc.DepthOrArraySize ? texture->desc.DepthOrArraySize : 1;
        mip = subresource % mips;
        layer = texture->desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D ? 0 : subresource / mips;
        if (!two_faces(texture->desc.Format)) return KGPU_PLANE_ALL;
        const bool stencil = layer >= layers;
        if (stencil) layer -= layers;
        return stencil ? KGPU_PLANE_STENCIL : KGPU_PLANE_DEPTH;
    }
    void __stdcall CopyTextureRegion(const D3D12_TEXTURE_COPY_LOCATION *to, UINT x, UINT y, UINT z, const D3D12_TEXTURE_COPY_LOCATION *from,
                                     const D3D12_BOX *box) override
    {
        Resource *source = static_cast<Resource *>(from->pResource), *target = static_cast<Resource *>(to->pResource);
        bool from_buffer = from->Type == D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, to_buffer = to->Type == D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        if (from_buffer && to_buffer) return; // 文档：两边至少有一边是纹理
        if (!from_buffer && !to_buffer) {
            if (box && (box->right <= box->left || box->bottom <= box->top || box->back <= box->front)) return; // 空盒子什么都不拷
            if (auto *op = push<kgpu_op_copy_texture>(KGPU_OP_COPY_TEXTURE)) {
                op->to = target->object;
                op->from = source->object;
                op->to_plane = split(target, to->SubresourceIndex, op->to_mip, op->to_layer);
                op->from_plane = split(source, from->SubresourceIndex, op->from_mip, op->from_layer);
                // 24 位的深度和普通贴图互拷：那边看到的是 24 位整数，我们存的是 32 位小数（探针 planar_d24_plain）
                auto deep = [](const Resource *texture, uint32_t &plane) { if (plane == KGPU_PLANE_DEPTH && texture->desc.Format >= 44 && texture->desc.Format <= 47) plane = KGPU_PLANE_DEPTH24; };
                if (op->from_plane == KGPU_PLANE_ALL) deep(target, op->to_plane);
                if (op->to_plane == KGPU_PLANE_ALL) deep(source, op->from_plane);
                op->to_x = x, op->to_y = y, op->to_z = z;
                if (box) {
                    op->from_x = box->left, op->from_y = box->top, op->from_z = box->front;
                    op->width = box->right - box->left, op->height = box->bottom - box->top, op->depth = box->back - box->front;
                }
            }
            return;
        }
        Resource *texture = to_buffer ? source : target, *buffer = to_buffer ? target : source;
        const D3D12_PLACED_SUBRESOURCE_FOOTPRINT &placed = to_buffer ? to->PlacedFootprint : from->PlacedFootprint;
        FormatInfo info;
        if (!format_info(placed.Footprint.Format, info)) {
            static bool said;
            kgpu_not_done(said, "CopyTextureRegion 这种格式");
            return;
        }
        // 纹理那边的一块和缓冲那边从哪起
        UINT tx, ty, tz, width, height, depth, bx = 0, by = 0, bz = 0;
        if (to_buffer) {
            tx = box ? box->left : 0, ty = box ? box->top : 0, tz = box ? box->front : 0;
            width = box ? box->right - box->left : placed.Footprint.Width;
            height = box ? box->bottom - box->top : placed.Footprint.Height;
            depth = box ? box->back - box->front : placed.Footprint.Depth;
            bx = x, by = y, bz = z;
        } else {
            tx = x, ty = y, tz = z;
            bx = box ? box->left : 0, by = box ? box->top : 0, bz = box ? box->front : 0;
            width = box ? box->right - box->left : placed.Footprint.Width;
            height = box ? box->bottom - box->top : placed.Footprint.Height;
            depth = box ? box->back - box->front : placed.Footprint.Depth;
        }
        if (!width || !height || !depth) return;
        UINT rows = (placed.Footprint.Height + info.block - 1) / info.block;
        if (auto *op = push<kgpu_op_copy_texture_to_buffer>(to_buffer ? KGPU_OP_COPY_TEXTURE_TO_BUFFER : KGPU_OP_COPY_BUFFER_TO_TEXTURE)) {
            op->texture = texture->object;
            op->buffer = buffer->object;
            op->row_pitch = placed.Footprint.RowPitch;
            op->image_bytes = (UINT64)placed.Footprint.RowPitch * rows;
            op->buffer_offset = placed.Offset + bz * op->image_bytes + (UINT64)(by / info.block) * op->row_pitch + (UINT64)(bx / info.block) * info.bytes;
            op->plane = split(texture, to_buffer ? from->SubresourceIndex : to->SubresourceIndex, op->mip, op->layer);
            if (op->plane == KGPU_PLANE_DEPTH && texture->desc.Format >= 44 && texture->desc.Format <= 47) op->plane = KGPU_PLANE_DEPTH24; // 探针 planar_d24
            op->x = tx, op->y = ty, op->z = tz;
            op->width = width, op->height = height, op->depth = depth;
        }
    }
    // 整个资源拷过去（文档「CopyResource」：两边一样大、一样格式）：缓冲整块拷，纹理每个子资源拷一次
    void __stdcall CopyResource(ID3D12Resource *to_interface, ID3D12Resource *from_interface) override
    {
        Resource *to = static_cast<Resource *>(to_interface), *from = static_cast<Resource *>(from_interface);
        if (!to || !from) return;
        if (from->buffer()) {
            if (auto *op = push<kgpu_op_copy_buffer>(KGPU_OP_COPY_BUFFER)) {
                op->to = to->object;
                op->from = from->object;
                op->bytes = from->desc.Width < to->desc.Width ? from->desc.Width : to->desc.Width;
            }
            return;
        }
        UINT mips = from->desc.MipLevels ? from->desc.MipLevels : 1;
        UINT layers = from->desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D ? 1 : from->desc.DepthOrArraySize;
        for (UINT layer = 0; layer < layers; layer++)
            for (UINT mip = 0; mip < mips; mip++)
                if (auto *op = push<kgpu_op_copy_texture>(KGPU_OP_COPY_TEXTURE)) {
                    op->to = to->object;
                    op->from = from->object;
                    op->to_mip = op->from_mip = mip;
                    op->to_layer = op->from_layer = layer;
                }
    }
    // 解析多重采样（文档「ResolveSubresource」「ResolveSubresourceRegion」）。format 是把两边当哪种格式算平均（无类型的才和资源的不一样）
    void resolve(ID3D12Resource *to_interface, UINT to_subresource, UINT x, UINT y, ID3D12Resource *from_interface, UINT from_subresource, const D3D12_RECT *rect, DXGI_FORMAT format,
                 D3D12_RESOLVE_MODE mode)
    {
        Resource *to = static_cast<Resource *>(to_interface), *from = static_cast<Resource *>(from_interface);
        if (!to || !from || (rect && (rect->right <= rect->left || rect->bottom <= rect->top))) return;
        if (mode != D3D12_RESOLVE_MODE_AVERAGE && mode != D3D12_RESOLVE_MODE_MIN && mode != D3D12_RESOLVE_MODE_MAX) {
            static bool said;
            kgpu_not_done(said, "ResolveSubresourceRegion 平均、最小、最大以外的做法（解压、采样反馈）");
            return;
        }
        if (auto *op = push<kgpu_op_resolve>(KGPU_OP_RESOLVE)) {
            op->to = seen_as(to, format);
            op->from = seen_as(from, format);
            op->to_plane = split(to, to_subresource, op->to_mip, op->to_layer);
            UINT mip;
            op->from_plane = split(from, from_subresource, mip, op->from_layer);
            op->to_x = x, op->to_y = y;
            op->mode = (uint32_t)mode;
            if (rect) op->from_x = rect->left, op->from_y = rect->top, op->width = rect->right - rect->left, op->height = rect->bottom - rect->top;
            else if (x || y) op->width = (UINT)from->desc.Width, op->height = from->desc.Height;
        }
    }
    static uint64_t seen_as(Resource *resource, DXGI_FORMAT format)
    {
        if (two_faces(resource->desc.Format)) return resource->object; // 深度带模板的：解析哪一面由子资源号定，换成模板视图反而当不了目标
        if (format == DXGI_FORMAT_UNKNOWN || format == resource->desc.Format || (resource->desc.Flags & D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)) return resource->object; // 深度的不换：Metal 不能把深度当颜色看
        kgpu_texture_view args = {};
        args.texture = resource->object;
        args.dxgi_format = format;
        return kgpu_call(KGPU_TEXTURE_VIEW, &args) < 0 ? resource->object : args.view;
    }
    void __stdcall ResolveSubresource(ID3D12Resource *to, UINT to_subresource, ID3D12Resource *from, UINT from_subresource, DXGI_FORMAT format) override
    {
        resolve(to, to_subresource, 0, 0, from, from_subresource, NULL, format, D3D12_RESOLVE_MODE_AVERAGE);
    }
    void __stdcall ResolveSubresourceRegion(ID3D12Resource *to, UINT to_subresource, UINT x, UINT y, ID3D12Resource *from, UINT from_subresource, D3D12_RECT *rect, DXGI_FORMAT format,
                                            D3D12_RESOLVE_MODE mode) override
    {
        resolve(to, to_subresource, x, y, from, from_subresource, rect, format, mode);
    }
    // 命令包：录好的一小串原样接进来。文档「Creating and recording command lists and bundles」：包继承外面的状态（图元类型、管线除外），
    // 包里设的状态包括图元类型留给外面（探针 bundle_after）。包里的根参数、条件也就照着外面的走
    void __stdcall ExecuteBundle(ID3D12GraphicsCommandList *bundle) override
    {
        CommandList *from = static_cast<CommandList *>(bundle);
        if (!from || from == this || from->open || from->broken || !from->used) return;
        const size_t bytes = from->used;
        while (used + bytes > room) {
            size_t bigger = room ? room * 2 : 4096;
            void *moved = stream ? HeapReAlloc(GetProcessHeap(), 0, stream, bigger) : HeapAlloc(GetProcessHeap(), 0, bigger);
            if (!moved) {
                broken = true;
                return;
            }
            stream = (uint8_t *)moved;
            room = bigger;
        }
        memcpy(stream + used, from->stream, bytes);
        used += bytes;
        if (from->topology != D3D_PRIMITIVE_TOPOLOGY_UNDEFINED) topology = from->topology;
    }
    void __stdcall SetPredication(ID3D12Resource *buffer, UINT64 offset, D3D12_PREDICATION_OP operation) override
    {
        if (auto *op = push<kgpu_op_predication>(KGPU_OP_PREDICATION)) {
            Resource *resource = static_cast<Resource *>(buffer);
            if (!resource) return;
            op->buffer = resource->object;
            op->offset = offset;
            op->skip_when_not_zero = operation == D3D12_PREDICATION_OP_NOT_EQUAL_ZERO;
            op->cpu_wrote = resource->heap_properties.Type == D3D12_HEAP_TYPE_UPLOAD;
        }
    }
    // 渲染过程（文档「Direct3D 12 render passes」）：就是设渲染目标、照开头的做法清、画、照结尾的做法解析。Metal 那边自己会把这些并成一趟
    struct Ending { // 结尾要解析的
        ID3D12Resource *from, *to;
        UINT from_subresource, to_subresource, x, y;
        D3D12_RECT rect;
        DXGI_FORMAT format;
        D3D12_RESOLVE_MODE mode;
    } endings[16];
    UINT ending_count = 0;
    void ending(const D3D12_RENDER_PASS_ENDING_ACCESS &access)
    {
        if (access.Type != D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_RESOLVE) return;
        const D3D12_RENDER_PASS_ENDING_ACCESS_RESOLVE_PARAMETERS &r = access.Resolve;
        for (UINT i = 0; i < r.SubresourceCount && r.pSubresourceParameters; i++) {
            if (ending_count == sizeof endings / sizeof *endings) {
                static bool said;
                kgpu_not_done(said, "BeginRenderPass 结尾解析超过 16 块");
                return;
            }
            const D3D12_RENDER_PASS_ENDING_ACCESS_RESOLVE_SUBRESOURCE_PARAMETERS &p = r.pSubresourceParameters[i];
            endings[ending_count++] = { r.pSrcResource, r.pDstResource, p.SrcSubresource, p.DstSubresource, p.DstX, p.DstY, p.SrcRect, r.Format, r.ResolveMode };
        }
    }
    void __stdcall BeginRenderPass(UINT count, const D3D12_RENDER_PASS_RENDER_TARGET_DESC *targets, const D3D12_RENDER_PASS_DEPTH_STENCIL_DESC *depth, D3D12_RENDER_PASS_FLAGS flags) override
    {
        // 一趟分几张列表录的：中间断开、接着上一趟的，几段的描述写得一样，开头的清只在头一段做，结尾的解析只在最后一段做（探针 pass_resume）
        const bool first = !(flags & D3D12_RENDER_PASS_FLAG_RESUMING_PASS), last = !(flags & D3D12_RENDER_PASS_FLAG_SUSPENDING_PASS);
        // 填「不访问」「留着但只当着色器资源读写」的不绑，后面的往前挤：管线的第 0 个对着头一个绑了的（规格「Surfaces That BeginRenderPass
        // Binds For Raster」，探针 pass_no_access）
        // 深度、模板填「留着当着色器资源读」、又带「只读地绑着」标志的，照样绑（规格「Read Only Depth Stencil」）
        auto bound = [flags](const D3D12_RENDER_PASS_BEGINNING_ACCESS &access, UINT read_only = 0) {
            if (access.Type == 5 && ((UINT)flags & read_only)) return true;
            return access.Type != D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_NO_ACCESS && access.Type != 5 /* PRESERVE_LOCAL_SRV */ && access.Type != 6 /* PRESERVE_LOCAL_UAV */;
        };
        D3D12_CPU_DESCRIPTOR_HANDLE views[KGPU_MAX_TARGETS];
        UINT used = 0;
        ending_count = 0;
        for (UINT i = 0; i < count; i++) {
            if (bound(targets[i].BeginningAccess) && used < KGPU_MAX_TARGETS) views[used++] = targets[i].cpuDescriptor;
            if (first && targets[i].BeginningAccess.Type == D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_CLEAR)
                ClearRenderTargetView(targets[i].cpuDescriptor, targets[i].BeginningAccess.Clear.ClearValue.Color, 0, NULL);
            if (last) ending(targets[i].EndingAccess);
        }
        bool deep = false;
        if (depth) {
            UINT faces = 0;
            const D3D12_CLEAR_VALUE &d = depth->DepthBeginningAccess.Clear.ClearValue, &s = depth->StencilBeginningAccess.Clear.ClearValue;
            if (depth->DepthBeginningAccess.Type == D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_CLEAR) faces |= D3D12_CLEAR_FLAG_DEPTH;
            if (depth->StencilBeginningAccess.Type == D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_CLEAR) faces |= D3D12_CLEAR_FLAG_STENCIL;
            if (first && faces) ClearDepthStencilView(depth->cpuDescriptor, (D3D12_CLEAR_FLAGS)faces, d.DepthStencil.Depth, s.DepthStencil.Stencil, 0, NULL);
            if (last) ending(depth->DepthEndingAccess), ending(depth->StencilEndingAccess);
            deep = bound(depth->DepthBeginningAccess, 0x8 /* BIND_READ_ONLY_DEPTH */) || bound(depth->StencilBeginningAccess, 0x10 /* BIND_READ_ONLY_STENCIL */); // 只有一面填「不访问」的照样绑（规格「NO_ACCESS」）
        }
        OMSetRenderTargets(used, views, FALSE, deep ? &depth->cpuDescriptor : NULL);
    }
    void __stdcall EndRenderPass() override
    {
        for (UINT i = 0; i < ending_count; i++) {
            const Ending &e = endings[i];
            const bool whole = e.rect.right <= e.rect.left || e.rect.bottom <= e.rect.top; // 没给是哪一块：整张
            resolve(e.to, e.to_subresource, e.x, e.y, e.from, e.from_subresource, whole ? NULL : &e.rect, e.format, e.mode);
        }
        ending_count = 0;
    }
};

static LONG told_failed; // 显卡没做成的命令缓冲，说到第几个了

extern "C" HRESULT WINAPI KeainieCreateSwapChain(IUnknown *, IUnknown *, HWND, const DXGI_SWAP_CHAIN_DESC1 *, IDXGISwapChain1 **);

struct CommandQueue final : Com<Stub_ID3D12CommandQueue> {
    // 装着的 dxgi.dll 不是我们那份、是 DXMT 的时候（底座就是这样：D3D11 归它，D3D12 归我们），它建交换链先问拿来的设备认不认这个接口，
    // 认的就交给它建。D3D12 拿来的是命令队列，在这里认，两家的 dxgi 就都用得上
    struct ChainMaker {
        virtual HRESULT __stdcall QueryInterface(REFIID iid, void **out) { return queue->QueryInterface(iid, out); }
        virtual ULONG __stdcall AddRef() { return queue->AddRef(); }
        virtual ULONG __stdcall Release() { return queue->Release(); }
        virtual HRESULT __stdcall CreateSwapChain(IUnknown *factory, HWND window, const DXGI_SWAP_CHAIN_DESC1 *wanted, const DXGI_SWAP_CHAIN_FULLSCREEN_DESC *full, IDXGISwapChain1 **out)
        {
            HRESULT hr = KeainieCreateSwapChain(factory, queue, window, wanted, out);
            if (SUCCEEDED(hr) && window && full && !full->Windowed) (*out)->SetFullscreenState(TRUE, NULL); // 文档：一建好就是全屏的
            return hr;
        }
        CommandQueue *queue;
        explicit ChainMaker(CommandQueue *owner) : queue(owner) {}
    } chain_maker{this};
    HRESULT __stdcall QueryInterface(REFIID iid, void **out) override
    {
        const GUID asks_for_chain = {0x6c030003, 0x460a, 0x4b19, {0x90, 0x9b, 0x38, 0xf9, 0x7d, 0x20, 0x3e, 0x45}};
        if (!out || !IsEqualGUID(iid, asks_for_chain)) return Com::QueryInterface(iid, out);
        AddRef();
        *out = &chain_maker;
        return S_OK;
    }
    D3D12_COMMAND_QUEUE_DESC desc;
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12Pageable, ID3D12CommandQueue>(iid); }
    KGPU_CHILD
    D3D12_COMMAND_QUEUE_DESC *KGPU_HOOKED GetDesc(D3D12_COMMAND_QUEUE_DESC *__ret) override
    {
        *__ret = desc;
        return __ret;
    }
    // 时钟（文档「ID3D12CommandQueue::GetTimestampFrequency」「GetClockCalibration」）：GPU 时间戳就是 Metal 的，纳秒（苹果芯片上
    // GPU 和 CPU 的时间戳同一把尺，v5-38 量过），频率 10 亿；校准时问 Mac 那一半 GPU 现在几点，紧接着读 QueryPerformanceCounter
    void KGPU_HOOKED SetMarker(UINT, const void *, UINT) override {}
    void KGPU_HOOKED BeginEvent(UINT, const void *, UINT) override {}
    void KGPU_HOOKED EndEvent() override {}
    HRESULT KGPU_HOOKED GetTimestampFrequency(UINT64 *frequency) override
    {
        if (!frequency) return E_INVALIDARG;
        *frequency = 1000000000ull;
        return S_OK;
    }
    HRESULT KGPU_HOOKED GetClockCalibration(UINT64 *gpu, UINT64 *cpu) override
    {
        if (!gpu || !cpu) return E_INVALIDARG;
        kgpu_clock clock = {};
        if (kgpu_call(KGPU_CLOCK, &clock) < 0) return E_FAIL;
        LARGE_INTEGER now;
        QueryPerformanceCounter(&now);
        *gpu = clock.gpu;
        *cpu = (UINT64)now.QuadPart;
        return S_OK;
    }
    // 队列按顺序做三种活：交命令、等围栏（文档「ID3D12CommandQueue::Wait」：排在后面的活等围栏到值才做）、推围栏（GPU 做完前面交的再推）。
    // 交命令：长的命令串拷一份，交给队列的线程去翻成 Metal，程序的线程马上回来（v5-70）。真 Windows 上 ExecuteCommandLists 只是把列表
    // 交给驱动；我们要一条一条翻，影之刃零每帧 13～22 毫秒，全压在游戏的渲染线程上。前面没有排着的、命令串又短（几条拷贝、一次
    // Present）就在调用的线程上直接交：换一次线程比它自己还久。KEAINIE_D3D12_SUBMIT_THREAD=0 是一律直接交（比对、查毛病用）。
    // 等不到的围栏连同后面的活排进队列，由队列的线程等。
    // 推围栏只记下「这条队列最后交的是第几号」，交给推围栏的线程等那一号做完再推：谁都不在程序的线程上等 GPU
    // （以前 Signal 在程序的线程上等 GPU 闲，200 次交加推 53 毫秒）
    struct Work {
        enum Kind { EXECUTE, WAIT, SIGNAL } kind;
        Fence *fence;
        UINT64 value;
        uint64_t ticket; // SIGNAL 交给推围栏的线程时：等到哪一号
        uint8_t *stream; // EXECUTE：拷出来的命令串（列表交了以后程序马上就能 Reset 重录）
        size_t bytes;
        bool present; // EXECUTE：是一次 Present
        Work *next;
    };
    struct Line { // 一串活和做它的线程
        Work *head = NULL, *tail = NULL;
        HANDLE thread = NULL, has_work = NULL;
    };
    CRITICAL_SECTION lock;
    Line work_line, signal_line;
    bool busy = false; // 队列的线程正在做一件活
    bool stopping = false;
    uint64_t last_ticket = 0;
    uint64_t after = 0; // 这条队列等过的围栏里最靠后的那一号，后面交的都排在它后面
    // 走到这里 GPU 要做完哪一号：自己最后交的，或者等过的别的队列的（只等不干活、接着就推的，不能推早了；探针 order_queues_relay）
    uint64_t reach() const { return last_ticket > after ? last_ticket : after; }
    HANDLE stop = NULL;
    LONG presents_waiting = 0; // 排着、还没交给 GPU 的 Present
    HANDLE present_gone = NULL;
    CommandQueue()
    {
        InitializeCriticalSection(&lock);
        work_line.has_work = CreateEventW(NULL, FALSE, FALSE, NULL);
        signal_line.has_work = CreateEventW(NULL, FALSE, FALSE, NULL);
        stop = CreateEventW(NULL, TRUE, FALSE, NULL);
        present_gone = CreateEventW(NULL, FALSE, FALSE, NULL);
    }
    ~CommandQueue()
    {
        EnterCriticalSection(&lock);
        stopping = true;
        LeaveCriticalSection(&lock);
        SetEvent(stop);
        Line *lines[2] = { &work_line, &signal_line }; // 先停队列的线程（它可能还往推围栏那串里放），再停推围栏的
        for (Line *line : lines) {
            if (line->thread) {
                SetEvent(line->has_work);
                WaitForSingleObject(line->thread, INFINITE);
                CloseHandle(line->thread);
            }
            while (line->head) { // 线程没起来过，或者停的时候还排着的（等不到的围栏后面的）
                Work *work = line->head;
                line->head = work->next;
                forget(work);
            }
            CloseHandle(line->has_work);
        }
        CloseHandle(stop);
        CloseHandle(present_gone);
        DeleteCriticalSection(&lock);
    }
    static void forget(Work *work)
    {
        if (work->fence) work->fence->Release();
        HeapFree(GetProcessHeap(), 0, work->stream);
        HeapFree(GetProcessHeap(), 0, work);
    }
    void execute(const uint8_t *stream, size_t bytes) // 队列闲着时拿着锁调，或者在队列的线程上调（busy 是真，别人不碰 last_ticket）
    {
        kgpu_execute args = { (uint64_t)(uintptr_t)stream, bytes, 0, 0, 0, {} };
        args.after = reach(); // 自己队列的上一条，和等过的围栏
        kgpu_call(KGPU_EXECUTE, &args);
        if (args.hung) mark_hung();
        if (args.ticket > last_ticket) last_ticket = args.ticket; // 只许往前：只采时间的列表答的是它合用的那一号，可能早过这条队列自己的
        // GPU 没做成的命令缓冲记进调用记录：头 5 个每个记，以后每满 100 个记一次
        LONG before = told_failed;
        if ((LONG)args.failed > before && ((LONG)args.failed <= 5 || (LONG)args.failed / 100 > before / 100) &&
            InterlockedCompareExchange(&told_failed, (LONG)args.failed, before) == before)
            kgpu_trace("GPU 命令没做成 一共 %u 个，最近一次：%s", args.failed, args.why);
        if (args.errors) note_skipped(args.errors, args.error, args.error_why);
    }
    // 命令串里没做的命令（画、算缺管线、资源找不到这些）记进调用记录：每种原因头一回记，以后总数每满 1000 条记一次。
    // 以前只把最后一条的命令号放在 error 里没人看，影之刃零主菜单的背景黑着也看不出是哪一步没画（v5-63）
    static void note_skipped(uint32_t count, uint32_t op, const char *why)
    {
        static SRWLOCK lock; // 全 0 就是 SRWLOCK_INIT
        static char seen[64][160];
        static unsigned kinds;
        static uint64_t total;
        AcquireSRWLockExclusive(&lock);
        uint64_t before = total;
        total += count;
        bool fresh = true;
        for (unsigned i = 0; i < kinds && fresh; i++) fresh = strcmp(seen[i], why) != 0;
        if (fresh && kinds < 64) lstrcpynA(seen[kinds++], why, sizeof seen[0]);
        uint64_t now = total;
        ReleaseSRWLockExclusive(&lock);
        // wvsprintfA 不认 %llu（参数会错位、%s 读到数当地址就崩），条数按 32 位记
        if (fresh) kgpu_trace("命令没做 第 %u 号命令：%s（到现在一共 %u 条）", op, why, (unsigned)now);
        else if (now / 1000 > before / 1000) kgpu_trace("命令没做 到现在一共 %u 条，最近一条第 %u 号命令：%s", (unsigned)now, op, why);
    }
    bool idle() const { return !work_line.head && !busy; } // 拿着锁调
    bool enqueue(Line &line, Work *work)                   // 拿着锁调
    {
        if (!line.thread) {
            line.thread = CreateThread(NULL, 0, &line == &work_line ? run_work : run_signals, this, 0, NULL);
            if (!line.thread) return false;
        }
        work->next = NULL;
        if (line.tail) line.tail->next = work;
        else line.head = work;
        line.tail = work;
        SetEvent(line.has_work);
        return true;
    }
    Work *take(Line &line, bool &stopped) // 拿着锁调
    {
        Work *work = line.head;
        if (work) {
            line.head = work->next;
            if (!line.head) line.tail = NULL;
        }
        stopped = stopping;
        return work;
    }
    static DWORD KGPU_HOOKED run_work(void *raw)
    {
        CommandQueue *queue = (CommandQueue *)raw;
        HANDLE reached = CreateEventW(NULL, FALSE, FALSE, NULL);
        for (;;) {
            bool stopped;
            EnterCriticalSection(&queue->lock);
            Work *work = queue->take(queue->work_line, stopped);
            if (work) queue->busy = true;
            LeaveCriticalSection(&queue->lock);
            if (!work) {
                if (stopped) break;
                WaitForSingleObject(queue->work_line.has_work, INFINITE);
                continue;
            }
            bool keep_going = true;
            if (work->kind == Work::EXECUTE) {
                queue->execute(work->stream, work->bytes); // 不拿锁：翻的时候程序照样能往后面排
                if (work->present) {
                    InterlockedDecrement(&queue->presents_waiting);
                    SetEvent(queue->present_gone);
                }
            } else if (work->kind == Work::WAIT) {
                // 真 Windows 上是 GPU 自己等，程序和驱动接着往下准备。推这个围栏的命令已经交给 GPU 就不等它做完，后面的接着交：所有队列
                // 都交进同一条 Metal 队列，先后照交的次序和 Metal 对资源的跟踪（v5-70：影之刃零画画、补帧两条队列互相等，以前在这里
                // 等 GPU 做完，两帧接不上，每帧空 2～7 毫秒）。还没交的才在这里等，等到它交
                uint64_t ticket;
                while (!work->fence->coming(work->value, ticket, reached)) {
                    HANDLE both[2] = { reached, queue->stop };
                    // 停的时候还没等到：后面的活不做了（文档：程序得先等 GPU 做完才放队列）
                    if (!(keep_going = WaitForMultipleObjects(2, both, FALSE, INFINITE) == WAIT_OBJECT_0)) break;
                }
                if (keep_going && ticket > queue->after) queue->after = ticket;
            }
            EnterCriticalSection(&queue->lock);
            if (work->kind == Work::SIGNAL) { // 轮到它了：记下前面最后交的号码，交给推围栏的线程
                work->ticket = queue->reach();
                due_list.promise(work->fence, work->value, work->ticket);
                if (queue->enqueue(queue->signal_line, work)) work = NULL;
            }
            queue->busy = false;
            LeaveCriticalSection(&queue->lock);
            if (work) forget(work);
            if (!keep_going) break;
        }
        CloseHandle(reached);
        return 0;
    }
    static DWORD KGPU_HOOKED run_signals(void *raw)
    {
        CommandQueue *queue = (CommandQueue *)raw;
        for (;;) {
            bool stopped;
            EnterCriticalSection(&queue->lock);
            Work *work = queue->take(queue->signal_line, stopped);
            LeaveCriticalSection(&queue->lock);
            if (!work) {
                if (stopped) break;
                WaitForSingleObject(queue->signal_line.has_work, INFINITE);
                continue;
            }
            kgpu_wait wait = { work->ticket, 0, 0 };
            if (work->ticket) kgpu_call(KGPU_WAIT_IDLE, &wait);
            if (wait.hung) mark_hung();
            due_list.done(work->ticket);
            forget(work);
        }
        return 0;
    }
    // Present 之前：上一次 Present 还没交给 GPU 就等一等，免得程序跑到前面去，画面越积越晚。真 Windows 最多让程序领先几帧
    // （文档「IDXGIDevice1::SetMaximumFrameLatency」，默认 3）；没到那么多时最多等 100 毫秒（前面可能有程序自己稍后才推的围栏）
    void wait_present(UINT latency)
    {
        for (LONG n; (n = presents_waiting) > 0;)
            if (WaitForSingleObject(present_gone, (UINT)n < latency ? 100 : INFINITE) == WAIT_TIMEOUT) break;
    }
    void submit(const uint8_t *stream, size_t bytes, bool present = false) // 拿着锁调：交一段命令串（列表的，或者交换链 Present 的）
    {
        static const bool threaded = [] {
            char text[8] = "";
            return !GetEnvironmentVariableA("KEAINIE_D3D12_SUBMIT_THREAD", text, sizeof text) || text[0] != '0';
        }();
        if (idle() && (!threaded || bytes < 4096)) { // 前面没有排着的，又短：直接交
            execute(stream, bytes);
            return;
        }
        Work *work = (Work *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof *work);
        uint8_t *copy = work ? (uint8_t *)HeapAlloc(GetProcessHeap(), 0, bytes) : NULL;
        if (!copy) {
            HeapFree(GetProcessHeap(), 0, work);
            kgpu_say("交命令时内存不够，这段命令没交");
            return;
        }
        memcpy(copy, stream, bytes);
        work->kind = Work::EXECUTE;
        work->stream = copy;
        work->bytes = bytes;
        work->present = present;
        if (present) InterlockedIncrement(&presents_waiting);
        if (!enqueue(work_line, work)) {
            if (present) InterlockedDecrement(&presents_waiting);
            forget(work);
        }
    }
    void KGPU_HOOKED ExecuteCommandLists(UINT count, ID3D12CommandList *const *lists) override
    {
        kgpu_fence_note("交", this, NULL, count + desc.Type * 1000);
        EnterCriticalSection(&lock);
        for (UINT i = 0; i < count; i++) {
            CommandList *list = static_cast<CommandList *>(static_cast<ID3D12GraphicsCommandList *>(lists[i]));
            if (list->open || list->broken || !list->used) continue;
            submit(list->stream, list->used);
        }
        LeaveCriticalSection(&lock);
    }
    // 等前面排着的都交出去（改交换链大小之前：后备缓冲要放掉，排着的命令还指着它）。前面有等不到的围栏就不死等
    void drain()
    {
        for (int i = 0; i < 2000; i++) {
            EnterCriticalSection(&lock);
            bool done = idle();
            LeaveCriticalSection(&lock);
            if (done) return;
            Sleep(1);
        }
    }
    HRESULT queue_fence(Work::Kind kind, ID3D12Fence *fence, UINT64 value)
    {
        if (!fence) return E_INVALIDARG;
        Fence *ours = static_cast<Fence *>(fence);
        kgpu_fence_note(kind == Work::SIGNAL ? "队推" : "队等", this, fence, value);
        Work *work = (Work *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof *work);
        if (!work) return E_OUTOFMEMORY;
        work->kind = kind;
        work->fence = ours;
        work->value = value;
        ours->AddRef();
        EnterCriticalSection(&lock);
        HRESULT hr = S_OK;
        uint64_t ticket;
        if (kind == Work::WAIT && idle() && ours->coming(value, ticket, NULL)) {
            if (ticket > after) after = ticket;
            forget(work); // 已经到了，或者推它的已经交了：不用等
        } else if (kind == Work::SIGNAL && idle()) { // 前面没有排着的：直接交给推围栏的线程
            work->ticket = reach();
            due_list.promise(ours, value, work->ticket);
            if (!enqueue(signal_line, work)) hr = E_OUTOFMEMORY;
        } else if (!enqueue(work_line, work)) {
            hr = E_OUTOFMEMORY;
        }
        LeaveCriticalSection(&lock);
        if (hr != S_OK) forget(work);
        return hr;
    }
    HRESULT KGPU_HOOKED Signal(ID3D12Fence *fence, UINT64 value) override { return queue_fence(Work::SIGNAL, fence, value); }
    HRESULT KGPU_HOOKED Wait(ID3D12Fence *fence, UINT64 value) override { return queue_fence(Work::WAIT, fence, value); }
};

// 接口有到第几版，在真 Windows 上跟着运行库走，和显卡会什么没关系（会什么由 CheckFeatureSupport 说）：
// 公开头文件里有的版本都认，新版本里没做的方法照旧是桩（答 E_NOTIMPL、头一次被调到说一行）
struct Device final : Com<Stub_ID3D12Device10> {
    kgpu_device_info info;
    ~Device();
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12Device, ID3D12Device1, ID3D12Device2, ID3D12Device3, ID3D12Device4, ID3D12Device5, ID3D12Device6, ID3D12Device7,
                      ID3D12Device8, ID3D12Device9, ID3D12Device10>(iid); }
    KGPU_OBJECT
    UINT __stdcall GetNodeCount() override { return 1; }
    LUID *__stdcall GetAdapterLuid(LUID *__ret) override
    {
        *__ret = kgpu_adapter_luid();
        return __ret;
    }
    HRESULT __stdcall GetDeviceRemovedReason() override { return device_hung ? DXGI_ERROR_DEVICE_HUNG : S_OK; }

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
    HRESULT __stdcall CreateCommandList(UINT, D3D12_COMMAND_LIST_TYPE type, ID3D12CommandAllocator *allocator, ID3D12PipelineState *initial,
                                        REFIID iid, void **out) override
    {
        if (!allocator || !out) return E_INVALIDARG;
        CommandList *list = new (std::nothrow) CommandList(type);
        if (list && initial) list->SetPipelineState(initial);
        return made(list, iid, out);
    }
    // 文档：bytecode 是序列化的根签名，也可以是带根签名段（RTS0）的着色器。真 Windows 实测不查校验码、不查内容对不对，
    // 只是给的长度比容器自己说的短答 E_INVALIDARG（answers 的 rootsig_check）
    HRESULT __stdcall CreateRootSignature(UINT, const void *bytecode, SIZE_T size, REFIID iid, void **out) override
    {
        if (out) *out = NULL;
        const uint8_t *part;
        uint32_t part_size;
        if (!dxbc::find(bytecode, size, "RTS0", part, part_size) || part_size < 24) return E_INVALIDARG;
        if (!out) return S_FALSE;
        RootSignature *root = new (std::nothrow) RootSignature;
        if (!root) return E_OUTOFMEMORY;
        root->version = dxbc::u32(part);
        root->parameters = dxbc::u32(part + 4);
        root->samplers = dxbc::u32(part + 12);
        root->flags = dxbc::u32(part + 20);
        kgpu_root_create args = { (uint64_t)(uintptr_t)part, part_size, 0 };
        if (kgpu_call(KGPU_ROOT_CREATE, &args) < 0 || !args.root) {
            root->Release();
            return E_INVALIDARG;
        }
        root->object = args.root;
        Digest content;
        content.eat(part, part_size);
        root->content[0] = content.a, root->content[1] = content.b;
        for (uint32_t i = 0, table = dxbc::u32(part + 8); i < root->parameters && i < 64 && table + (i + 1) * 12ull <= part_size; i++) {
            const uint32_t at = dxbc::u32(part + table + i * 12 + 8);
            root->kinds[i] = (uint8_t)dxbc::u32(part + table + i * 12);
            if (root->kinds[i] == D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS && at + 12ull <= part_size) root->constants[i] = (uint8_t)dxbc::u32(part + at + 8);
        }
        return made(root, iid, out);
    }
    // 这条管线是照什么建的。args 里指着的东西算内容，不算地址；数出目标个数以外的格子没人看，已经是 0。
    // 关着的混合、深度、模板里填的什么真 Windows 不比；more 是 Mac 那一半用不着、真 Windows 却要比的几格（探针 library_changed_*）
    static Digest identity_of(kgpu_pipeline_create args, ID3D12RootSignature *root, uint64_t more)
    {
        Digest digest;
        digest.eat(more);
        for (auto &blend : args.blends)
            if (!blend.enable) blend = {};
        if (!args.depth_enable) args.depth_write = args.depth_func = 0;
        if (!args.stencil_enable) args.stencil_read_mask = args.stencil_write_mask = args.front_fail = args.front_depth_fail = args.front_pass = args.front_func = args.back_fail = args.back_depth_fail = args.back_pass = args.back_func = 0;
        const uint64_t code[][2] = { { args.vs, args.vs_bytes }, { args.ps, args.ps_bytes }, { args.gs, args.gs_bytes }, { args.hs, args.hs_bytes }, { args.ds, args.ds_bytes }, { args.cs, args.cs_bytes } };
        for (const uint64_t(&each)[2] : code) digest.eat((const void *)(uintptr_t)each[0], each[0] ? each[1] : 0);
        const kgpu_input_element *elements = (const kgpu_input_element *)(uintptr_t)args.elements;
        for (uint32_t i = 0; i < args.element_count; i++) {
            const char *name = (const char *)(uintptr_t)elements[i].semantic;
            for (; name && *name; name++) digest.eat((uint64_t)(*name >= 'a' && *name <= 'z' ? *name - 32 : *name)); // 语义名不分大小写
            digest.eat((const uint8_t *)&elements[i] + sizeof elements[i].semantic, sizeof elements[i] - sizeof elements[i].semantic);
        }
        const size_t from = offsetof(kgpu_pipeline_create, element_count), to = offsetof(kgpu_pipeline_create, blends) + sizeof args.blends;
        digest.eat((const uint8_t *)&args + from, to - from);
        const uint64_t none[2] = {};
        digest.eat(root ? static_cast<RootSignature *>(root)->content : none, sizeof none);
        return digest;
    }
    HRESULT __stdcall CreateGraphicsPipelineState(const D3D12_GRAPHICS_PIPELINE_STATE_DESC *desc, REFIID iid, void **out) override { return graphics_pipeline(desc, NULL, iid, out); }
    HRESULT graphics_pipeline(const D3D12_GRAPHICS_PIPELINE_STATE_DESC *desc, const Wanted *wanted, REFIID iid, void **out)
    {
        if (out) *out = NULL;
        if (!desc) return E_INVALIDARG;
        // 还没做的就如实答 E_NOTIMPL，不画错的东西
        const char *missing = NULL;
        if (desc->StreamOutput.NumEntries) missing = "CreateGraphicsPipelineState 带流输出";
        for (UINT i = 0; !missing && i < 8; i++) {
            const D3D12_RENDER_TARGET_BLEND_DESC &blend = desc->BlendState.RenderTarget[desc->BlendState.IndependentBlendEnable ? i : 0];
            if (blend.LogicOpEnable) missing = "CreateGraphicsPipelineState 带逻辑运算的混合"; // Metal 没有逻辑运算混合
        }
        if (missing) {
            static bool said[2];
            kgpu_not_done(said[desc->StreamOutput.NumEntries ? 0 : 1], missing);
            // 着色器存下来（KEAINIE_D3D12_DUMP 开着时），好离线看还不会的是哪一类
            const D3D12_SHADER_BYTECODE *stages[] = { &desc->VS, &desc->PS, &desc->GS, &desc->HS, &desc->DS };
            for (const D3D12_SHADER_BYTECODE *stage : stages)
                if (stage->pShaderBytecode) kgpu_dump_shader(stage->pShaderBytecode, stage->BytecodeLength);
            return E_NOTIMPL;
        }
        if (!desc->VS.pShaderBytecode || desc->NumRenderTargets > 8) return E_INVALIDARG;
        // 外壳、域着色器要么都有、要么都没有，有了拓扑种类就得是 PATCH（探针 tess_rule_*）
        if (!desc->HS.pShaderBytecode != !desc->DS.pShaderBytecode || !desc->HS.pShaderBytecode != (desc->PrimitiveTopologyType != D3D12_PRIMITIVE_TOPOLOGY_TYPE_PATCH)) return E_INVALIDARG;
        // 带输入布局的，根签名要写明允许；布局里的着色器用不用都一样（探针 tess_rule_input_*）
        if (desc->InputLayout.NumElements && desc->pRootSignature && !(static_cast<RootSignature *>(desc->pRootSignature)->flags & D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT)) return E_INVALIDARG;
        kgpu_input_element elements[32];
        if (desc->InputLayout.NumElements > 32) {
            static bool said;
            kgpu_not_done(said, "CreateGraphicsPipelineState 输入布局超过 32 项");
            return E_NOTIMPL;
        }
        for (UINT i = 0; i < desc->InputLayout.NumElements; i++) {
            const D3D12_INPUT_ELEMENT_DESC &e = desc->InputLayout.pInputElementDescs[i];
            elements[i] = { (uint64_t)(uintptr_t)e.SemanticName, e.SemanticIndex, (uint32_t)e.Format, e.InputSlot, e.AlignedByteOffset,
                            e.InputSlotClass == D3D12_INPUT_CLASSIFICATION_PER_INSTANCE_DATA, e.InstanceDataStepRate };
        }
        kgpu_dump_wanted(desc->VS.pShaderBytecode, desc->VS.BytecodeLength);
        kgpu_dump_wanted(desc->PS.pShaderBytecode, desc->PS.BytecodeLength);
        for (const D3D12_SHADER_BYTECODE *stage : { &desc->GS, &desc->HS, &desc->DS }) kgpu_dump_wanted(stage->pShaderBytecode, stage->BytecodeLength);
        kgpu_pipeline_create args = {};
        args.vs = (uint64_t)(uintptr_t)desc->VS.pShaderBytecode;
        args.vs_bytes = desc->VS.BytecodeLength;
        args.gs = (uint64_t)(uintptr_t)desc->GS.pShaderBytecode;
        args.gs_bytes = desc->GS.BytecodeLength;
        args.hs = (uint64_t)(uintptr_t)desc->HS.pShaderBytecode, args.hs_bytes = desc->HS.BytecodeLength;
        args.ds = (uint64_t)(uintptr_t)desc->DS.pShaderBytecode, args.ds_bytes = desc->DS.BytecodeLength;
        args.ps = (uint64_t)(uintptr_t)desc->PS.pShaderBytecode;
        args.ps_bytes = desc->PS.BytecodeLength;
        args.elements = (uint64_t)(uintptr_t)elements;
        args.element_count = desc->InputLayout.NumElements;
        args.topology_type = desc->PrimitiveTopologyType;
        args.strip_cut = desc->IBStripCutValue;
        args.target_count = desc->NumRenderTargets;
        for (UINT i = 0; i < desc->NumRenderTargets; i++) {
            args.target_formats[i] = desc->RTVFormats[i];
            const D3D12_RENDER_TARGET_BLEND_DESC &blend = desc->BlendState.RenderTarget[desc->BlendState.IndependentBlendEnable ? i : 0];
            args.write_masks[i] = blend.RenderTargetWriteMask;
            args.blends[i] = { (uint32_t)blend.BlendEnable, (uint32_t)blend.SrcBlend, (uint32_t)blend.DestBlend, (uint32_t)blend.BlendOp,
                               (uint32_t)blend.SrcBlendAlpha, (uint32_t)blend.DestBlendAlpha, (uint32_t)blend.BlendOpAlpha, 0 };
        }
        args.alpha_to_coverage = desc->BlendState.AlphaToCoverageEnable;
        args.sample_count = desc->SampleDesc.Count;
        if (desc->SampleDesc.Count > 1 && desc->SampleDesc.Quality == CENTER_SAMPLES) {
            static bool said;
            kgpu_not_done(said, "多重采样的采样点全放在像素正中（D3D12_CENTER_MULTISAMPLE_PATTERN），照标准位置画");
        }
        args.sample_mask = desc->SampleMask;
        args.forced_samples = desc->RasterizerState.ForcedSampleCount;
        args.cull_mode = desc->RasterizerState.CullMode;
        args.front_counter_clockwise = desc->RasterizerState.FrontCounterClockwise;
        args.wireframe = desc->RasterizerState.FillMode == D3D12_FILL_MODE_WIREFRAME;
        args.depth_clip = desc->RasterizerState.DepthClipEnable;
        const D3D12_DEPTH_STENCIL_DESC &ds = desc->DepthStencilState;
        args.depth_format = desc->DSVFormat;
        args.depth_enable = ds.DepthEnable;
        args.depth_write = ds.DepthWriteMask == D3D12_DEPTH_WRITE_MASK_ALL;
        args.depth_func = ds.DepthFunc;
        args.stencil_enable = ds.StencilEnable;
        args.stencil_read_mask = ds.StencilReadMask;
        args.stencil_write_mask = ds.StencilWriteMask;
        args.front_fail = ds.FrontFace.StencilFailOp;
        args.front_depth_fail = ds.FrontFace.StencilDepthFailOp;
        args.front_pass = ds.FrontFace.StencilPassOp;
        args.front_func = ds.FrontFace.StencilFunc;
        args.back_fail = ds.BackFace.StencilFailOp;
        args.back_depth_fail = ds.BackFace.StencilDepthFailOp;
        args.back_pass = ds.BackFace.StencilPassOp;
        args.back_func = ds.BackFace.StencilFunc;
        args.depth_bias = desc->RasterizerState.DepthBias;
        args.depth_bias_clamp = desc->RasterizerState.DepthBiasClamp;
        args.slope_scaled_depth_bias = desc->RasterizerState.SlopeScaledDepthBias;
        const D3D12_RASTERIZER_DESC &raster = desc->RasterizerState;
        const Digest identity = identity_of(args, desc->pRootSignature, (uint64_t)desc->SampleDesc.Quality << 32 | !!raster.MultisampleEnable | !!raster.AntialiasedLineEnable << 1 |
                                                                            !!desc->BlendState.IndependentBlendEnable << 2 | (uint32_t)raster.ConservativeRaster << 3);
        if (wanted && wanted->identity != identity) return E_INVALIDARG;
        const HRESULT cached = CachedPipeline::fits(desc->CachedPSO, identity);
        if (FAILED(cached)) return cached;
        if (wanted && wanted->live) return out ? wanted->live->QueryInterface(iid, out) : S_FALSE;
        NTSTATUS status = kgpu_call(KGPU_PIPELINE_CREATE, &args);
        if (status < 0 || !args.pipeline) {
            kgpu_say("管线没建成：%s", args.error);
            kgpu_dump_shader(desc->VS.pShaderBytecode, desc->VS.BytecodeLength);
            kgpu_dump_shader(desc->PS.pShaderBytecode, desc->PS.BytecodeLength);
            for (const D3D12_SHADER_BYTECODE *stage : { &desc->GS, &desc->HS, &desc->DS })
                if (stage->pShaderBytecode) kgpu_dump_shader(stage->pShaderBytecode, stage->BytecodeLength);
            return status == (NTSTATUS)0xC00000BB ? E_NOTIMPL : E_INVALIDARG;
        }
        PipelineState *state = new (std::nothrow) PipelineState;
        if (!state) {
            kgpu_drop(args.pipeline);
            return E_OUTOFMEMORY;
        }
        state->object = args.pipeline;
        state->identity = identity;
        state->compute = false;
        if (!out) {
            state->Release();
            return S_FALSE;
        }
        return made(state, iid, out);
    }
    // ---- 管线状态流（文档「ID3D12Device2::CreatePipelineState」「D3D12_PIPELINE_STATE_STREAM_DESC」）----
    // 流是一串子对象：开头 4 字节的类型，后面跟着那个类型的结构（按结构自己的对齐放），整个子对象凑到指针大小。
    // 拆成老的图形或计算管线描述，交给上面现成的建法；没给的子对象用文档写的默认值
    HRESULT __stdcall CreatePipelineState(const D3D12_PIPELINE_STATE_STREAM_DESC *desc, REFIID iid, void **out) override { return stream_pipeline(desc, NULL, iid, out); }
    HRESULT stream_pipeline(const D3D12_PIPELINE_STATE_STREAM_DESC *desc, const Wanted *wanted, REFIID iid, void **out)
    {
        if (out) *out = NULL;
        if (!desc || (desc->SizeInBytes && !desc->pPipelineStateSubobjectStream)) return E_INVALIDARG;
        D3D12_GRAPHICS_PIPELINE_STATE_DESC graphics = {};
        D3D12_COMPUTE_PIPELINE_STATE_DESC compute = {};
        // 默认值（文档里每种子对象的默认）：不混合、写全部颜色；实心、剔背面、深度裁剪开；深度开、写、小于；采样 1 个、掩码全开
        for (D3D12_RENDER_TARGET_BLEND_DESC &rt : graphics.BlendState.RenderTarget) {
            rt.SrcBlend = rt.SrcBlendAlpha = D3D12_BLEND_ONE;
            rt.DestBlend = rt.DestBlendAlpha = D3D12_BLEND_ZERO;
            rt.BlendOp = rt.BlendOpAlpha = D3D12_BLEND_OP_ADD;
            rt.LogicOp = D3D12_LOGIC_OP_NOOP;
            rt.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
        }
        graphics.SampleMask = 0xffffffff;
        graphics.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        graphics.RasterizerState.CullMode = D3D12_CULL_MODE_BACK;
        graphics.RasterizerState.DepthClipEnable = TRUE;
        D3D12_DEPTH_STENCIL_DESC &ds = graphics.DepthStencilState;
        ds.DepthEnable = TRUE;
        ds.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
        ds.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
        ds.StencilReadMask = ds.StencilWriteMask = 0xff;
        ds.FrontFace = ds.BackFace = { D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_KEEP, D3D12_COMPARISON_FUNC_ALWAYS };
        graphics.SampleDesc.Count = 1;

        const BYTE *bytes = (const BYTE *)desc->pPipelineStateSubobjectStream;
        SIZE_T at = 0, size = desc->SizeInBytes;
        UINT seen = 0;
        bool depth_bounds = false, depth_said = false;
        const char *missing = NULL;
        // 真 Windows（探针 stream_rules、stream_rules2）：子对象只要在 SizeInBytes 以内开头就算，后面那个结构照它的大小整个读，
        // 最后一个只给了一半（连类型都只给了一半）也照样建得成
        while (at < size) {
            UINT type;
            memcpy(&type, bytes + at, sizeof type);
            SIZE_T inner_size, inner_align;
            switch (type) {
            case 0: case 19: case 22: inner_size = type == 0 ? sizeof(void *) : type == 19 ? sizeof(D3D12_CACHED_PIPELINE_STATE) : sizeof(D3D12_VIEW_INSTANCING_DESC);
                inner_align = sizeof(void *); break;
            case 1: case 2: case 3: case 4: case 5: case 6: case 24: case 25:
                inner_size = sizeof(D3D12_SHADER_BYTECODE), inner_align = sizeof(void *); break;
            case 7: inner_size = sizeof(D3D12_STREAM_OUTPUT_DESC), inner_align = sizeof(void *); break;
            case 8: inner_size = sizeof(D3D12_BLEND_DESC), inner_align = 4; break;
            case 10: inner_size = sizeof(D3D12_RASTERIZER_DESC), inner_align = 4; break;
            case 11: inner_size = sizeof(D3D12_DEPTH_STENCIL_DESC), inner_align = 4; break;
            case 12: inner_size = sizeof(D3D12_INPUT_LAYOUT_DESC), inner_align = sizeof(void *); break;
            case 15: inner_size = sizeof(D3D12_RT_FORMAT_ARRAY), inner_align = 4; break;
            case 17: inner_size = sizeof(DXGI_SAMPLE_DESC), inner_align = 4; break;
            case 21: inner_size = sizeof(D3D12_DEPTH_STENCIL_DESC1), inner_align = 4; break;
            case 9: case 13: case 14: case 16: case 18: case 20: inner_size = 4, inner_align = 4; break;
            case 26: inner_size = 68, inner_align = 4; break; // D3D12_DEPTH_STENCIL_DESC2：正反面各自的读写掩码
            case 27: inner_size = 44, inner_align = 4; break; // D3D12_RASTERIZER_DESC1：深度偏移是浮点
            case 28: inner_size = 40, inner_align = 4; break; // D3D12_RASTERIZER_DESC2：画线方式代替两个开关
            default: return E_INVALIDARG;
            }
            SIZE_T inner = (at + sizeof(UINT) + inner_align - 1) & ~(inner_align - 1);
            if (seen & (1u << type)) return E_INVALIDARG;
            seen |= 1u << type;
            const BYTE *p = bytes + inner;
            auto take = [&](void *to, SIZE_T bytes_wanted) { memcpy(to, p, bytes_wanted); };
            UINT word;
            memcpy(&word, p, sizeof word);
            switch (type) {
            case 0: take(&graphics.pRootSignature, sizeof(void *)); compute.pRootSignature = graphics.pRootSignature; break;
            case 1: take(&graphics.VS, sizeof graphics.VS); break;
            case 2: take(&graphics.PS, sizeof graphics.PS); break;
            case 3: take(&graphics.DS, sizeof graphics.DS); break;
            case 4: take(&graphics.HS, sizeof graphics.HS); break;
            case 5: take(&graphics.GS, sizeof graphics.GS); break;
            case 6: take(&compute.CS, sizeof compute.CS); break;
            case 7: take(&graphics.StreamOutput, sizeof graphics.StreamOutput); break;
            case 8: take(&graphics.BlendState, sizeof graphics.BlendState); break;
            case 9: graphics.SampleMask = word; break;
            case 10: take(&graphics.RasterizerState, sizeof graphics.RasterizerState); break;
            case 11: take(&ds, sizeof ds), depth_said = true; break;
            case 12: take(&graphics.InputLayout, sizeof graphics.InputLayout); break;
            case 13: graphics.IBStripCutValue = (D3D12_INDEX_BUFFER_STRIP_CUT_VALUE)word; break;
            case 14: graphics.PrimitiveTopologyType = (D3D12_PRIMITIVE_TOPOLOGY_TYPE)word; break;
            case 15: {
                D3D12_RT_FORMAT_ARRAY formats;
                take(&formats, sizeof formats);
                if (formats.NumRenderTargets > 8) return E_INVALIDARG;
                graphics.NumRenderTargets = formats.NumRenderTargets;
                memcpy(graphics.RTVFormats, formats.RTFormats, sizeof graphics.RTVFormats);
                break;
            }
            case 16: graphics.DSVFormat = (DXGI_FORMAT)word; break;
            case 17: take(&graphics.SampleDesc, sizeof graphics.SampleDesc); break;
            case 18: graphics.NodeMask = compute.NodeMask = word; break;
            case 19: take(&graphics.CachedPSO, sizeof graphics.CachedPSO); compute.CachedPSO = graphics.CachedPSO; break;
            case 20: graphics.Flags = compute.Flags = (D3D12_PIPELINE_STATE_FLAGS)word; break;
            case 21: {
                D3D12_DEPTH_STENCIL_DESC1 one;
                take(&one, sizeof one);
                memcpy(&ds, &one, sizeof ds); // 前面和老的一样，最后多一个深度范围测试
                depth_bounds = one.DepthBoundsTestEnable, depth_said = true;
                break;
            }
            case 22: {
                D3D12_VIEW_INSTANCING_DESC views;
                take(&views, sizeof views);
                if (views.ViewInstanceCount > 1) missing = "CreatePipelineState 视图实例化";
                break;
            }
            case 24: case 25: {
                D3D12_SHADER_BYTECODE code;
                take(&code, sizeof code);
                if (code.pShaderBytecode) missing = "CreatePipelineState 网格着色器";
                break;
            }
            case 26: {
                UINT w[17];
                take(w, sizeof w);
                ds.DepthEnable = w[0], ds.DepthWriteMask = (D3D12_DEPTH_WRITE_MASK)w[1], ds.DepthFunc = (D3D12_COMPARISON_FUNC)w[2], ds.StencilEnable = w[3];
                ds.FrontFace = { (D3D12_STENCIL_OP)w[4], (D3D12_STENCIL_OP)w[5], (D3D12_STENCIL_OP)w[6], (D3D12_COMPARISON_FUNC)w[7] };
                ds.BackFace = { (D3D12_STENCIL_OP)w[10], (D3D12_STENCIL_OP)w[11], (D3D12_STENCIL_OP)w[12], (D3D12_COMPARISON_FUNC)w[13] };
                ds.StencilReadMask = (UINT8)w[8], ds.StencilWriteMask = (UINT8)w[9]; // 老的只有一组掩码：拿正面的
                if ((w[8] != w[14] || w[9] != w[15]) && w[3]) missing = "CreatePipelineState 正反面模板掩码不一样";
                depth_bounds = w[16], depth_said = true;
                break;
            }
            case 27: case 28: {
                UINT w[11];
                take(w, inner_size);
                D3D12_RASTERIZER_DESC &rs = graphics.RasterizerState;
                FLOAT bias;
                memcpy(&bias, &w[3], sizeof bias);
                rs.FillMode = (D3D12_FILL_MODE)w[0], rs.CullMode = (D3D12_CULL_MODE)w[1], rs.FrontCounterClockwise = w[2];
                rs.DepthBias = (INT)bias;
                memcpy(&rs.DepthBiasClamp, &w[4], 4);
                memcpy(&rs.SlopeScaledDepthBias, &w[5], 4);
                rs.DepthClipEnable = w[6];
                if (type == 27) rs.MultisampleEnable = w[7], rs.AntialiasedLineEnable = w[8], rs.ForcedSampleCount = w[9], rs.ConservativeRaster = (D3D12_CONSERVATIVE_RASTERIZATION_MODE)w[10];
                else rs.ForcedSampleCount = w[8], rs.ConservativeRaster = (D3D12_CONSERVATIVE_RASTERIZATION_MODE)w[9];
                if (bias != (FLOAT)rs.DepthBias) missing = "CreatePipelineState 带小数的深度偏移";
                break;
            }
            default: break;
            }
            at = (inner + inner_size + sizeof(void *) - 1) & ~(sizeof(void *) - 1);
        }
        if (graphics.NodeMask > 1) return E_INVALIDARG; // 只有一块显卡
        // 真 Windows（探针 stream_rules、stream_rules2）：不认识的标志位、调试标志（只给工具用）都答 E_INVALIDARG。
        // 动态深度偏移、动态条带断开值要设备答支持才能用，我们没报支持
        if (graphics.Flags) return E_INVALIDARG;
        bool is_compute = compute.CS.pShaderBytecode != NULL;
        bool any_graphics = graphics.VS.pShaderBytecode || graphics.PS.pShaderBytecode || graphics.DS.pShaderBytecode || graphics.HS.pShaderBytecode ||
                            graphics.GS.pShaderBytecode;
        if (is_compute && any_graphics) return E_INVALIDARG;
        if (depth_bounds && !missing) missing = "CreatePipelineState 深度范围测试";
        if (missing) {
            static bool said[4];
            kgpu_not_done(said[(missing[20] + missing[22]) & 3], missing);
            return E_NOTIMPL;
        }
        if (is_compute) return compute_pipeline(&compute, wanted, iid, out);
        // 默认值是开着的，可是没有深度格式就当关着；程序自己写了开着的不改（没有像素着色器的时候，这决定光栅化不光栅化：探针 dark_vs_stream）
        if (!depth_said && graphics.DSVFormat == DXGI_FORMAT_UNKNOWN) ds.DepthEnable = ds.StencilEnable = FALSE;
        return graphics_pipeline(&graphics, wanted, iid, out);
    }
    HRESULT __stdcall CreatePipelineLibrary(const void *kept, SIZE_T size, REFIID iid, void **out) override; // 在 PipelineLibrary 后面
    // 文档：几个围栏各等一个值，全到了、或者到了一个，把事件设上；事件给 NULL 是等到了才回来。答什么照真 Windows（探针 fences_*）
    HRESULT __stdcall SetEventOnMultipleFenceCompletion(ID3D12Fence *const *fences, const UINT64 *values, UINT count, D3D12_MULTIPLE_FENCE_WAIT_FLAGS flags, HANDLE event) override
    {
        if (!count || !fences || !values) return E_INVALIDARG;
        for (UINT i = 0; i < count; i++)
            if (!fences[i]) return E_INVALIDARG;
        HANDLE mine = event ? NULL : CreateEventW(NULL, TRUE, FALSE, NULL);
        Gate *gate = (Gate *)HeapAlloc(GetProcessHeap(), 0, sizeof *gate);
        if (!gate || (!event && !mine)) {
            HeapFree(GetProcessHeap(), 0, gate);
            if (mine) CloseHandle(mine);
            return E_OUTOFMEMORY;
        }
        *gate = { (flags & D3D12_MULTIPLE_FENCE_WAIT_FLAG_ANY) ? 1 : (LONG)count, (LONG)count + 1, event ? event : mine };
        UINT joined = 0;
        while (joined < count && static_cast<Fence *>(fences[joined])->join(values[joined], gate)) joined++;
        const bool all = joined == count;
        if (!all) { // 挂到一半没内存了：已经挂上的不许再响
            InterlockedExchange(&gate->left, 0);
            while (joined++ < count) gate->drop();
        }
        gate->drop();
        if (mine) {
            if (all) WaitForSingleObject(mine, INFINITE);
            CloseHandle(mine);
        }
        return all ? S_OK : E_OUTOFMEMORY;
    }
    HRESULT __stdcall CreateFence(UINT64 initial, D3D12_FENCE_FLAGS flags, REFIID iid, void **out) override
    {
        if (!out) return E_INVALIDARG;
        Fence *fence = new (std::nothrow) Fence(initial);
        if (fence && (flags & (D3D12_FENCE_FLAG_SHARED | D3D12_FENCE_FLAG_SHARED_CROSS_ADAPTER))) share(fence);
        if (fence) fence->flags = flags;
        return made(fence, iid, out);
    }

    // ---- 几个设备、几个进程共用（shared.h）。规矩照真 Windows Server 2022、2025：tools/nt-answers/twenty/share12.cpp ----
    static const kmt::Calls &kernel() { return kmt::calls_for(kgpu_adapter_luid()); }
    void share(Fence *fence) // 记不成的照样能用，只是要不到句柄
    {
        const kmt::Calls &calls = kernel();
        kmt::CreateSync sync = {};
        sync.device = calls.owner, sync.info.type = 3, sync.info.flags = 1 | 2; // D3DDDI_FENCE；Shared、NtSecuritySharing
        uint64_t object = 0;
        const LONG status = calls.owner ? calls.create_sync(&sync) : -1;
        kmt::Message keep = { 0, kmt::KEEP_OBJECT, sync.sync, 0, 0, 0 };
        const bool event = !status && fence->on_event(object);
        keep.value = object;
        if (event && kmt::say(calls, keep)) fence->shared = sync.sync;
        else {
            kgpu_trace("围栏共用不了：内核答 %08lx，事件%s建成", status, event ? "" : "没");
            if (!status) calls.destroy_sync(&sync.sync);
        }
    }
    // 建一张共用的贴图；记不成的当平常的建
    bool share(Resource *resource, const kgpu_texture_create &like)
    {
        const kmt::Calls &calls = kernel();
        if (!calls.owner) return false;
        kgpu_texture_shared args = {};
        args.texture = like;
        if (kgpu_call(KGPU_TEXTURE_SHARED, &args) < 0) return false;
        const D3D12_RESOURCE_DESC &desc = resource->desc;
        kmt::About about = {};
        LARGE_INTEGER now;
        QueryPerformanceCounter(&now);
        about.id = ((UINT64)GetCurrentProcessId() << 40 ^ (UINT64)now.QuadPart << 7 ^ args.object << 20) & ~(UINT64)0x7f;
        about.id |= (UINT64)(desc.Flags & 0x3f) << 1;
        // 十一那边只开得出能当渲染目标、只有一级的二维贴图
        about.dimension = desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D && (desc.Flags & D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET) && like.mips == 1 ? 3 : kmt::ONLY_HERE | desc.Dimension;
        const UINT words[12] = { (UINT)desc.Width, desc.Height, like.mips, desc.DepthOrArraySize, (UINT)desc.Format, desc.SampleDesc.Count, desc.SampleDesc.Quality, 0,
                                 D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE, 0, D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE, 0 };
        memcpy(about.desc, words, sizeof words);
        const kmt::Standard standard = { 1, 0, 0 }; // D3DKMT_STANDARDALLOCATIONTYPE_EXISTINGHEAP
        kmt::Allocation allocation = {};
        UINT memory[12] = {};
        allocation.memory = memory;
        kmt::Create create = {};
        create.device = calls.owner, create.data = &about, create.data_size = sizeof about, create.standard = &standard;
        create.count = 1, create.allocations = &allocation;
        create.flags = 1 | 2 | 1 << 5 | 1 << 6 | 1 << 16; // CreateResource、CreateShared、ExistingSysMem、NtSecuritySharing、StandardAllocation
        bool kept = !calls.create(&create);
        if (kept) {
            kmt::Message keep = { 0, args.surface ? (UINT)kmt::KEEP_SURFACE : (UINT)kmt::KEEP_OBJECT, create.resource, 0, args.surface ? args.surface : args.object, 0 };
            kept = kmt::say(calls, keep);
            if (!kept) {
                const kmt::Destroy gone = { calls.owner, create.resource, NULL, 0 };
                calls.destroy(&gone);
            }
        }
        if (!kept) {
            kgpu_drop(args.texture.texture);
            return false;
        }
        resource->object = args.texture.texture;
        resource->shared = create.resource;
        return true;
    }
    // 内核那一头开出来的做成资源。做不成的关掉
    HRESULT adopt(const kmt::About &about, kmt::Handle handle, REFIID iid, void **out)
    {
        const kmt::Calls &calls = kernel();
        Resource *resource = new (std::nothrow) Resource;
        if (!resource) return E_OUTOFMEMORY;
        resource->shared = handle; // 从这里起归它关
        const UINT *d = about.desc, kind = about.dimension & ~kmt::ONLY_HERE; // 两边的维数是同一套数
        const bool ours = !(about.id & 1);
        D3D12_RESOURCE_DESC &desc = resource->desc;
        desc = {};
        desc.Dimension = (D3D12_RESOURCE_DIMENSION)kind;
        desc.Alignment = D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT;
        desc.Width = d[0];
        desc.SampleDesc.Count = 1;
        UINT bind;
        if (kind == D3D12_RESOURCE_DIMENSION_TEXTURE2D || ours) { // 这里建的一律照二维的格子记
            desc.Height = d[kmt::HEIGHT], desc.DepthOrArraySize = (UINT16)d[kmt::LAYERS], desc.MipLevels = (UINT16)d[kmt::LEVELS], desc.Format = (DXGI_FORMAT)d[kmt::FORMAT];
            desc.SampleDesc = { d[kmt::SAMPLES], d[kmt::QUALITY] }, bind = d[kmt::BIND];
        } else if (kind == D3D12_RESOURCE_DIMENSION_TEXTURE1D) { // D3D11_TEXTURE1D_DESC：宽、级、层、格式、用法、绑
            desc.Height = 1, desc.MipLevels = (UINT16)d[1], desc.DepthOrArraySize = (UINT16)d[2], desc.Format = (DXGI_FORMAT)d[3], bind = d[5];
        } else if (kind == D3D12_RESOURCE_DIMENSION_TEXTURE3D) { // D3D11_TEXTURE3D_DESC1：宽、高、深、级、格式、用法、绑
            desc.Height = d[1], desc.DepthOrArraySize = (UINT16)d[2], desc.MipLevels = (UINT16)d[3], desc.Format = (DXGI_FORMAT)d[4], bind = d[6];
        } else {
            resource->Release();
            return E_INVALIDARG;
        }
        if (ours) desc.Flags = (D3D12_RESOURCE_FLAGS)(about.id >> 1 & 0x3f);
        else {
            // 十一建的都当几头能同时用
            UINT flags = D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS;
            if (bind & D3D11_BIND_RENDER_TARGET) flags |= D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
            if (bind & D3D11_BIND_UNORDERED_ACCESS) flags |= D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
            if (bind & D3D11_BIND_DEPTH_STENCIL) flags |= D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
            desc.Flags = (D3D12_RESOURCE_FLAGS)flags;
        }
        resource->heap_properties = { D3D12_HEAP_TYPE_DEFAULT, D3D12_CPU_PAGE_PROPERTY_UNKNOWN, D3D12_MEMORY_POOL_UNKNOWN, 0, 0 };
        resource->heap_flags = D3D12_HEAP_FLAG_SHARED | (ours ? heap_holds(desc) : D3D12_HEAP_FLAG_NONE);
        kmt::Message find = { 0, kmt::FIND, handle, 0, 0, 0 };
        kgpu_texture_shared args = {};
        args.texture = texture_args(&desc);
        HRESULT hr = E_INVALIDARG;
        if (kmt::say(calls, find) && (find.kind == kmt::SURFACE || find.kind == kmt::OBJECT)) {
            if (find.kind == kmt::SURFACE) args.surface = (uint32_t)find.value;
            else args.object = find.value;
            if (kgpu_call(KGPU_TEXTURE_SHARED, &args) >= 0) {
                resource->object = args.texture.texture;
                hr = resource->QueryInterface(iid, out);
            }
        }
        resource->Release();
        return hr;
    }
    HRESULT __stdcall CreateSharedHandle(ID3D12DeviceChild *object, const SECURITY_ATTRIBUTES *security, DWORD access, const WCHAR *name, HANDLE *handle) override
    {
        if (!object || !handle || access != GENERIC_ALL) return E_INVALIDARG; // 文档：权限眼下只有 GENERIC_ALL
        ID3D12Resource2 *resource = NULL;
        ID3D12Fence1 *fence = NULL;
        kmt::Handle shared = 0;
        if (SUCCEEDED(object->QueryInterface(IID_PPV_ARGS(&resource)))) shared = static_cast<Resource *>(resource)->shared, resource->Release();
        else if (SUCCEEDED(object->QueryInterface(IID_PPV_ARGS(&fence)))) shared = static_cast<Fence *>(fence)->shared, fence->Release();
        if (!shared) return E_INVALIDARG;
        kmt::Named named(security, name);
        HANDLE made = NULL;
        switch ((UINT)kernel().share(1, &shared, &named.attributes, access, &made)) {
        case 0: *handle = made; return S_OK;
        case 0xC0000035: // STATUS_OBJECT_NAME_COLLISION、STATUS_OBJECT_TYPE_MISMATCH
        case 0xC0000024: return DXGI_ERROR_NAME_ALREADY_EXISTS;
        case 0xC0000022: return E_ACCESSDENIED;
        default: return E_INVALIDARG;
        }
    }
    HRESULT __stdcall OpenSharedHandle(HANDLE handle, REFIID iid, void **out) override
    {
        const HRESULT bad = HRESULT_FROM_WIN32(ERROR_INVALID_HANDLE);
        if (!out) return E_INVALIDARG;
        *out = NULL;
        const kmt::Calls &calls = kernel();
        if (!handle || !calls.owner) return bad;
        kmt::About about = {};
        kmt::Opened opened = {};
        if ((UINT_PTR)handle & 0xc0000000) { // IDXGIResource::GetSharedHandle 给的老句柄
            kmt::OpenGlobal open = {};
            open.device = calls.owner, open.global = (kmt::Handle)(UINT_PTR)handle, open.count = 1, open.allocations = &opened;
            open.data = &about, open.data_size = sizeof about;
            return calls.open_global(&open) ? bad : adopt(about, open.resource, iid, out);
        }
        char none;
        kmt::OpenHandle open = {};
        open.device = calls.owner, open.handle = handle, open.count = 1, open.allocations = &opened;
        open.data = &about, open.data_size = sizeof about, open.total = &none;
        const LONG status = calls.open(&open);
        if (!status) {
            if (open.sync) calls.destroy_sync(&open.sync);
            if (open.mutex) calls.destroy_mutex(&open.mutex);
            return adopt(about, open.resource, iid, out);
        }
        kmt::OpenSync sync = {};
        sync.handle = handle, sync.device = calls.owner;
        if (calls.open_sync(&sync)) {
            kgpu_trace("开共享句柄 %p：当资源答 %08lx，也不是围栏", handle, status);
            return bad;
        }
        kmt::Message find = { 0, kmt::FIND, sync.sync, 0, 0, 0 };
        Fence *fence = new (std::nothrow) Fence(0);
        if (!fence) {
            calls.destroy_sync(&sync.sync);
            return E_OUTOFMEMORY;
        }
        fence->shared = sync.sync;
        fence->flags = D3D12_FENCE_FLAG_SHARED;
        // 事件只在一个进程里共用得了：Metal 没有公开的办法把它交给不是自己用 XPC 连着的进程
        const bool found = kmt::say(calls, find) && find.kind == kmt::OBJECT && fence->on_event(find.value);
        const HRESULT hr = found ? fence->QueryInterface(iid, out) : E_INVALIDARG;
        fence->Release();
        return hr;
    }
    HRESULT __stdcall OpenSharedHandleByName(const WCHAR *name, DWORD access, HANDLE *handle) override
    {
        if (!handle) return E_INVALIDARG;
        *handle = NULL;
        if (!name || !access) return E_INVALIDARG;
        const kmt::Calls &calls = kernel();
        kmt::Named named(NULL, name);
        kmt::FindName find = { access, &named.attributes, NULL };
        if (!calls.owner || (calls.find(&find) && calls.find_sync(&find))) return HRESULT_FROM_WIN32(ERROR_INVALID_HANDLE);
        *handle = find.handle;
        return S_OK;
    }
    HRESULT __stdcall CreateDescriptorHeap(const D3D12_DESCRIPTOR_HEAP_DESC *desc, REFIID iid, void **out) override
    {
        if (!desc || !out) return E_INVALIDARG;
        DescriptorHeap *heap = new (std::nothrow) DescriptorHeap;
        if (heap) {
            heap->desc = *desc;
            SIZE_T bytes = sizeof(Slot) * (desc->NumDescriptors ? desc->NumDescriptors : 1);
            if ((desc->Flags & D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE) &&
                (desc->Type == D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV || desc->Type == D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER)) {
                bytes = (bytes + 0xffff) & ~(SIZE_T)0xffff;
                heap->slots = (Slot *)VirtualAlloc(NULL, bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE); // 清过 0
                heap->whole = heap->slots != NULL;
                kgpu_heap_memory args = { (uint64_t)(uintptr_t)heap->slots, bytes, 0 };
                if (heap->slots && kgpu_call(KGPU_HEAP_MEMORY, &args) >= 0) heap->memory = args.buffer;
            } else {
                heap->slots = (Slot *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, bytes);
            }
            if (!heap->slots) {
                heap->Release();
                heap = NULL;
            }
        }
        return made(heap, iid, out);
    }
    UINT __stdcall GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE) override { return sizeof(Slot); }
    // 描述符那一格开头给 GPU 读的部分（无绑定）：纹理、采样器、类型缓冲问 Mac 那一半要句柄
    static void describe(Slot *slot)
    {
        kgpu_describe args = { (uint64_t)(uintptr_t)slot };
        kgpu_call(KGPU_DESCRIBE, &args);
    }
    // 缓冲的视图：结构缓冲、原始缓冲那一格放 GPU 地址；类型缓冲（有格式、不是原始的）放视图的句柄
    static void describe_buffer(Slot *slot, Resource *source, bool typed)
    {
        if (typed) describe(slot);
        else slot->gpu = source->gpu_address + slot->offset;
    }
    // 视图的格式和资源不一样（无类型的资源按视图的格式看，文档「Format casting」）：问 Mac 那一半要换格式的视图，格子里记视图
    static uint64_t view_object(Resource *resource, DXGI_FORMAT format)
    {
        if (resource->buffer() || format == DXGI_FORMAT_UNKNOWN || format == resource->desc.Format) return resource->object;
        kgpu_texture_view args = {};
        args.texture = resource->object;
        args.dxgi_format = format;
        if (kgpu_call(KGPU_TEXTURE_VIEW, &args) < 0) {
            static bool said;
            kgpu_not_done(said, "视图换成这种格式");
            return resource->object;
        }
        return args.view;
    }
    static uint32_t srv_shape(D3D12_SRV_DIMENSION d)
    {
        switch (d) {
        case D3D12_SRV_DIMENSION_TEXTURE1D: return KGPU_SHAPE_1D;
        case D3D12_SRV_DIMENSION_TEXTURE1DARRAY: return KGPU_SHAPE_1D_ARRAY;
        case D3D12_SRV_DIMENSION_TEXTURE2DARRAY: return KGPU_SHAPE_2D_ARRAY;
        case D3D12_SRV_DIMENSION_TEXTURE2DMS: return KGPU_SHAPE_2D_MS;
        case D3D12_SRV_DIMENSION_TEXTURE2DMSARRAY: return KGPU_SHAPE_2D_MS_ARRAY;
        case D3D12_SRV_DIMENSION_TEXTURE3D: return KGPU_SHAPE_3D;
        case D3D12_SRV_DIMENSION_TEXTURECUBE: return KGPU_SHAPE_CUBE;
        case D3D12_SRV_DIMENSION_TEXTURECUBEARRAY: return KGPU_SHAPE_CUBE_ARRAY;
        default: return KGPU_SHAPE_2D;
        }
    }
    static uint32_t uav_shape(D3D12_UAV_DIMENSION d)
    {
        switch (d) {
        case D3D12_UAV_DIMENSION_TEXTURE1D: return KGPU_SHAPE_1D;
        case D3D12_UAV_DIMENSION_TEXTURE1DARRAY: return KGPU_SHAPE_1D_ARRAY;
        case D3D12_UAV_DIMENSION_TEXTURE2DARRAY: return KGPU_SHAPE_2D_ARRAY;
        case D3D12_UAV_DIMENSION_TEXTURE3D: return KGPU_SHAPE_3D;
        default: return KGPU_SHAPE_2D;
        }
    }
    // 空的视图：kind、格式照给的填，object 0；Mac 那一半换成全 0 的替身（纹理按形状，类型缓冲按格式，别的缓冲给一块 0），
    // 替身的句柄写回 object，普通绑定那条路也读到 0。纹理的形状借 size 带过去，类型缓冲借 shift 说一声
    static void null_view(Slot *slot, bool buffer, DXGI_FORMAT format, uint32_t shape, bool typed, bool writable)
    {
        slot->kind = buffer ? (writable ? KGPU_DESCRIPTOR_RW_BUFFER : KGPU_DESCRIPTOR_BUFFER) : (writable ? KGPU_DESCRIPTOR_RW_TEXTURE : KGPU_DESCRIPTOR_TEXTURE);
        slot->format = (uint8_t)format;
        slot->size = buffer ? 0 : shape;
        slot->shift = typed ? 1 : 0;
        describe(slot);
    }
    // 着色器读写的纹理视图：形状照视图的 ViewDimension（文档「D3D12_SHADER_RESOURCE_VIEW_DESC」），只看从 first_mip 起几级、从 first_layer 起几层。
    // 和纹理本身一样的不问 Mac 那一半
    static uint64_t shaped_view(Resource *resource, DXGI_FORMAT format, uint32_t shape, uint32_t first_mip, uint32_t mips, uint32_t first_layer, uint32_t layers,
                                uint32_t mapping = 0)
    {
        if (format == DXGI_FORMAT_UNKNOWN) format = resource->desc.Format;
        if (resource->buffer() || (!mapping && shape == KGPU_SHAPE_SAME && format == resource->desc.Format && !first_mip && (mips == KGPU_ALL || mips == resource->desc.MipLevels) &&
                                   !first_layer && layers == KGPU_ALL))
            return resource->object;
        kgpu_texture_view args = { resource->object, (uint32_t)format, shape, first_mip, mips, first_layer, layers, mapping, 0, 0 };
        if (kgpu_call(KGPU_TEXTURE_VIEW, &args) < 0) {
            static bool said;
            kgpu_not_done(said, "这种纹理视图（形状、范围或格式）");
            return resource->object;
        }
        return args.view;
    }
    // Metal 没有一模一样的三种格式，读的时候换分量补上：B8G8R8X8 存成 BGRA8，第四个分量写死 1；B4G4R4A4 存成 ABGR4，四个分量差一位。
    // mapping 是程序要的换法（0 是不换），答补上以后的（探针 use_load_88、use_load_115 和 _reversed）
    static uint32_t view_channels(DXGI_FORMAT format, uint32_t mapping)
    {
        const bool opaque = format == DXGI_FORMAT_B8G8R8X8_UNORM || format == DXGI_FORMAT_B8G8R8X8_UNORM_SRGB, turned = format == DXGI_FORMAT_B4G4R4A4_UNORM;
        if (!opaque && !turned) return mapping;
        uint32_t made = D3D12_SHADER_COMPONENT_MAPPING_ALWAYS_SET_BIT_AVOIDING_ZEROMEM_MISTAKES;
        for (uint32_t i = 0; i < 4; i++) {
            uint32_t from = mapping ? (uint32_t)D3D12_DECODE_SHADER_4_COMPONENT_MAPPING(i, mapping) : i;
            if (turned && from < 4) from = (from + 1) % 4;
            else if (opaque && from == 3) from = D3D12_SHADER_COMPONENT_MAPPING_FORCE_VALUE_1;
            made |= from << (D3D12_SHADER_COMPONENT_MAPPING_SHIFT * i);
        }
        return made;
    }
    static uint64_t read_view(Resource *source, const D3D12_SHADER_RESOURCE_VIEW_DESC *desc, DXGI_FORMAT format)
    {
        if (!desc) {
            const uint32_t channels = view_channels(format, 0);
            return channels ? shaped_view(source, format, KGPU_SHAPE_SAME, 0, KGPU_ALL, 0, KGPU_ALL, channels) : view_object(source, format);
        }
        // 读的时候换分量（文档「D3D12_SHADER_COMPONENT_MAPPING」）：每个分量 3 位，说从哪个分量来、还是写死 0、1
        const uint32_t swap = view_channels(format, desc->Shader4ComponentMapping == D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING ? 0 : desc->Shader4ComponentMapping);
        auto all = [](UINT n) { return n == (UINT)-1 ? KGPU_ALL : n; };
        switch (desc->ViewDimension) {
        case D3D12_SRV_DIMENSION_TEXTURE1D: return shaped_view(source, format, KGPU_SHAPE_1D, desc->Texture1D.MostDetailedMip, all(desc->Texture1D.MipLevels), 0, 1, swap);
        case D3D12_SRV_DIMENSION_TEXTURE1DARRAY:
            return shaped_view(source, format, KGPU_SHAPE_1D_ARRAY, desc->Texture1DArray.MostDetailedMip, all(desc->Texture1DArray.MipLevels), desc->Texture1DArray.FirstArraySlice,
                               desc->Texture1DArray.ArraySize, swap);
        case D3D12_SRV_DIMENSION_TEXTURE2D: return shaped_view(source, format, KGPU_SHAPE_2D, desc->Texture2D.MostDetailedMip, all(desc->Texture2D.MipLevels), 0, 1, swap);
        case D3D12_SRV_DIMENSION_TEXTURE2DARRAY:
            return shaped_view(source, format, KGPU_SHAPE_2D_ARRAY, desc->Texture2DArray.MostDetailedMip, all(desc->Texture2DArray.MipLevels), desc->Texture2DArray.FirstArraySlice,
                               desc->Texture2DArray.ArraySize, swap);
        case D3D12_SRV_DIMENSION_TEXTURE2DMS: return shaped_view(source, format, KGPU_SHAPE_2D_MS, 0, KGPU_ALL, 0, 1, swap);
        case D3D12_SRV_DIMENSION_TEXTURE2DMSARRAY:
            return shaped_view(source, format, KGPU_SHAPE_2D_MS_ARRAY, 0, KGPU_ALL, desc->Texture2DMSArray.FirstArraySlice, desc->Texture2DMSArray.ArraySize, swap);
        case D3D12_SRV_DIMENSION_TEXTURE3D: return shaped_view(source, format, KGPU_SHAPE_3D, desc->Texture3D.MostDetailedMip, all(desc->Texture3D.MipLevels), 0, KGPU_ALL, swap);
        case D3D12_SRV_DIMENSION_TEXTURECUBE: return shaped_view(source, format, KGPU_SHAPE_CUBE, desc->TextureCube.MostDetailedMip, all(desc->TextureCube.MipLevels), 0, 6, swap);
        case D3D12_SRV_DIMENSION_TEXTURECUBEARRAY:
            return shaped_view(source, format, KGPU_SHAPE_CUBE_ARRAY, desc->TextureCubeArray.MostDetailedMip, all(desc->TextureCubeArray.MipLevels),
                               desc->TextureCubeArray.First2DArrayFace, desc->TextureCubeArray.NumCubes * 6, swap);
        default: return view_object(source, format);
        }
    }
    static uint64_t write_view(Resource *source, const D3D12_UNORDERED_ACCESS_VIEW_DESC *desc, DXGI_FORMAT format)
    {
        if (!desc) return view_object(source, format);
        switch (desc->ViewDimension) {
        case D3D12_UAV_DIMENSION_TEXTURE1D: return shaped_view(source, format, KGPU_SHAPE_1D, desc->Texture1D.MipSlice, 1, 0, 1);
        case D3D12_UAV_DIMENSION_TEXTURE1DARRAY:
            return shaped_view(source, format, KGPU_SHAPE_1D_ARRAY, desc->Texture1DArray.MipSlice, 1, desc->Texture1DArray.FirstArraySlice, desc->Texture1DArray.ArraySize);
        case D3D12_UAV_DIMENSION_TEXTURE2D: return shaped_view(source, format, KGPU_SHAPE_2D, desc->Texture2D.MipSlice, 1, 0, 1);
        case D3D12_UAV_DIMENSION_TEXTURE2DARRAY:
            return shaped_view(source, format, KGPU_SHAPE_2D_ARRAY, desc->Texture2DArray.MipSlice, 1, desc->Texture2DArray.FirstArraySlice, desc->Texture2DArray.ArraySize);
        case D3D12_UAV_DIMENSION_TEXTURE3D: return shaped_view(source, format, KGPU_SHAPE_3D, desc->Texture3D.MipSlice, 1, 0, KGPU_ALL); // 只看几层深度的（FirstWSlice）还没做
        default: return view_object(source, format);
        }
    }
    void __stdcall CreateRenderTargetView(ID3D12Resource *resource, const D3D12_RENDER_TARGET_VIEW_DESC *desc, D3D12_CPU_DESCRIPTOR_HANDLE to) override
    {
        Slot *slot = (Slot *)to.ptr;
        memset(slot, 0, sizeof *slot);
        if (!resource) return;
        Resource *target = static_cast<Resource *>(resource);
        slot->kind = KGPU_DESCRIPTOR_RENDER_TARGET;
        slot->format = desc && desc->Format ? desc->Format : target->desc.Format;
        if (slot->format == DXGI_FORMAT_B4G4R4A4_UNORM) { // Metal 的摆法差一格，画上去颜色会错
            static bool said;
            kgpu_not_done(said, "拿 B4G4R4A4 当渲染目标");
        }
        slot->object = view_object(target, (DXGI_FORMAT)slot->format);
        // size 记这个视图看几层（三维纹理是几片）：几何着色器出的层号从 layer 数起，过了 size 的画到 layer 那一层（探针 layers_ 四行）。
        // 不给描述是整个资源；个数给 -1 是从头一层到最后
        bool volume = target->desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
        UINT all = target->buffer() ? 1 : target->desc.DepthOrArraySize, first = 0, count = all;
        if (desc && desc->ViewDimension == D3D12_RTV_DIMENSION_TEXTURE1D) slot->mip = desc->Texture1D.MipSlice, count = 1;
        if (desc && desc->ViewDimension == D3D12_RTV_DIMENSION_TEXTURE1DARRAY) {
            slot->mip = desc->Texture1DArray.MipSlice;
            first = desc->Texture1DArray.FirstArraySlice;
            count = desc->Texture1DArray.ArraySize;
        }
        if (desc && desc->ViewDimension == D3D12_RTV_DIMENSION_TEXTURE2D) slot->mip = desc->Texture2D.MipSlice, count = 1;
        if (desc && desc->ViewDimension == D3D12_RTV_DIMENSION_TEXTURE2DMS) count = 1;
        if (desc && desc->ViewDimension == D3D12_RTV_DIMENSION_TEXTURE2DARRAY) {
            slot->mip = desc->Texture2DArray.MipSlice;
            first = desc->Texture2DArray.FirstArraySlice;
            count = desc->Texture2DArray.ArraySize;
        }
        if (desc && desc->ViewDimension == D3D12_RTV_DIMENSION_TEXTURE2DMSARRAY) {
            first = desc->Texture2DMSArray.FirstArraySlice;
            count = desc->Texture2DMSArray.ArraySize;
        }
        if (desc && desc->ViewDimension == D3D12_RTV_DIMENSION_TEXTURE3D) {
            slot->mip = desc->Texture3D.MipSlice;
            first = desc->Texture3D.FirstWSlice;
            count = desc->Texture3D.WSize;
        }
        if (volume) all = all >> slot->mip ? all >> slot->mip : 1;
        if (first >= all) first = all - 1;
        slot->layer = first;
        slot->size = count > all - first ? all - first : count ? count : 1;
    }
    void __stdcall CreateDepthStencilView(ID3D12Resource *resource, const D3D12_DEPTH_STENCIL_VIEW_DESC *desc, D3D12_CPU_DESCRIPTOR_HANDLE to) override
    {
        Slot *slot = (Slot *)to.ptr;
        memset(slot, 0, sizeof *slot);
        if (!resource) return;
        Resource *target = static_cast<Resource *>(resource);
        slot->kind = KGPU_DESCRIPTOR_DEPTH_STENCIL;
        slot->object = target->object;
        slot->format = desc ? desc->Format : target->desc.Format;
        // size 记这个视图看几层，和渲染目标视图一样；offset 记只读深度、只读模板
        UINT all = target->buffer() ? 1 : target->desc.DepthOrArraySize, first = 0, count = all; // 没有三维的深度纹理
        if (desc) {
            slot->offset = (uint32_t)desc->Flags;
            if (desc->ViewDimension == D3D12_DSV_DIMENSION_TEXTURE1D) slot->mip = (uint16_t)desc->Texture1D.MipSlice, count = 1;
            else if (desc->ViewDimension == D3D12_DSV_DIMENSION_TEXTURE1DARRAY) {
                slot->mip = (uint16_t)desc->Texture1DArray.MipSlice;
                first = desc->Texture1DArray.FirstArraySlice;
                count = desc->Texture1DArray.ArraySize;
            } else if (desc->ViewDimension == D3D12_DSV_DIMENSION_TEXTURE2D) slot->mip = (uint16_t)desc->Texture2D.MipSlice, count = 1;
            else if (desc->ViewDimension == D3D12_DSV_DIMENSION_TEXTURE2DMS) count = 1;
            else if (desc->ViewDimension == D3D12_DSV_DIMENSION_TEXTURE2DARRAY) {
                slot->mip = (uint16_t)desc->Texture2DArray.MipSlice;
                first = desc->Texture2DArray.FirstArraySlice;
                count = desc->Texture2DArray.ArraySize;
            } else if (desc->ViewDimension == D3D12_DSV_DIMENSION_TEXTURE2DMSARRAY) {
                first = desc->Texture2DMSArray.FirstArraySlice;
                count = desc->Texture2DMSArray.ArraySize;
            }
        }
        if (first >= all) first = all - 1;
        slot->layer = first;
        slot->size = count > all - first ? all - first : count ? count : 1;
    }
    // 着色器读的视图：纹理记纹理和从哪一级起；缓冲记从第几个字节起（结构缓冲第几项乘一项多大，原始缓冲按 4 字节一格）
    void __stdcall CreateShaderResourceView(ID3D12Resource *resource, const D3D12_SHADER_RESOURCE_VIEW_DESC *desc, D3D12_CPU_DESCRIPTOR_HANDLE to) override
    {
        Slot *slot = (Slot *)to.ptr;
        memset(slot, 0, sizeof *slot);
        if (!resource) { // 文档：给 NULL 是空的视图，着色器读到 0。Mac 那一半照形状和格式给一个全 0 的替身
            if (!desc) return;
            null_view(slot, desc->ViewDimension == D3D12_SRV_DIMENSION_BUFFER, desc->Format, srv_shape(desc->ViewDimension),
                      desc->ViewDimension == D3D12_SRV_DIMENSION_BUFFER && !desc->Buffer.StructureByteStride && !(desc->Buffer.Flags & D3D12_BUFFER_SRV_FLAG_RAW) &&
                          desc->Format != DXGI_FORMAT_UNKNOWN,
                      false);
            return;
        }
        Resource *source = static_cast<Resource *>(resource);
        slot->format = desc && desc->Format ? desc->Format : source->desc.Format;
        slot->object = source->buffer() ? source->object : read_view(source, desc, (DXGI_FORMAT)slot->format);
        if (source->buffer()) {
            slot->kind = KGPU_DESCRIPTOR_BUFFER;
            if (desc && desc->ViewDimension == D3D12_SRV_DIMENSION_BUFFER) {
                UINT stride = desc->Buffer.StructureByteStride ? desc->Buffer.StructureByteStride : bytes_per_pixel(desc->Format) ? bytes_per_pixel(desc->Format) : 4;
                slot->offset = desc->Buffer.FirstElement * stride;
                slot->size = desc->Buffer.NumElements * stride;
            }
            describe_buffer(slot, source, desc && desc->ViewDimension == D3D12_SRV_DIMENSION_BUFFER && !desc->Buffer.StructureByteStride &&
                                              !(desc->Buffer.Flags & D3D12_BUFFER_SRV_FLAG_RAW) && desc->Format != DXGI_FORMAT_UNKNOWN);
            return;
        }
        slot->kind = KGPU_DESCRIPTOR_TEXTURE;
        if (desc && desc->ViewDimension == D3D12_SRV_DIMENSION_TEXTURE2D) slot->mip = (uint16_t)desc->Texture2D.MostDetailedMip;
        describe(slot);
    }
    void __stdcall CreateUnorderedAccessView(ID3D12Resource *resource, ID3D12Resource *counter, const D3D12_UNORDERED_ACCESS_VIEW_DESC *desc,
                                             D3D12_CPU_DESCRIPTOR_HANDLE to) override
    {
        Slot *slot = (Slot *)to.ptr;
        memset(slot, 0, sizeof *slot);
        if (!resource) {
            if (!desc) return;
            null_view(slot, desc->ViewDimension == D3D12_UAV_DIMENSION_BUFFER, desc->Format, uav_shape(desc->ViewDimension),
                      desc->ViewDimension == D3D12_UAV_DIMENSION_BUFFER && !desc->Buffer.StructureByteStride && !(desc->Buffer.Flags & D3D12_BUFFER_UAV_FLAG_RAW) &&
                          desc->Format != DXGI_FORMAT_UNKNOWN,
                      true);
            return;
        }
        Resource *source = static_cast<Resource *>(resource);
        slot->format = desc && desc->Format ? desc->Format : source->desc.Format;
        slot->object = source->buffer() ? source->object : write_view(source, desc, (DXGI_FORMAT)slot->format);
        if (source->buffer()) {
            slot->kind = KGPU_DESCRIPTOR_RW_BUFFER;
            if (desc && desc->ViewDimension == D3D12_UAV_DIMENSION_BUFFER) {
                UINT stride = desc->Buffer.StructureByteStride ? desc->Buffer.StructureByteStride : bytes_per_pixel(desc->Format) ? bytes_per_pixel(desc->Format) : 4;
                slot->offset = desc->Buffer.FirstElement * stride;
                slot->size = desc->Buffer.NumElements * stride;
            }
            describe_buffer(slot, source, desc && desc->ViewDimension == D3D12_UAV_DIMENSION_BUFFER && !desc->Buffer.StructureByteStride &&
                                              !(desc->Buffer.Flags & D3D12_BUFFER_UAV_FLAG_RAW) && desc->Format != DXGI_FORMAT_UNKNOWN);
            if (counter && desc && desc->ViewDimension == D3D12_UAV_DIMENSION_BUFFER && desc->Buffer.StructureByteStride) { // 只有结构缓冲能带计数器（文档「CreateUnorderedAccessView」）
                slot->kind = KGPU_DESCRIPTOR_COUNTED_BUFFER;
                slot->offset = static_cast<Resource *>(counter)->gpu_address + desc->Buffer.CounterOffsetInBytes;
            }
            return;
        }
        slot->kind = KGPU_DESCRIPTOR_RW_TEXTURE;
        if (desc && desc->ViewDimension == D3D12_UAV_DIMENSION_TEXTURE2D) slot->mip = (uint16_t)desc->Texture2D.MipSlice;
        describe(slot);
        // 三维纹理的视图看哪几片：着色器那边还是整张，清视图（ClearUnorderedAccessView*）只清这几片。纹理的格子用不着 size，借来放：低 16 位是从第几片起，高 16 位是几片（三维的最深 2048；全 1 是到底）
        if (desc && desc->ViewDimension == D3D12_UAV_DIMENSION_TEXTURE3D) slot->size = (desc->Texture3D.FirstWSlice < 0xffff ? desc->Texture3D.FirstWSlice : 0xffff) | (desc->Texture3D.WSize < 0xffff ? desc->Texture3D.WSize : 0xffff) << 16;
    }
    void __stdcall CreateConstantBufferView(const D3D12_CONSTANT_BUFFER_VIEW_DESC *desc, D3D12_CPU_DESCRIPTOR_HANDLE to) override
    {
        Slot *slot = (Slot *)to.ptr;
        memset(slot, 0, sizeof *slot);
        if (!desc) return;
        slot->kind = KGPU_DESCRIPTOR_CONSTANTS;
        slot->offset = desc->BufferLocation;
        slot->size = desc->SizeInBytes;
        slot->gpu = desc->BufferLocation; // D3D12 的 GPU 地址就是 Metal 的 gpuAddress
        if (!desc->BufferLocation) describe(slot); // 空的：换成全 0 的替身缓冲
    }
    // 采样器：同样设置的只建一个（程序常常每帧往堆里重写同样的采样器），留到进程结束
    void __stdcall CreateSampler(const D3D12_SAMPLER_DESC *desc, D3D12_CPU_DESCRIPTOR_HANDLE to) override
    {
        Slot *slot = (Slot *)to.ptr;
        memset(slot, 0, sizeof *slot);
        if (!desc) return;
        static CRITICAL_SECTION lock;
        static LONG ready;
        if (InterlockedCompareExchange(&ready, 1, 0) == 0) {
            InitializeCriticalSection(&lock);
            InterlockedExchange(&ready, 2);
        }
        while (ready != 2) Sleep(0);
        static struct Known {
            D3D12_SAMPLER_DESC desc;
            uint64_t object, gpu;
        } known[256];
        static UINT count;
        uint64_t object = 0, gpu = 0;
        EnterCriticalSection(&lock);
        for (UINT i = 0; i < count && !object; i++)
            if (!memcmp(&known[i].desc, desc, sizeof *desc)) object = known[i].object, gpu = known[i].gpu;
        if (!object) {
            kgpu_sampler_create args = { (uint32_t)desc->Filter, (uint32_t)desc->AddressU, (uint32_t)desc->AddressV, (uint32_t)desc->AddressW,
                                         desc->MipLODBias, desc->MaxAnisotropy, (uint32_t)desc->ComparisonFunc,
                                         { desc->BorderColor[0], desc->BorderColor[1], desc->BorderColor[2], desc->BorderColor[3] },
                                         desc->MinLOD, desc->MaxLOD, 0, 0 };
            if (kgpu_call(KGPU_SAMPLER_CREATE, &args) >= 0 && args.sampler) {
                object = args.sampler;
                slot->kind = KGPU_DESCRIPTOR_SAMPLER;
                slot->object = object;
                describe(slot);
                gpu = slot->gpu;
                if (count < 256) known[count++] = { *desc, object, gpu };
            }
        }
        LeaveCriticalSection(&lock);
        slot->kind = KGPU_DESCRIPTOR_SAMPLER;
        const FLOAT range[2] = { desc->MinLOD, desc->MaxLOD };
        memcpy(&slot->size, &desc->MipLODBias, 4); // 这三样着色器自己加、自己夹（见 kdxil::FactKind）
        memcpy(&slot->offset, range, sizeof range);
        slot->object = object;
        slot->gpu = gpu;
    }
    // 拷描述符：格子就是内存，照抄
    void __stdcall CopyDescriptorsSimple(UINT count, D3D12_CPU_DESCRIPTOR_HANDLE to, D3D12_CPU_DESCRIPTOR_HANDLE from, D3D12_DESCRIPTOR_HEAP_TYPE) override
    {
        memmove((void *)to.ptr, (const void *)from.ptr, sizeof(Slot) * (size_t)count);
    }
    void __stdcall CopyDescriptors(UINT to_ranges, const D3D12_CPU_DESCRIPTOR_HANDLE *to_starts, const UINT *to_sizes, UINT from_ranges,
                                   const D3D12_CPU_DESCRIPTOR_HANDLE *from_starts, const UINT *from_sizes, D3D12_DESCRIPTOR_HEAP_TYPE) override
    {
        UINT ti = 0, tk = 0, fi = 0, fk = 0;
        while (ti < to_ranges && fi < from_ranges) {
            UINT to_size = to_sizes ? to_sizes[ti] : 1, from_size = from_sizes ? from_sizes[fi] : 1;
            if (tk >= to_size) {
                ti++, tk = 0;
                continue;
            }
            if (fk >= from_size) {
                fi++, fk = 0;
                continue;
            }
            memcpy((Slot *)to_starts[ti].ptr + tk, (const Slot *)from_starts[fi].ptr + fk, sizeof(Slot));
            tk++, fk++;
        }
    }
    HRESULT __stdcall CreateComputePipelineState(const D3D12_COMPUTE_PIPELINE_STATE_DESC *desc, REFIID iid, void **out) override { return compute_pipeline(desc, NULL, iid, out); }
    HRESULT compute_pipeline(const D3D12_COMPUTE_PIPELINE_STATE_DESC *desc, const Wanted *wanted, REFIID iid, void **out)
    {
        if (out) *out = NULL;
        if (!desc || !desc->CS.pShaderBytecode) return E_INVALIDARG;
        // 着色器自己要几条道一个波（[WaveSize]）：PSV0 段第 20、24 字节是最少、最多几条（两份只差 [WaveSize] 的着色器比出来的，wavesize.hlsl；
        // 没写的是 0 和全 1）。显卡的波不在这个范围里就建不成（探针 wave_size），不能悄悄拿别的宽度跑
        const uint8_t *facts = NULL;
        uint32_t facts_size = 0;
        if (info.simd_width && dxbc::find(desc->CS.pShaderBytecode, desc->CS.BytecodeLength, "PSV0", facts, facts_size) && facts_size >= 28) {
            const uint32_t least = dxbc::u32(facts + 20), most = dxbc::u32(facts + 24);
            if (info.simd_width < least || (most && info.simd_width > most)) {
                kgpu_say("计算管线没建成：着色器要 %u 到 %u 条道一个波，显卡是 %u 条", (unsigned)least, (unsigned)most, (unsigned)info.simd_width);
                return E_INVALIDARG;
            }
        }
        kgpu_pipeline_create args = {};
        kgpu_dump_wanted(desc->CS.pShaderBytecode, desc->CS.BytecodeLength);
        args.cs = (uint64_t)(uintptr_t)desc->CS.pShaderBytecode;
        args.cs_bytes = desc->CS.BytecodeLength;
        const Digest identity = identity_of(args, desc->pRootSignature, 0);
        if (wanted && wanted->identity != identity) return E_INVALIDARG;
        const HRESULT cached = CachedPipeline::fits(desc->CachedPSO, identity);
        if (FAILED(cached)) return cached;
        if (wanted && wanted->live) return out ? wanted->live->QueryInterface(iid, out) : S_FALSE;
        NTSTATUS status = kgpu_call(KGPU_PIPELINE_CREATE, &args);
        if (status < 0 || !args.pipeline) {
            kgpu_say("计算管线没建成：%s", args.error);
            kgpu_dump_shader(desc->CS.pShaderBytecode, desc->CS.BytecodeLength);
            return status == (NTSTATUS)0xC00000BB ? E_NOTIMPL : E_INVALIDARG;
        }
        PipelineState *state = new (std::nothrow) PipelineState;
        if (!state) {
            kgpu_drop(args.pipeline);
            return E_OUTOFMEMORY;
        }
        state->object = args.pipeline;
        state->identity = identity;
        state->compute = true;
        if (!out) {
            state->Release();
            return S_FALSE;
        }
        return made(state, iid, out);
    }
    static bool cpu_sees(const D3D12_HEAP_PROPERTIES &heap)
    {
        return heap.Type == D3D12_HEAP_TYPE_UPLOAD || heap.Type == D3D12_HEAP_TYPE_READBACK ||
               (heap.Type == D3D12_HEAP_TYPE_CUSTOM && heap.CPUPageProperty != D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE);
    }
    // 质量档：一倍的填什么都行；多倍的除了问得到的那一档，还有两个写死的数，标准采样位置和全在正中（探针 samples_quality_*）。
    // 采样点落在哪由管线那边写的定，建图时一样收
    static bool quality_known(const DXGI_SAMPLE_DESC &sample) { return sample.Count <= 1 || !sample.Quality || sample.Quality >= CENTER_SAMPLES; }
    // 这种格式能不能几倍采样：显卡会这个倍数，格式当得了渲染目标或深度
    bool samples_fit(DXGI_FORMAT format, UINT count) const
    {
        if (count == 1) return true;
        if (count > 31 || !(info.sample_counts >> count & 1)) return false;
        if (depth_format(format)) return true;
        if (format >= DXGI_FORMAT_R32G32B32_TYPELESS && format <= DXGI_FORMAT_R32G32B32_SINT) return false; // Metal 没有三个 32 位分量的
        if (format == DXGI_FORMAT_B4G4R4A4_UNORM) return false;                                             // 还当不了渲染目标（format-gaps.tsv）
        FormatInfo known;
        return format_info(format, known) && known.block == 1 && format != DXGI_FORMAT_UNKNOWN;
    }
    // 建一个资源：单独建（committed）或放进堆（placed，heap 不是 NULL）
    HRESULT make_resource(const D3D12_HEAP_PROPERTIES *properties, D3D12_HEAP_FLAGS heap_flags, const D3D12_RESOURCE_DESC *desc, Heap *heap, UINT64 offset,
                          REFIID iid, void **out)
    {
        Resource *resource = new (std::nothrow) Resource;
        if (!resource) return E_OUTOFMEMORY;
        resource->desc = *desc;
        resource->heap_properties = *properties;
        resource->heap_flags = heap ? heap_flags : heap_flags | heap_holds(*desc);
        if (!desc->Alignment) resource->desc.Alignment = usual_alignment(*desc);
        if (heap) {
            heap->AddRef();
            resource->heap = static_cast<ID3D12Heap *>(heap);
        }
        NTSTATUS status;
        if (desc->Dimension == D3D12_RESOURCE_DIMENSION_BUFFER) {
            bool visible = cpu_sees(*properties);
            kgpu_buffer_create args = { desc->Width, visible, 0, 0, 0, 0, heap ? heap->object : 0, offset };
            status = kgpu_call(KGPU_BUFFER_CREATE, &args);
            resource->object = args.buffer;
            resource->contents = args.contents;
            resource->gpu_address = args.gpu_address;
        } else {
            // 多重采样的规矩照真 Windows（探针 samples_make）：只有二维、一级 mip，要能当渲染目标或深度，倍数得是问得到有档的
            if (desc->SampleDesc.Count != 1) {
                const bool target = desc->Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
                if (desc->Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || desc->MipLevels != 1 || !target || (desc->Flags & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) ||
                    !quality_known(desc->SampleDesc) || !samples_fit(desc->Format, desc->SampleDesc.Count)) {
                    resource->Release();
                    return E_INVALIDARG;
                }
            }
            // 深度带模板的那两族里只给视图用的四种（文档「DXGI_FORMAT」：X 的那一半没有意义）。直接拿来建资源，Metal 分成深度、模板两份存，
            // 和缓冲互拷的内容和真 Windows 不一样：说一声
            const UINT f = desc->Format;
            if (((f >= 19 && f <= 22) || (f >= 44 && f <= 47)) && (desc->Flags & D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET)) { // 深度带模板的当不了渲染目标（探针 deep_create_）
                resource->Release();
                return E_INVALIDARG;
            }
            if (f == 21 || f == 22 || f == 46 || f == 47) {
                static bool said;
                kgpu_not_done(said, "拿 R32_FLOAT_X8X24、X32_G8X24、R24_UNORM_X8、X24_G8 这几种直接建资源（和缓冲互拷的内容不对）");
            }
            kgpu_texture_create args = texture_args(desc);
            args.heap = heap ? heap->object : 0;
            args.offset = offset;
            args.zeroed = !heap && !(heap_flags & D3D12_HEAP_FLAG_CREATE_NOT_ZEROED);
            resource->direct = cpu_sees(*properties) && desc->SampleDesc.Count == 1;
            if (resource->direct) args.use |= KGPU_USE_CPU;
            if (!heap && (heap_flags & D3D12_HEAP_FLAG_SHARED) && !resource->direct && share(resource, args)) status = 0;
            else {
                status = kgpu_call(KGPU_TEXTURE_CREATE, &args);
                resource->object = args.texture;
            }
            if (resource->desc.MipLevels == 0) resource->desc.MipLevels = (UINT16)full_chain(resource->desc); // 文档：0 是一直到 1x1
        }
        if (status < 0 || !resource->object) {
            resource->Release();
            if (status == (NTSTATUS)0xC00000BB) {
                // 每种（维数、格式）说一次，好知道下一批该补哪些
                static uint64_t said[64];
                static unsigned said_count;
                uint64_t key = (uint64_t)desc->Dimension << 32 | desc->Format;
                bool seen = false;
                for (unsigned i = 0; i < said_count; i++) seen |= said[i] == key;
                if (!seen && said_count < 64) {
                    said[said_count++] = key;
                    kgpu_say("没做 建资源：维数 %u 格式 %u 宽 %lu 高 %u 层 %u mip %u 标志 %x", (UINT)desc->Dimension, (UINT)desc->Format,
                             (unsigned long)desc->Width, /* wvsprintf 不认 %llu */ desc->Height, desc->DepthOrArraySize, desc->MipLevels, (UINT)desc->Flags);
                }
                return E_NOTIMPL;
            }
            // 真没内存和我们建不成分不开：说一行，程序报「显存不够」时好查是哪一个
            kgpu_say("建资源失败 %08lx：维数 %u 格式 %u 宽 %lu 高 %u 层 %u mip %u 标志 %x 放进堆 %u", (unsigned long)status, (UINT)desc->Dimension,
                     (UINT)desc->Format, (unsigned long)desc->Width, desc->Height, desc->DepthOrArraySize, desc->MipLevels, (UINT)desc->Flags, heap ? 1u : 0u);
            return E_OUTOFMEMORY;
        }
        if (!out) { // 文档：ppvResource 给 NULL 只试建不建得成，答 S_FALSE
            resource->Release();
            return S_FALSE;
        }
        return made(resource, iid, out);
    }
    static kgpu_texture_create texture_args(const D3D12_RESOURCE_DESC *desc)
    {
        kgpu_texture_create args = {};
        args.dxgi_format = desc->Format;
        args.width = (uint32_t)desc->Width;
        args.height = desc->Height;
        args.depth_or_layers = desc->DepthOrArraySize;
        args.mips = desc->MipLevels ? desc->MipLevels : full_chain(*desc);
        args.samples = desc->SampleDesc.Count;
        args.dimension = desc->Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE1D ? 1 : desc->Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D ? 3 : 2;
        args.use = KGPU_USE_SHADER_READ;
        if (desc->Flags & D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET) args.use |= KGPU_USE_RENDER_TARGET;
        if (desc->Flags & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) args.use |= KGPU_USE_SHADER_WRITE;
        if ((desc->Flags & D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL) && depth_format(desc->Format)) args.use |= KGPU_USE_DEPTH_STENCIL;
        return args;
    }
    HRESULT __stdcall CreateCommittedResource(const D3D12_HEAP_PROPERTIES *heap, D3D12_HEAP_FLAGS flags, const D3D12_RESOURCE_DESC *desc, D3D12_RESOURCE_STATES,
                                              const D3D12_CLEAR_VALUE *, REFIID iid, void **out) override
    {
        if (out) *out = NULL;
        if (!heap || !desc) return E_INVALIDARG;
        return make_resource(heap, flags, desc, NULL, 0, iid, out);
    }

    // 资源要占多大、多齐。缓冲凑到 64K；纹理问 Metal 要多少再凑到 64K（D3D12 放置资源的默认对齐，文档
    // 「D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT」）。各家显卡本来就答得不一样，程序照这里答的放，就不会叠到别人
    static const UINT64 PLACEMENT = 65536;
    static const UINT CENTER_SAMPLES = 0xfffffffe; // DXGI_CENTER_MULTISAMPLE_QUALITY_PATTERN；大 1 的是 DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN
    static UINT64 round_up(UINT64 value, UINT64 to) { return (value + to - 1) / to * to; }
    bool need(const D3D12_RESOURCE_DESC &desc, UINT64 &bytes, UINT64 &alignment)
    {
        // 文档：多重采样的默认按 4 MB 放；程序写明 64 KB 的照 64 KB（OPTIONS4 的 MSAA64KBAlignedTextureSupported，探针 samples_align）
        alignment = desc.SampleDesc.Count > 1 && desc.Alignment != PLACEMENT ? D3D12_DEFAULT_MSAA_RESOURCE_PLACEMENT_ALIGNMENT : PLACEMENT;
        if (desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER) {
            bytes = round_up(desc.Width ? desc.Width : 1, PLACEMENT);
            return true;
        }
        if (!quality_known(desc.SampleDesc)) return false;
        kgpu_allocation_info args = {};
        args.texture = texture_args(&desc);
        if (kgpu_call(KGPU_ALLOCATION_INFO, &args) < 0 || !args.bytes) return false;
        bytes = round_up(args.bytes, PLACEMENT);
        if (args.alignment > alignment) alignment = args.alignment;
        return true;
    }
    D3D12_RESOURCE_ALLOCATION_INFO *__stdcall GetResourceAllocationInfo(D3D12_RESOURCE_ALLOCATION_INFO *__ret, UINT, UINT count,
                                                                         const D3D12_RESOURCE_DESC *descs) override
    {
        // 几个一起问：一个接一个放，各自按自己的对齐（文档：答的是放得下它们全部的大小）
        UINT64 total = 0, widest = 1;
        for (UINT i = 0; i < count; i++) {
            UINT64 bytes, alignment;
            if (!need(descs[i], bytes, alignment)) {
                __ret->SizeInBytes = ~0ull; // 文档：出错时答 UINT64_MAX
                __ret->Alignment = 0;
                return __ret;
            }
            total = round_up(total, alignment) + bytes;
            if (alignment > widest) widest = alignment;
        }
        __ret->SizeInBytes = total;
        __ret->Alignment = widest;
        return __ret;
    }
    D3D12_RESOURCE_ALLOCATION_INFO *__stdcall GetResourceAllocationInfo1(D3D12_RESOURCE_ALLOCATION_INFO *__ret, UINT mask, UINT count,
                                                                          const D3D12_RESOURCE_DESC *descs, D3D12_RESOURCE_ALLOCATION_INFO1 *each) override
    {
        GetResourceAllocationInfo(__ret, mask, count, descs);
        UINT64 at = 0;
        for (UINT i = 0; each && i < count; i++) {
            UINT64 bytes = 0, alignment = 0;
            need(descs[i], bytes, alignment);
            at = round_up(at, alignment ? alignment : 1);
            each[i] = { at, alignment, bytes };
            at += bytes;
        }
        return __ret;
    }

    // 新版的建法：多出来的参数（受保护的会话、能换成哪些格式看、开头的布局、采样反馈的分区）要么用不着，要么给了就说没做，别的转给老的
    static D3D12_RESOURCE_DESC older(const D3D12_RESOURCE_DESC1 &desc)
    {
        D3D12_RESOURCE_DESC made;
        memcpy(&made, &desc, sizeof made); // 文档：D3D12_RESOURCE_DESC1 就是前者后面多一项 SamplerFeedbackMipRegion
        return made;
    }
    static bool guarded(ID3D12ProtectedResourceSession *session)
    {
        static bool said;
        if (session) kgpu_not_done(said, "受保护的资源会话");
        return session != NULL;
    }
    HRESULT __stdcall CreateCommittedResource1(const D3D12_HEAP_PROPERTIES *heap, D3D12_HEAP_FLAGS flags, const D3D12_RESOURCE_DESC *desc, D3D12_RESOURCE_STATES state, const D3D12_CLEAR_VALUE *clear,
                                               ID3D12ProtectedResourceSession *session, REFIID iid, void **out) override
    {
        if (guarded(session)) return E_NOTIMPL;
        return CreateCommittedResource(heap, flags, desc, state, clear, iid, out);
    }
    HRESULT __stdcall CreateCommittedResource2(const D3D12_HEAP_PROPERTIES *heap, D3D12_HEAP_FLAGS flags, const D3D12_RESOURCE_DESC1 *desc, D3D12_RESOURCE_STATES state, const D3D12_CLEAR_VALUE *clear,
                                               ID3D12ProtectedResourceSession *session, REFIID iid, void **out) override
    {
        if (guarded(session)) return E_NOTIMPL;
        if (!desc) return E_INVALIDARG;
        const D3D12_RESOURCE_DESC old = older(*desc);
        return CreateCommittedResource(heap, flags, &old, state, clear, iid, out);
    }
    HRESULT __stdcall CreateCommittedResource3(const D3D12_HEAP_PROPERTIES *heap, D3D12_HEAP_FLAGS flags, const D3D12_RESOURCE_DESC1 *desc, D3D12_BARRIER_LAYOUT, const D3D12_CLEAR_VALUE *clear,
                                               ID3D12ProtectedResourceSession *session, UINT32 castable, DXGI_FORMAT *, REFIID iid, void **out) override
    {
        static bool said;
        if (castable) kgpu_not_done(said, "CreateCommittedResource3 另外给的能换成哪些格式");
        return CreateCommittedResource2(heap, flags, desc, D3D12_RESOURCE_STATE_COMMON, clear, session, iid, out);
    }
    HRESULT __stdcall CreatePlacedResource1(ID3D12Heap *heap, UINT64 offset, const D3D12_RESOURCE_DESC1 *desc, D3D12_RESOURCE_STATES state, const D3D12_CLEAR_VALUE *clear, REFIID iid,
                                            void **out) override
    {
        if (!desc) return E_INVALIDARG;
        const D3D12_RESOURCE_DESC old = older(*desc);
        return CreatePlacedResource(heap, offset, &old, state, clear, iid, out);
    }
    HRESULT __stdcall CreatePlacedResource2(ID3D12Heap *heap, UINT64 offset, const D3D12_RESOURCE_DESC1 *desc, D3D12_BARRIER_LAYOUT, const D3D12_CLEAR_VALUE *clear, UINT32 castable, DXGI_FORMAT *,
                                            REFIID iid, void **out) override
    {
        static bool said;
        if (castable) kgpu_not_done(said, "CreatePlacedResource2 另外给的能换成哪些格式");
        return CreatePlacedResource1(heap, offset, desc, D3D12_RESOURCE_STATE_COMMON, clear, iid, out);
    }
    HRESULT __stdcall CreateHeap1(const D3D12_HEAP_DESC *desc, ID3D12ProtectedResourceSession *session, REFIID iid, void **out) override
    {
        return guarded(session) ? E_NOTIMPL : CreateHeap(desc, iid, out);
    }
    D3D12_RESOURCE_ALLOCATION_INFO *__stdcall GetResourceAllocationInfo2(D3D12_RESOURCE_ALLOCATION_INFO *__ret, UINT mask, UINT count, const D3D12_RESOURCE_DESC1 *descs,
                                                                          D3D12_RESOURCE_ALLOCATION_INFO1 *each) override
    {
        D3D12_RESOURCE_DESC *old = (D3D12_RESOURCE_DESC *)HeapAlloc(GetProcessHeap(), 0, (count ? count : 1) * sizeof *old);
        if (!old) {
            *__ret = { ~0ull, 0 };
            return __ret;
        }
        for (UINT i = 0; i < count; i++) old[i] = older(descs[i]);
        GetResourceAllocationInfo1(__ret, mask, count, old, each);
        HeapFree(GetProcessHeap(), 0, old);
        return __ret;
    }
    void __stdcall GetCopyableFootprints1(const D3D12_RESOURCE_DESC1 *desc, UINT first, UINT count, UINT64 base, D3D12_PLACED_SUBRESOURCE_FOOTPRINT *layouts, UINT *row_counts, UINT64 *row_sizes,
                                          UINT64 *total) override
    {
        const D3D12_RESOURCE_DESC old = older(*desc);
        GetCopyableFootprints(&old, first, count, base, layouts, row_counts, row_sizes, total);
    }
    // 建出来就是关着的（文档「CreateCommandList1」；探针 newer_ways）
    HRESULT __stdcall CreateCommandList1(UINT, D3D12_COMMAND_LIST_TYPE type, D3D12_COMMAND_LIST_FLAGS, REFIID iid, void **out) override
    {
        if (!out) return E_INVALIDARG;
        CommandList *list = new (std::nothrow) CommandList(type);
        if (list) list->open = false;
        return made(list, iid, out);
    }
    // 驻留（文档「Residency」）：建出来就在，Metal 那边一直算在常驻里，请走也不走，所以样样当场就成。显存吃紧时由 macOS 管
    HRESULT __stdcall MakeResident(UINT, ID3D12Pageable *const *) override { return S_OK; }
    HRESULT __stdcall Evict(UINT, ID3D12Pageable *const *) override { return S_OK; }
    HRESULT __stdcall SetResidencyPriority(UINT, ID3D12Pageable *const *, const D3D12_RESIDENCY_PRIORITY *) override { return S_OK; }
    HRESULT __stdcall EnqueueMakeResident(D3D12_RESIDENCY_FLAGS, UINT, ID3D12Pageable *const *, ID3D12Fence *fence, UINT64 value) override
    {
        return fence ? fence->Signal(value) : E_INVALIDARG;
    }
    // 三种堆各等于哪种自定义堆（文档「GetCustomHeapProperties」的表）。内存只有一块、CPU 有缓存时，上传、读回都是可缓存的（探针 info_heap_properties，WARP 也是这种）
    D3D12_HEAP_PROPERTIES *__stdcall GetCustomHeapProperties(D3D12_HEAP_PROPERTIES *__ret, UINT, D3D12_HEAP_TYPE type) override
    {
        *__ret = { D3D12_HEAP_TYPE_CUSTOM, D3D12_CPU_PAGE_PROPERTY_WRITE_BACK, D3D12_MEMORY_POOL_L0, 1, 1 };
        if (type == D3D12_HEAP_TYPE_DEFAULT) {
            __ret->CPUPageProperty = D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE;
            if (!info.unified_memory) __ret->MemoryPoolPreference = D3D12_MEMORY_POOL_L1;
        } else if (type == D3D12_HEAP_TYPE_UPLOAD && !info.unified_memory) __ret->CPUPageProperty = D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE;
        return __ret;
    }

    // 命令签名。每种参数多大照公开文档（D3D12_DRAW_ARGUMENTS 这些结构）；画、带索引画、算只能有一个、放在最后
    // 命令签名。规矩都照真 Windows 实测（answers 的 indirect_signature、args_signature*）：画、算有且只有一个，排在最后；步长是 4 的倍数、不比参数短；
    // 根参数从小到大排，同一个根常量里也从前到后、不许叠；顶点缓冲的槽不许重；索引缓冲只能配带索引的画，算不能带缓冲；种类要和根签名对得上；动根参数的一定要给根签名，不动的给了反而不行
    HRESULT __stdcall CreateCommandSignature(const D3D12_COMMAND_SIGNATURE_DESC *desc, ID3D12RootSignature *root, REFIID iid, void **out) override
    {
        if (out) *out = NULL;
        if (!desc || !desc->NumArgumentDescs || !desc->pArgumentDescs) return E_INVALIDARG;
        const RootSignature *with = static_cast<RootSignature *>(root);
        CommandSignature *sig = new (std::nothrow) CommandSignature;
        if (!sig) return E_OUTOFMEMORY;
        const UINT last = desc->NumArgumentDescs - 1;
        sig->extra = (kgpu_indirect_extra *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, (last + 1) * sizeof(kgpu_indirect_extra));
        if (!sig->extra) return sig->Release(), E_OUTOFMEMORY;
        UINT64 bytes = 0, root_from = 0; // 下一个根参数最小能是几（根参数号乘 256 加第几个数）
        uint32_t slots = 0;               // 用过的顶点缓冲槽
        bool good = true, has_index = false;
        for (UINT i = 0; good && i < last; i++) {
            const D3D12_INDIRECT_ARGUMENT_DESC &arg = desc->pArgumentDescs[i];
            kgpu_indirect_extra &one = sig->extra[i];
            const auto parameter = [&](UINT index, UINT offset, UINT count, D3D12_ROOT_PARAMETER_TYPE kind) {
                good = with && index < with->parameters && index < 64 && with->kinds[index] == kind && index * 256ull + offset >= root_from;
                one = { kind == D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS ? (uint32_t)KGPU_EXTRA_CONSTANTS : (uint32_t)KGPU_EXTRA_VIEW, index, offset, count };
                root_from = index * 256ull + offset + count;
            };
            switch (arg.Type) {
            case D3D12_INDIRECT_ARGUMENT_TYPE_CONSTANT:
                parameter(arg.Constant.RootParameterIndex, arg.Constant.DestOffsetIn32BitValues, arg.Constant.Num32BitValuesToSet, D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS);
                good = good && one.count && (UINT64)one.offset + one.count <= with->constants[one.index];
                bytes += 4ull * one.count;
                break;
            case D3D12_INDIRECT_ARGUMENT_TYPE_CONSTANT_BUFFER_VIEW: parameter(arg.ConstantBufferView.RootParameterIndex, 0, 1, D3D12_ROOT_PARAMETER_TYPE_CBV), bytes += 8; break;
            case D3D12_INDIRECT_ARGUMENT_TYPE_SHADER_RESOURCE_VIEW: parameter(arg.ShaderResourceView.RootParameterIndex, 0, 1, D3D12_ROOT_PARAMETER_TYPE_SRV), bytes += 8; break;
            case D3D12_INDIRECT_ARGUMENT_TYPE_UNORDERED_ACCESS_VIEW: parameter(arg.UnorderedAccessView.RootParameterIndex, 0, 1, D3D12_ROOT_PARAMETER_TYPE_UAV), bytes += 8; break;
            case D3D12_INDIRECT_ARGUMENT_TYPE_VERTEX_BUFFER_VIEW:
                good = arg.VertexBuffer.Slot < 32 && !(slots >> arg.VertexBuffer.Slot & 1);
                one = { KGPU_EXTRA_VERTEX_BUFFER, arg.VertexBuffer.Slot, 0, 0 };
                slots |= 1u << (arg.VertexBuffer.Slot & 31), bytes += 16;
                break;
            case D3D12_INDIRECT_ARGUMENT_TYPE_INDEX_BUFFER_VIEW:
                good = !has_index;
                one = { KGPU_EXTRA_INDEX_BUFFER, 0, 0, 0 };
                has_index = true, bytes += 16;
                break;
            default: good = false; // 画、算后面不能再有别的
            }
        }
        const D3D12_INDIRECT_ARGUMENT_TYPE kind = desc->pArgumentDescs[last].Type;
        switch (kind) {
        case D3D12_INDIRECT_ARGUMENT_TYPE_DRAW: bytes += 16, sig->kind = KGPU_INDIRECT_DRAW, good = good && !has_index; break;
        case D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED: bytes += 20, sig->kind = KGPU_INDIRECT_DRAW_INDEXED; break;
        case D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH: bytes += 12, sig->kind = KGPU_INDIRECT_DISPATCH, good = good && !has_index && !slots; break;
        default:
            if (good && kind > D3D12_INDIRECT_ARGUMENT_TYPE_UNORDERED_ACCESS_VIEW) { // 光线、网格着色器
                static bool said;
                kgpu_not_done(said, "CreateCommandSignature 这种参数");
                return sig->Release(), E_NOTIMPL;
            }
            good = false;
        }
        if (!good || !root != !root_from || desc->ByteStride % 4 || desc->ByteStride < bytes) return sig->Release(), E_INVALIDARG;
        sig->extra_count = last;
        sig->stride = desc->ByteStride;
        if (!out) {
            sig->Release();
            return S_FALSE;
        }
        return made(sig, iid, out);
    }
    // 查询堆。真 Windows 实测（answers 的 query_heaps）：个数给 0 答 E_INVALIDARG
    HRESULT __stdcall CreateQueryHeap(const D3D12_QUERY_HEAP_DESC *desc, REFIID iid, void **out) override
    {
        if (out) *out = NULL;
        if (!desc || !desc->Count) return E_INVALIDARG;
        uint32_t type;
        switch (desc->Type) {
        case D3D12_QUERY_HEAP_TYPE_OCCLUSION: type = KGPU_QUERY_OCCLUSION; break;
        case D3D12_QUERY_HEAP_TYPE_TIMESTAMP:
        case D3D12_QUERY_HEAP_TYPE_COPY_QUEUE_TIMESTAMP: type = KGPU_QUERY_TIMESTAMP; break;
        case D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS: {
            static bool said;
            kgpu_not_done(said, "管线统计查询（建得出来，解析出来全 0）");
            type = KGPU_QUERY_STATISTICS;
            break;
        }
        default: {
            static bool said;
            kgpu_not_done(said, "CreateQueryHeap 这种堆");
            return E_NOTIMPL;
        }
        }
        kgpu_query_heap_create args = { type, desc->Count, 0 };
        NTSTATUS status = kgpu_call(KGPU_QUERY_HEAP_CREATE, &args);
        if (status < 0 || !args.heap) {
            kgpu_say("建查询堆失败 %08lx：种类 %u 个数 %u", (unsigned long)status, (UINT)desc->Type, desc->Count);
            return E_OUTOFMEMORY;
        }
        QueryHeap *heap = new (std::nothrow) QueryHeap;
        if (!heap) {
            kgpu_drop(args.heap);
            return E_OUTOFMEMORY;
        }
        heap->type = desc->Type;
        heap->object = args.heap;
        if (!out) {
            heap->Release();
            return S_FALSE;
        }
        return made(heap, iid, out);
    }
    HRESULT __stdcall CreateHeap(const D3D12_HEAP_DESC *desc, REFIID iid, void **out) override
    {
        if (out) *out = NULL;
        if (!desc || !desc->SizeInBytes) return E_INVALIDARG;
        UINT64 alignment = desc->Alignment ? desc->Alignment : PLACEMENT;
        if (alignment != PLACEMENT && alignment != 4194304) return E_INVALIDARG; // 文档：只能是 0、64K、4M
        Heap *heap = new (std::nothrow) Heap;
        if (!heap) return E_OUTOFMEMORY;
        heap->desc = *desc;
        heap->desc.Alignment = alignment;
        D3D12_HEAP_TYPE type = desc->Properties.Type;
        bool visible = cpu_sees(desc->Properties);
        kgpu_heap_create args = { desc->SizeInBytes, visible, !(desc->Flags & D3D12_HEAP_FLAG_CREATE_NOT_ZEROED), 0 };
        NTSTATUS status = kgpu_call(KGPU_HEAP_CREATE, &args);
        if (status < 0 || !args.heap) {
            kgpu_say("建堆失败 %08lx：大小 %lu 种类 %u 标志 %x", (unsigned long)status, (unsigned long)desc->SizeInBytes, (UINT)type, (UINT)desc->Flags);
            heap->Release();
            return E_OUTOFMEMORY;
        }
        heap->object = args.heap;
        if (!out) {
            heap->Release();
            return S_FALSE;
        }
        return made(heap, iid, out);
    }
    HRESULT __stdcall CreatePlacedResource(ID3D12Heap *heap_interface, UINT64 offset, const D3D12_RESOURCE_DESC *desc, D3D12_RESOURCE_STATES,
                                           const D3D12_CLEAR_VALUE *, REFIID iid, void **out) override
    {
        if (out) *out = NULL;
        if (!heap_interface || !desc) return E_INVALIDARG;
        Heap *heap = static_cast<Heap *>(heap_interface);
        UINT64 bytes, alignment;
        if (desc->Dimension != D3D12_RESOURCE_DIMENSION_BUFFER && !quality_known(desc->SampleDesc)) return E_INVALIDARG;
        if (!need(*desc, bytes, alignment)) {
            static bool said;
            kgpu_not_done(said, "CreatePlacedResource 这种格式或维数");
            return E_NOTIMPL;
        }
        // 放不下、放错种类的堆答 E_INVALIDARG
        bool is_buffer = desc->Dimension == D3D12_RESOURCE_DIMENSION_BUFFER;
        bool target = (desc->Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)) != 0;
        D3D12_HEAP_FLAGS flags = heap->desc.Flags;
        if (offset % PLACEMENT || offset >= heap->desc.SizeInBytes || heap->desc.SizeInBytes - offset < (is_buffer ? desc->Width : bytes)) return E_INVALIDARG;
        if ((is_buffer && (flags & D3D12_HEAP_FLAG_DENY_BUFFERS)) || (!is_buffer && target && (flags & D3D12_HEAP_FLAG_DENY_RT_DS_TEXTURES)) ||
            (!is_buffer && !target && (flags & D3D12_HEAP_FLAG_DENY_NON_RT_DS_TEXTURES)))
            return E_INVALIDARG;
        return make_resource(&heap->desc.Properties, flags, desc, heap, offset, iid, out);
    }
    // 纹理的每个子资源拷进缓冲时怎么摆：行距对齐到 256（D3D12_TEXTURE_DATA_PITCH_ALIGNMENT），从第二个子资源起起点对齐到 512
    // （D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT），第一个就在给的基准上。块压缩的宽高凑成块的倍数，行数按块行算；三维的一级 mip 有好几片。
    // 子资源的编号是 mip + 层 x mip 级数（文档「Subresources」）。都和真 Windows 对过（answers 的 footprint_*）。
    // 不认的格式各项答全 1（文档：描述不合法时这样答）
    void __stdcall GetCopyableFootprints(const D3D12_RESOURCE_DESC *desc, UINT first, UINT count, UINT64 base, D3D12_PLACED_SUBRESOURCE_FOOTPRINT *layouts,
                                         UINT *row_counts, UINT64 *row_sizes, UINT64 *total) override
    {
        bool buffer = desc->Dimension == D3D12_RESOURCE_DIMENSION_BUFFER;
        FormatInfo info = { 1, 1, KGPU_FORMAT_PLAIN };
        bool known = buffer || format_info(desc->Format, info);
        UINT mips = desc->MipLevels ? desc->MipLevels : full_chain(*desc);
        UINT64 at = base, end = base;
        // 深度带模板的分两面摆：深度一个像素 4 字节、模板 1 字节，一行按 512 字节对齐（别的格式是 256；探针 planar_layout_）
        const bool faces = !buffer && two_faces(desc->Format);
        const UINT one_face = mips * (desc->DepthOrArraySize ? desc->DepthOrArraySize : 1), align = faces ? 512 : 256;
        for (UINT i = 0; i < count; i++) {
            UINT mip = (first + i) % mips;
            const bool stencil = faces && first + i >= one_face;
            if (faces) info.bytes = stencil ? 1 : 4;
            if (!known) {
                if (layouts) memset(&layouts[i], 0xff, sizeof layouts[i]);
                if (row_counts) row_counts[i] = ~0u;
                if (row_sizes) row_sizes[i] = ~0ull;
                end = ~0ull;
                continue;
            }
            UINT64 width = desc->Width >> mip ? desc->Width >> mip : 1;
            UINT height = buffer || desc->Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE1D ? 1 : (desc->Height >> mip ? desc->Height >> mip : 1);
            UINT depth = desc->Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D ? (desc->DepthOrArraySize >> mip ? desc->DepthOrArraySize >> mip : 1) : 1;
            width = (width + info.block - 1) / info.block * info.block;
            height = (height + info.block - 1) / info.block * info.block;
            UINT rows = height / info.block;
            UINT64 row = width / info.block * info.bytes;
            UINT pitch = buffer ? (UINT)row : (UINT)((row + align - 1) & ~(UINT64)(align - 1));
            if (i) at = (end + 511) & ~511ull;
            if (layouts) {
                layouts[i].Offset = at;
                layouts[i].Footprint.Format = buffer ? DXGI_FORMAT_UNKNOWN : !faces ? desc->Format : stencil ? DXGI_FORMAT_R8_TYPELESS : DXGI_FORMAT_R32_TYPELESS;
                layouts[i].Footprint.Width = (UINT)width;
                layouts[i].Footprint.Height = height;
                layouts[i].Footprint.Depth = depth;
                layouts[i].Footprint.RowPitch = pitch;
            }
            if (row_counts) row_counts[i] = rows;
            if (row_sizes) row_sizes[i] = row;
            end = at + (UINT64)pitch * rows * (depth - 1) + (UINT64)pitch * (rows - 1) + row; // 最后一行只算到有内容的地方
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
            // 1.1 的序列化、读、建都做了（探针的 rootsig_full11）
            if (root->HighestVersion > D3D_ROOT_SIGNATURE_VERSION_1_1) root->HighestVersion = D3D_ROOT_SIGNATURE_VERSION_1_1;
            return S_OK;
        }
        case D3D12_FEATURE_D3D12_OPTIONS: {
            FEATURE(D3D12_FEATURE_DATA_D3D12_OPTIONS, options)
            memset(options, 0, sizeof *options);
            options->ResourceBindingTier = D3D12_RESOURCE_BINDING_TIER_2;
            options->MaxGPUVirtualAddressBitsPerResource = ADDRESS_BITS;
            // 堆档报第 1 级：程序得把缓冲、贴图、渲染目标分三种堆放（文档「D3D12_RESOURCE_HEAP_TIER」）。Metal 排先后时把一个堆当成一样东西，
            // 混着放的话，往贴图里画和拿同一个堆里的缓冲算就一个等一个；分开放就能叠着做（影之刃零第一关每帧显卡忙 18.4 到 18.0 毫秒，v5-72）
            options->ResourceHeapTier = D3D12_RESOURCE_HEAP_TIER_1;
            // 按块分配资源、保守光栅化、ROV、逻辑运算这些程序是「有就用」：报了它就挑我们没做的路走（v5-37 影之刃零因此走到 CreateReservedResource），照实答没有
            // 不经几何着色器，顶点着色器自己就能说画到第几层、第几个视口（探针 views_vs_*、views_layers_*）。报了，引擎就不用走慢得多的几何着色器
            options->VPAndRTArrayIndexFromAnyShaderFeedingRasterizerSupportedWithoutGSEmulation = TRUE;
            options->TypedUAVLoadAdditionalFormats = info.read_write_textures >= 2; // 文档要一起支持的那十五种，正好是 Metal 第二档的（探针 typed_*）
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
            address->MaxGPUVirtualAddressBitsPerResource = ADDRESS_BITS;
            address->MaxGPUVirtualAddressBitsPerProcess = ADDRESS_BITS;
            return S_OK;
        }
        case D3D12_FEATURE_FORMAT_SUPPORT: {
            FEATURE(D3D12_FEATURE_DATA_FORMAT_SUPPORT, format)
            // 认不得的号答失败（E_FAIL），不是「认得、样样不行」：程序拿这个分清是号写错了还是显卡不会。哪些号照真 Windows（探针 format_failed）
            format->Support1 = D3D12_FORMAT_SUPPORT1_NONE;
            format->Support2 = D3D12_FORMAT_SUPPORT2_NONE;
            if (format_unknown((UINT)format->Format)) return E_FAIL;
            UINT first = 0, second = 0;
            for (const FormatUse &use : format_uses)
                for (BYTE one : use.formats)
                    if (one == (UINT)format->Format) (use.second ? second : first) |= use.bit;
            // 带类型读：Metal 分两档（MTLReadWriteTextureTier），第一档只有三种 32 位单通道的
            bool one_channel = format->Format == DXGI_FORMAT_R32_FLOAT || format->Format == DXGI_FORMAT_R32_UINT || format->Format == DXGI_FORMAT_R32_SINT;
            if (info.read_write_textures < 2 && !(info.read_write_textures && one_channel)) second &= ~(UINT)D3D12_FORMAT_SUPPORT2_UAV_TYPED_LOAD;
            format->Support1 = (D3D12_FORMAT_SUPPORT1)first;
            format->Support2 = (D3D12_FORMAT_SUPPORT2)second;
            return S_OK;
        }
        case D3D12_FEATURE_FORMAT_INFO: { // 有几个平面：深度带模板的两个，视频的亮度、色度分开的两个（探针 format_planes）。答失败的话程序会把平面数当 0，上传整个跳过
            FEATURE(D3D12_FEATURE_DATA_FORMAT_INFO, planes)
            const UINT f = (UINT)planes->Format;
            if (format_unknown(f) && !(f >= 110 && f <= 112)) return E_INVALIDARG; // 110 到 112（老的视频格式）问支不支持答失败，问平面答得上来
            planes->PlaneCount = (f >= 19 && f <= 22) || (f >= 44 && f <= 47) || (f >= 103 && f <= 105) || f == 110 ? 2 : 1;
            return S_OK;
        }
        case D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS: { // 哪些问法答失败照真 Windows（探针 samples_*）；行的只有一档
            FEATURE(D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS, levels)
            if (format_unknown((UINT)levels->Format)) return E_FAIL;
            levels->NumQualityLevels = 0;
            if (!levels->SampleCount || levels->SampleCount > 32) return E_FAIL;
            levels->NumQualityLevels = samples_fit(levels->Format, levels->SampleCount);
            return S_OK;
        }
        case D3D12_FEATURE_PROTECTED_RESOURCE_SESSION_SUPPORT: {
            FEATURE(D3D12_FEATURE_DATA_PROTECTED_RESOURCE_SESSION_SUPPORT, session)
            if (session->NodeIndex) return E_INVALIDARG;
            session->Support = D3D12_PROTECTED_RESOURCE_SESSION_SUPPORT_FLAG_NONE;
            return S_OK;
        }
        case D3D12_FEATURE_COMMAND_QUEUE_PRIORITY: {
            FEATURE(D3D12_FEATURE_DATA_COMMAND_QUEUE_PRIORITY, priority)
            priority->PriorityForTypeIsSupported = priority->Priority != D3D12_COMMAND_QUEUE_PRIORITY_GLOBAL_REALTIME; // 平常、高都收下；抢在整台机器前面的没有
            return S_OK;
        }
        case D3D12_FEATURE_D3D12_OPTIONS4: {
            FEATURE(D3D12_FEATURE_DATA_D3D12_OPTIONS4, options)
            memset(options, 0, sizeof *options);
            options->MSAA64KBAlignedTextureSupported = TRUE; // Metal 的堆要的对齐比 64 KB 小（见 need()）
            return S_OK;
        }
        // 这几组里的功能现在一样都没做：如实答全 0
#define NOTHING_YET(which, Type) \
    case which: { \
        FEATURE(Type, nothing) \
        memset(nothing, 0, sizeof *nothing); \
        return S_OK; \
    }
        case D3D12_FEATURE_D3D12_OPTIONS1: {
            FEATURE(D3D12_FEATURE_DATA_D3D12_OPTIONS1, options)
            memset(options, 0, sizeof *options);
            // 波运算翻成 Metal 的 SIMD 组运算（v5-42）：一个波几条道就是一个 SIMD 组几个线程。整块显卡一共几条道 Metal 不说，只报一个波的
            if (info.simd_width) {
                options->WaveOps = TRUE;
                options->WaveLaneCountMin = options->WaveLaneCountMax = info.simd_width;
                options->TotalLaneCount = info.simd_width;
            }
            options->ExpandedComputeResourceStates = TRUE; // 文档：这一组问得成就一定是 TRUE（探针 options1_states）
            options->Int64ShaderOps = TRUE; // 加减乘除、移位、比较、读写都做了（探针 cmp_wide、cast_*）
            return S_OK;
        }
        case D3D12_FEATURE_D3D12_OPTIONS9: {
            FEATURE(D3D12_FEATURE_DATA_D3D12_OPTIONS9, options)
            memset(options, 0, sizeof *options);
            options->AtomicInt64OnTypedResourceSupported = info.wide_texture_atomics != 0; // 只做了取大、取小，见文件开头；M1 那一代显卡没有
            return S_OK;
        }
        case D3D12_FEATURE_D3D12_OPTIONS11: {
            FEATURE(D3D12_FEATURE_DATA_D3D12_OPTIONS11, options)
            memset(options, 0, sizeof *options);
            options->AtomicInt64OnDescriptorHeapResourceSupported = info.wide_texture_atomics != 0; // 从描述符堆里直接取的（探针 last_wide_heap）；做了哪几样见文件开头
            return S_OK;
        }
        case D3D12_FEATURE_SHADER_CACHE: { // 单条管线的缓存、管线库都有（探针 library_support）；ShaderCacheSession 那一套没有
            FEATURE(D3D12_FEATURE_DATA_SHADER_CACHE, cache)
            cache->SupportFlags = D3D12_SHADER_CACHE_SUPPORT_SINGLE_PSO | D3D12_SHADER_CACHE_SUPPORT_LIBRARY;
            return S_OK;
        }
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS2, D3D12_FEATURE_DATA_D3D12_OPTIONS2)
            NOTHING_YET(D3D12_FEATURE_EXISTING_HEAPS, D3D12_FEATURE_DATA_EXISTING_HEAPS) // 从程序自己的内存建堆（OpenExistingHeapFromAddress）还没做
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS3, D3D12_FEATURE_DATA_D3D12_OPTIONS3)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS5, D3D12_FEATURE_DATA_D3D12_OPTIONS5)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS6, D3D12_FEATURE_DATA_D3D12_OPTIONS6)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS7, D3D12_FEATURE_DATA_D3D12_OPTIONS7)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS8, D3D12_FEATURE_DATA_D3D12_OPTIONS8)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS10, D3D12_FEATURE_DATA_D3D12_OPTIONS10)
            NOTHING_YET(D3D12_FEATURE_SERIALIZATION, D3D12_FEATURE_DATA_SERIALIZATION)
            NOTHING_YET(D3D12_FEATURE_CROSS_NODE, D3D12_FEATURE_DATA_CROSS_NODE)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS12, D3D12_FEATURE_DATA_D3D12_OPTIONS12)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS13, D3D12_FEATURE_DATA_D3D12_OPTIONS13)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS14, D3D12_FEATURE_DATA_D3D12_OPTIONS14)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS15, D3D12_FEATURE_DATA_D3D12_OPTIONS15)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS16, D3D12_FEATURE_DATA_D3D12_OPTIONS16)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS17, D3D12_FEATURE_DATA_D3D12_OPTIONS17)
            NOTHING_YET(D3D12_FEATURE_D3D12_OPTIONS18, D3D12_FEATURE_DATA_D3D12_OPTIONS18)
        default: {
            // 头文件里还没有的两项（探针 features_newer_*：几个字节才收）。D3D12_OPTIONS19：没有颜色、深度目标时能用几倍采样、
            // 采样器堆和视图堆最多几格照实答，别的都没做；TIGHT_ALIGNMENT：资源不能排得更紧
            if ((UINT)feature == 48) {
                struct Options19 {
                    BOOL mismatching_outputs;
                    UINT samples_without_outputs;
                    BOOL points_never_round_up, second_rasterizer, narrow_lines, sharp_mips_when_anisotropic;
                    UINT samplers, samplers_beside_static, views;
                    BOOL compute_only_heaps;
                };
                FEATURE(Options19, options)
                memset(options, 0, sizeof *options);
                for (UINT n = 1; n <= 16; n *= 2) options->samples_without_outputs |= samples_fit(DXGI_FORMAT_R8G8B8A8_UNORM, n) ? n : 0;
                options->samplers = options->samplers_beside_static = D3D12_MAX_SHADER_VISIBLE_SAMPLER_HEAP_SIZE;
                options->views = D3D12_MAX_SHADER_VISIBLE_DESCRIPTOR_HEAP_SIZE_TIER_1;
                return S_OK;
            }
            if ((UINT)feature == 54) {
                FEATURE(UINT, tier)
                *tier = 0;
                return S_OK;
            }
            static bool said;
            kgpu_trace("没做 CheckFeatureSupport 第 %u 项", (UINT)feature);
            kgpu_not_done(said, "CheckFeatureSupport 这一项");
            return E_INVALIDARG;
        }
        }
    }
};

// 管线库（文档「ID3D12PipelineLibrary」）：程序给每条管线起个名字存进来，整库存成一段字节，下回开机再拿出来，省得重编。
// 编好的东西我们自己存在盘上（unix/store.h），所以库里、存出去的字节里都只有名字和身份（照什么建的）；拿的时候照程序又给了一遍的描述建，
// 身份对不上就不给。哪一步答什么照真 Windows（探针 library_*）
struct PipelineLibrary final : Com<Stub_ID3D12PipelineLibrary1> {
    struct Entry {
        WCHAR *name;
        uint64_t key; // 名字的摘要：先比它，对上了再比字
        UINT length;  // 几个字，不带结尾的 0
        BOOL compute;
        Digest identity;
        Remembered *live; // 这一回开机里建过的那条，不占引用；从字节里来、还没人要过的是 NULL
    };
    // 存出去的样子：开头 40 字节，后面一条接一条 [身份 16，几个字 4，是不是计算 4，名字（凑到 8 的倍数）]
    struct Head {
        uint32_t magic, scheme, count, bytes; // bytes 是连开头一共多少
        Digest check;                         // 后面那些的摘要
    };
    struct Item {
        Digest identity;
        uint32_t length, compute;
    };
    static const uint32_t MAGIC = 0x4c50414b; // KAPL
    CRITICAL_SECTION lock;
    Entry *entries = NULL;
    UINT count = 0, room = 0;
    UINT *slots = NULL, slot_count = 0; // 按名字找：摘要落在哪一格就从哪一格往后看，写着第几条加一，0 是空的。个数是 2 的幂，总有一半以上空着
    PipelineLibrary() { InitializeCriticalSection(&lock); }
    ~PipelineLibrary()
    {
        for (UINT i = 0; i < count; i++) {
            HeapFree(GetProcessHeap(), 0, entries[i].name);
            forget(entries[i].live);
        }
        HeapFree(GetProcessHeap(), 0, entries);
        HeapFree(GetProcessHeap(), 0, slots);
        DeleteCriticalSection(&lock);
    }
    bool is(REFIID iid) override { return one_of<ID3D12Object, ID3D12DeviceChild, ID3D12PipelineLibrary, ID3D12PipelineLibrary1>(iid); }
    KGPU_CHILD
    static uint64_t key_of(const void *name, UINT length)
    {
        Digest digest;
        digest.eat(name, length * sizeof(WCHAR));
        return digest.a;
    }
    Entry *find(const void *name, UINT length) // 拿着锁调。名字分大小写
    {
        const uint64_t key = key_of(name, length);
        for (UINT at = (UINT)key; slot_count && slots[at & (slot_count - 1)]; at++) {
            Entry &entry = entries[slots[at & (slot_count - 1)] - 1];
            if (entry.key == key && entry.length == length && !memcmp(entry.name, name, length * sizeof(WCHAR))) return &entry;
        }
        return NULL;
    }
    void place(UINT i) // 第 i 条进表
    {
        UINT at = (UINT)entries[i].key;
        while (slots[at & (slot_count - 1)]) at++;
        slots[at & (slot_count - 1)] = i + 1;
    }
    // 拿着锁调。重名的不收
    HRESULT add(const void *name, UINT length, const Digest &identity, BOOL compute, PipelineState *live)
    {
        if (find(name, length)) return E_INVALIDARG;
        if (count == room) {
            UINT bigger = room ? room * 2 : 16;
            void *moved = entries ? HeapReAlloc(GetProcessHeap(), 0, entries, bigger * sizeof *entries) : HeapAlloc(GetProcessHeap(), 0, bigger * sizeof *entries);
            if (!moved) return E_OUTOFMEMORY;
            entries = (Entry *)moved;
            UINT *wider = (UINT *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, bigger * 2 * sizeof *slots);
            if (!wider) return E_OUTOFMEMORY;
            HeapFree(GetProcessHeap(), 0, slots);
            slots = wider, slot_count = bigger * 2, room = bigger;
            for (UINT i = 0; i < count; i++) place(i);
        }
        WCHAR *copy = (WCHAR *)HeapAlloc(GetProcessHeap(), 0, (SIZE_T)(length + 1) * sizeof(WCHAR));
        if (!copy) return E_OUTOFMEMORY;
        memcpy(copy, name, length * sizeof(WCHAR));
        copy[length] = 0;
        entries[count] = { copy, key_of(name, length), length, compute, identity, live ? live->remember() : NULL };
        place(count++);
        return S_OK;
    }
    static uint32_t padded(uint32_t length) { return (length * (uint32_t)sizeof(WCHAR) + 7) & ~7u; }
    // 从字节里读回来。这段字节是从盘上来的，什么样的都可能：每个数用之前都要查。size 比里头写的长的也收（探针 library_back）
    HRESULT read(const uint8_t *from, SIZE_T size)
    {
        Head head;
        if (size < sizeof head) return E_INVALIDARG;
        memcpy(&head, from, sizeof head);
        if (head.magic != MAGIC) return E_INVALIDARG;
        if (head.scheme != CachedPipeline::SCHEME) return D3D12_ERROR_DRIVER_VERSION_MISMATCH;
        if (head.bytes < sizeof head || head.bytes > size) return E_INVALIDARG;
        Digest check;
        check.eat(from + sizeof head, head.bytes - sizeof head);
        if (check != head.check) return E_INVALIDARG;
        SIZE_T at = sizeof head;
        for (uint32_t i = 0; i < head.count; i++) {
            Item item;
            if (head.bytes - at < sizeof item) return E_INVALIDARG;
            memcpy(&item, from + at, sizeof item);
            at += sizeof item;
            if (item.length > (head.bytes - at) / sizeof(WCHAR) || padded(item.length) > head.bytes - at) return E_INVALIDARG;
            HRESULT hr = add(from + at, item.length, item.identity, item.compute != 0, NULL);
            if (FAILED(hr)) return hr;
            at += padded(item.length);
        }
        return at == head.bytes ? S_OK : E_INVALIDARG; // 几条不在摘要里：写少了，后面的就悄悄没了
    }
    HRESULT __stdcall StorePipeline(LPCWSTR name, ID3D12PipelineState *pipeline) override
    {
        if (!name || !pipeline) return E_INVALIDARG;
        PipelineState *state = static_cast<PipelineState *>(pipeline);
        EnterCriticalSection(&lock);
        HRESULT hr = add(name, (UINT)lstrlenW(name), state->identity, state->compute, state);
        LeaveCriticalSection(&lock);
        return hr;
    }
    // 找到这个名字，把要核对的身份、已经建好的那条（多拿一个引用）带出去
    bool want(LPCWSTR name, Wanted &wanted, BOOL *compute)
    {
        if (!name) return false;
        EnterCriticalSection(&lock);
        Entry *entry = find(name, (UINT)lstrlenW(name));
        if (entry) {
            wanted.identity = entry->identity, wanted.live = PipelineState::alive(entry->live);
            if (compute) *compute = entry->compute;
        }
        LeaveCriticalSection(&lock);
        return entry != NULL;
    }
    // 建好了：记住，还活着的时候再要给同一条（探针 library_back_load 的 is_same）。两条线程同时要的，后建好的那条不要了，都给先建好的
    HRESULT give(LPCWSTR name, Wanted &wanted, HRESULT hr, PipelineState *made, REFIID iid, void **out)
    {
        if (SUCCEEDED(hr) && !wanted.live) {
            EnterCriticalSection(&lock);
            Entry *entry = find(name, (UINT)lstrlenW(name));
            PipelineState *before = entry ? PipelineState::alive(entry->live) : NULL;
            if (entry && !before) forget(entry->live), entry->live = made->remember();
            LeaveCriticalSection(&lock);
            if (before) made->Release(), made = before;
        }
        if (SUCCEEDED(hr)) {
            hr = out ? made->QueryInterface(iid, out) : S_FALSE;
            made->Release();
        }
        if (wanted.live) wanted.live->Release();
        return hr;
    }
    HRESULT __stdcall LoadGraphicsPipeline(LPCWSTR name, const D3D12_GRAPHICS_PIPELINE_STATE_DESC *desc, REFIID iid, void **out) override;
    HRESULT __stdcall LoadComputePipeline(LPCWSTR name, const D3D12_COMPUTE_PIPELINE_STATE_DESC *desc, REFIID iid, void **out) override;
    HRESULT __stdcall LoadPipeline(LPCWSTR name, const D3D12_PIPELINE_STATE_STREAM_DESC *desc, REFIID iid, void **out) override;
    SIZE_T bytes() const // 拿着锁调
    {
        SIZE_T total = sizeof(Head);
        for (UINT i = 0; i < count; i++) total += sizeof(Item) + padded(entries[i].length);
        return total;
    }
    SIZE_T __stdcall GetSerializedSize() override
    {
        EnterCriticalSection(&lock);
        const SIZE_T total = bytes();
        LeaveCriticalSection(&lock);
        return total;
    }
    HRESULT __stdcall Serialize(void *to, SIZE_T size) override
    {
        if (!to) return E_INVALIDARG;
        EnterCriticalSection(&lock);
        const SIZE_T total = bytes();
        const bool fits = size >= total && total <= UINT32_MAX;
        if (fits) {
            uint8_t *file = (uint8_t *)to, *at = file + sizeof(Head);
            memset(file, 0, total);
            for (UINT i = 0; i < count; i++) {
                const Item item = { entries[i].identity, entries[i].length, (uint32_t)entries[i].compute };
                memcpy(at, &item, sizeof item);
                memcpy(at + sizeof item, entries[i].name, entries[i].length * sizeof(WCHAR));
                at += sizeof item + padded(entries[i].length);
            }
            Head head = { MAGIC, CachedPipeline::SCHEME, count, (uint32_t)total, {} };
            head.check.eat(file + sizeof head, total - sizeof head);
            memcpy(file, &head, sizeof head);
        }
        LeaveCriticalSection(&lock);
        return fits ? S_OK : E_INVALIDARG;
    }
};
HRESULT __stdcall Device::CreatePipelineLibrary(const void *kept, SIZE_T size, REFIID iid, void **out)
{
    if (!kept && size) return E_INVALIDARG;
    PipelineLibrary *library = new (std::nothrow) PipelineLibrary;
    if (!library) return E_OUTOFMEMORY;
    HRESULT hr = size ? library->read((const uint8_t *)kept, size) : S_OK;
    if (SUCCEEDED(hr)) hr = out ? library->QueryInterface(iid, out) : S_FALSE;
    library->Release();
    return hr;
}

static HRESULT create_device(D3D_FEATURE_LEVEL minimum, REFIID iid, void **out);

// 文档（D3D12CreateDevice）：同一块显卡上已经有设备了，再建答的是同一个。这里记着它（不占引用），设备没了清掉
static Device *the_device;
static CRITICAL_SECTION device_lock = { (PRTL_CRITICAL_SECTION_DEBUG)-1, -1, 0, 0, 0, 0 };

static HRESULT kgpu_get_device(REFIID iid, void **out)
{
    if (!out) return E_INVALIDARG;
    *out = NULL;
    EnterCriticalSection(&device_lock);
    Device *device = the_device && the_device->add_ref_if_alive() ? the_device : NULL;
    LeaveCriticalSection(&device_lock);
    if (!device) return E_FAIL;
    HRESULT hr = device->QueryInterface(iid, out);
    device->Release();
    return hr;
}

static IUnknown *kgpu_hold_device()
{
    EnterCriticalSection(&device_lock);
    Device *device = the_device && the_device->add_ref_if_alive() ? the_device : NULL;
    LeaveCriticalSection(&device_lock);
    return device;
}

Device::~Device()
{
    EnterCriticalSection(&device_lock);
    if (the_device == this) the_device = NULL;
    LeaveCriticalSection(&device_lock);
}

// 名字、种类对得上才往下走，剩下的和平常建管线是同一条路，多带一份要核对的身份
#define LOAD_FROM_LIBRARY(kind_wrong, make) \
    Wanted wanted; \
    BOOL compute = FALSE; \
    if (out) *out = NULL; \
    if (!desc || !want(name, wanted, &compute)) return E_INVALIDARG; \
    Device *device = NULL; \
    PipelineState *made = NULL; \
    HRESULT hr = kind_wrong ? E_INVALIDARG : kgpu_get_device(__uuidof(ID3D12Device), (void **)&device); \
    if (SUCCEEDED(hr)) hr = device->make(desc, &wanted, __uuidof(ID3D12PipelineState), (void **)&made); \
    if (device) device->Release(); \
    return give(name, wanted, hr, made, iid, out);
HRESULT __stdcall PipelineLibrary::LoadGraphicsPipeline(LPCWSTR name, const D3D12_GRAPHICS_PIPELINE_STATE_DESC *desc, REFIID iid, void **out)
{
    LOAD_FROM_LIBRARY(compute, graphics_pipeline)
}
HRESULT __stdcall PipelineLibrary::LoadComputePipeline(LPCWSTR name, const D3D12_COMPUTE_PIPELINE_STATE_DESC *desc, REFIID iid, void **out)
{
    LOAD_FROM_LIBRARY(!compute, compute_pipeline)
}
HRESULT __stdcall PipelineLibrary::LoadPipeline(LPCWSTR name, const D3D12_PIPELINE_STATE_STREAM_DESC *desc, REFIID iid, void **out)
{
    LOAD_FROM_LIBRARY(false, stream_pipeline)
}
#undef LOAD_FROM_LIBRARY

extern "C" HRESULT KGPU_HOOKED D3D12CreateDevice(IUnknown *, D3D_FEATURE_LEVEL minimum, REFIID iid, void **out)
{
    HRESULT hr = create_device(minimum, iid, out);
    kgpu_trace("D3D12CreateDevice 最低 %04x %s 答 %08lx", (UINT)minimum, out ? "要建" : "只问", hr);
    return hr;
}

// ---- 交换链（文档：IDXGIFactory2::CreateSwapChainForHwnd、DXGI_SWAP_CHAIN_DESC1、IDXGISwapChain3 和翻转模型；真 Windows 实测：探针 swap_*）----
// 放在 d3d12.dll 里：后备缓冲是 D3D12 的资源，Present 要按队列的次序交。dxgi 的工厂把 CreateSwapChainForHwnd 转到这里（KeainieCreateSwapChain）
static CRITICAL_SECTION window_lock = { (PRTL_CRITICAL_SECTION_DEBUG)-1, -1, 0, 0, 0, 0 };
static HWND windows_with_chain[64]; // 一个窗口只能有一个交换链（真 Windows：第二个答 E_ACCESSDENIED）

static bool window_take(HWND window)
{
    EnterCriticalSection(&window_lock);
    bool ok = false, free_slot = false;
    size_t slot = 0;
    for (size_t i = 0; i < ARRAYSIZE(windows_with_chain); i++) {
        if (windows_with_chain[i] == window) {
            LeaveCriticalSection(&window_lock);
            return false;
        }
        if (!windows_with_chain[i] && !free_slot) free_slot = true, slot = i;
    }
    if (free_slot) windows_with_chain[slot] = window, ok = true;
    LeaveCriticalSection(&window_lock);
    return ok;
}
static void window_give_back(HWND window)
{
    EnterCriticalSection(&window_lock);
    for (HWND &each : windows_with_chain)
        if (each == window) each = NULL;
    LeaveCriticalSection(&window_lock);
}

struct SwapChain final : Com<Stub_IDXGISwapChain4> {
    IUnknown *factory = NULL;
    CommandQueue *queue = NULL;
    HWND window = NULL;
    DXGI_SWAP_CHAIN_DESC1 desc = {};
    Resource *buffers[DXGI_MAX_SWAP_CHAIN_BUFFERS] = {};
    UINT index = 0;
    uint64_t surface = 0; // Mac 那一半挂在窗口上的层；0 是挂不上，只在屏幕外转
    UINT latency = 3;
    HANDLE latency_event = NULL;
    UINT presents = 0;
    DWORD frames_since = 0;
    bool fullscreen = false; // 独占全屏（SetFullscreenState）；下面三样是切进去以前的，切回来时还原
    RECT home = {};
    LONG home_style = 0;
    IDXGIOutput *target = NULL; // 全屏在哪个显示器
    ~SwapChain()
    {
        if (target) target->Release();
        drop_buffers();
        kgpu_drop(surface);
        if (latency_event) CloseHandle(latency_event);
        if (window) window_give_back(window);
        if (queue) queue->Release();
        if (factory) factory->Release();
    }
    bool is(REFIID iid) override { return one_of<IDXGIObject, IDXGIDeviceSubObject, IDXGISwapChain, IDXGISwapChain1, IDXGISwapChain2, IDXGISwapChain3, IDXGISwapChain4>(iid); }
    KGPU_PRIVATE_DATA
    void drop_buffers()
    {
        for (Resource *&each : buffers)
            if (each) each->Release(), each = NULL;
    }
    HRESULT make_buffers()
    {
        ID3D12Device *device = NULL;
        HRESULT hr = kgpu_get_device(__uuidof(ID3D12Device), (void **)&device);
        if (FAILED(hr)) return hr;
        // 真 Windows：二维、一级 mip、可当渲染目标、默认堆，状态是 PRESENT（就是 COMMON）
        D3D12_HEAP_PROPERTIES heap = { D3D12_HEAP_TYPE_DEFAULT, D3D12_CPU_PAGE_PROPERTY_UNKNOWN, D3D12_MEMORY_POOL_UNKNOWN, 0, 0 };
        D3D12_RESOURCE_DESC texture = {};
        texture.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
        texture.Width = desc.Width;
        texture.Height = desc.Height;
        texture.DepthOrArraySize = 1;
        texture.MipLevels = 1;
        texture.Format = desc.Format;
        texture.SampleDesc.Count = 1;
        texture.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        for (UINT i = 0; i < desc.BufferCount && SUCCEEDED(hr); i++) {
            ID3D12Resource *made = NULL;
            hr = device->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &texture, D3D12_RESOURCE_STATE_PRESENT, NULL, IID_PPV_ARGS(&made));
            buffers[i] = made ? static_cast<Resource *>(static_cast<ID3D12Resource2 *>(made)) : NULL;
        }
        device->Release();
        if (FAILED(hr)) drop_buffers();
        index = 0;
        return hr;
    }
    // 宽高给 0：按窗口客户区（真 Windows：160x90 的客户区答 160x90）
    void fill_size(UINT &width, UINT &height)
    {
        RECT client = {};
        if ((!width || !height) && GetClientRect(window, &client)) {
            if (!width) width = (UINT)client.right;
            if (!height) height = (UINT)client.bottom;
        }
        if (!width) width = 8;
        if (!height) height = 8;
    }

    HRESULT KGPU_HOOKED GetParent(REFIID iid, void **out) override
    {
        if (!out) return E_INVALIDARG;
        return factory->QueryInterface(iid, out);
    }
    // 真 Windows（探针 swap_get_device）：转给设备问——ID3D12Device、IUnknown 给回设备，队列、D3D11、D3D10 的设备答 E_NOINTERFACE 并写 NULL
    HRESULT KGPU_HOOKED GetDevice(REFIID iid, void **out) override { return kgpu_get_device(iid, out); }
    HRESULT KGPU_HOOKED GetBuffer(UINT which, REFIID iid, void **out) override
    {
        if (!out) return E_INVALIDARG;
        *out = NULL;
        if (which >= desc.BufferCount || !buffers[which]) return DXGI_ERROR_INVALID_CALL;
        HRESULT hr = buffers[which]->QueryInterface(iid, out);
        kgpu_trace("交换链 GetBuffer %u 答 %08lx", which, hr);
        return hr;
    }
    UINT KGPU_HOOKED GetCurrentBackBufferIndex() override { return index; }
    HRESULT KGPU_HOOKED Present(UINT sync, UINT flags) override { return show(sync, flags); }
    HRESULT KGPU_HOOKED Present1(UINT sync, UINT flags, const DXGI_PRESENT_PARAMETERS *) override { return show(sync, flags); }
    HRESULT show(UINT sync, UINT flags)
    {
        if (sync > 4) return DXGI_ERROR_INVALID_CALL;
        if (flags & DXGI_PRESENT_TEST) return S_OK; // 真 Windows：只试一下，序号不往前走
        if (presents++ < 3) kgpu_trace("交换链 Present 第 %u 次 同步 %u 标志 %x", presents, sync, flags);
        // 每 600 帧往调用记录里记一行用了多久：量帧率不用另外的工具（没开调用记录时 kgpu_trace 什么都不做）
        if (presents % 600 == 0) {
            DWORD now = GetTickCount();
            if (frames_since) kgpu_trace("交换链 这 600 帧用了 %lu 毫秒（到第 %u 帧）", (unsigned long)(now - frames_since), presents);
            frames_since = now;
        }
        kgpu_fence_note("帧", queue, NULL, presents);
        struct kgpu_op_present op = {};
        op.head.op = KGPU_OP_PRESENT;
        op.head.bytes = sizeof op;
        op.window = surface;
        op.texture = buffers[index] ? buffers[index]->object : 0;
        op.sync = (flags & DXGI_PRESENT_ALLOW_TEARING) ? 0 : sync;
        if (surface && op.texture) {
            queue->wait_present(latency);
            EnterCriticalSection(&queue->lock);
            queue->submit((const uint8_t *)&op, sizeof op, true);
            LeaveCriticalSection(&queue->lock);
        }
        index = (index + 1) % desc.BufferCount;
        return device_hung ? DXGI_ERROR_DEVICE_REMOVED : S_OK;
    }
    HRESULT KGPU_HOOKED GetDesc1(DXGI_SWAP_CHAIN_DESC1 *out) override
    {
        if (!out) return E_INVALIDARG;
        *out = desc;
        return S_OK;
    }
    HRESULT KGPU_HOOKED GetDesc(DXGI_SWAP_CHAIN_DESC *out) override
    {
        if (!out) return E_INVALIDARG;
        memset(out, 0, sizeof *out);
        out->BufferDesc.Width = desc.Width;
        out->BufferDesc.Height = desc.Height;
        out->BufferDesc.Format = desc.Format;
        out->BufferDesc.Scaling = DXGI_MODE_SCALING_UNSPECIFIED;
        out->BufferDesc.RefreshRate.Denominator = 1; // 真 Windows（探针 swap_desc）：0/1
        out->SampleDesc = desc.SampleDesc;
        out->BufferUsage = desc.BufferUsage;
        out->BufferCount = desc.BufferCount;
        out->OutputWindow = window;
        out->Windowed = !fullscreen;
        out->SwapEffect = desc.SwapEffect;
        out->Flags = desc.Flags;
        return S_OK;
    }
    HRESULT KGPU_HOOKED GetHwnd(HWND *out) override
    {
        if (!out) return E_INVALIDARG;
        *out = window;
        return S_OK;
    }
    // 窗口所在的显示器（文档「IDXGISwapChain::GetContainingOutput」）：问工厂的第一块显卡，挑显示器和窗口所在的一样的那个
    HRESULT KGPU_HOOKED GetContainingOutput(IDXGIOutput **out) override { return containing(out); }
    HRESULT containing(IDXGIOutput **out)
    {
        if (!out) return E_INVALIDARG;
        *out = NULL;
        IDXGIAdapter *adapter = NULL;
        // 工厂是 DXMT 的（底座）就没有这个私话，走公开的问法
        HRESULT hr = factory->QueryInterface(KGPU_FIRST_ADAPTER, (void **)&adapter);
        IDXGIFactory *plain = NULL;
        if (FAILED(hr)) hr = factory->QueryInterface(IID_PPV_ARGS(&plain));
        if (plain) {
            hr = plain->EnumAdapters(0, &adapter);
            plain->Release();
        }
        HMONITOR monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        IDXGIOutput *first = NULL;
        for (UINT i = 0; SUCCEEDED(hr); i++) {
            IDXGIOutput *output = NULL;
            if (FAILED(adapter->EnumOutputs(i, &output))) break;
            DXGI_OUTPUT_DESC desc = {};
            output->GetDesc(&desc);
            if (desc.Monitor == monitor) {
                *out = output;
                break;
            }
            if (!first) first = output;
            else output->Release();
        }
        if (!*out && first) *out = first, first = NULL;
        if (first) first->Release();
        if (adapter) adapter->Release();
        return *out ? S_OK : DXGI_ERROR_NOT_FOUND;
    }
    HRESULT KGPU_HOOKED GetFullscreenState(BOOL *full, IDXGIOutput **output) override
    {
        if (full) *full = fullscreen;
        if (output) {
            *output = target;
            if (target) target->AddRef();
        }
        return S_OK;
    }
    // 窗口挪到哪、什么样子。窗口可能是别的线程的，那边说不定正等着这个线程：能不发消息就不发，挪位置的消息发了不等
    void place(const RECT &at, LONG style)
    {
        RECT now = {};
        GetWindowRect(window, &now);
        if (GetWindowLongW(window, GWL_STYLE) != style) SetWindowLongW(window, GWL_STYLE, style);
        else if (EqualRect(&now, &at)) return;
        const bool ours = GetWindowThreadProcessId(window, NULL) == GetCurrentThreadId();
        SetWindowPos(window, NULL, at.left, at.top, at.right - at.left, at.bottom - at.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | (ours ? 0 : SWP_ASYNCWINDOWPOS));
    }
    // 独占全屏（文档「IDXGISwapChain::SetFullscreenState」）：窗口去掉边框、盖满那个显示器，状态答全屏；切回来窗口回到原来的地方。
    // 不改显示器的分辨率：后备缓冲比屏幕小的，上屏时照样拉满（Metal 那一层做）。以前答没做，虚幻引擎就一直重试、再也不上屏（用户在游戏里选
    // 「Fullscreen」碰到的，v5-70）。FALSE 又给了显示器的，真 Windows 也答行（探针 swap_full_leave）
    HRESULT KGPU_HOOKED SetFullscreenState(BOOL full, IDXGIOutput *output) override
    {
        if (!full) {
            if (fullscreen) {
                fullscreen = false;
                if (target) target->Release(), target = NULL;
                place(home, home_style);
            }
            return S_OK;
        }
        if (output) output->AddRef();
        else {
            HRESULT hr = containing(&output);
            if (FAILED(hr)) return hr;
        }
        DXGI_OUTPUT_DESC where = {};
        HRESULT hr = output->GetDesc(&where);
        if (FAILED(hr)) {
            output->Release();
            return hr;
        }
        if (!fullscreen) {
            GetWindowRect(window, &home);
            home_style = GetWindowLongW(window, GWL_STYLE);
        }
        if (target) target->Release();
        target = output;
        fullscreen = true;
        place(where.DesktopCoordinates, (home_style & ~(LONG)WS_OVERLAPPEDWINDOW) | WS_POPUP);
        kgpu_trace("交换链 全屏 %ldx%ld", where.DesktopCoordinates.right - where.DesktopCoordinates.left, where.DesktopCoordinates.bottom - where.DesktopCoordinates.top);
        return S_OK;
    }
    // 窗口模式下把窗口改成客户区这么大，不挪地方（文档「IDXGISwapChain::ResizeTarget」；探针 swap_full_target）。全屏时是换显示器的分辨率：不换，理由同上
    HRESULT KGPU_HOOKED ResizeTarget(const DXGI_MODE_DESC *mode) override
    {
        if (!mode) return DXGI_ERROR_INVALID_CALL;
        if (fullscreen) return S_OK;
        RECT now = {}, size = { 0, 0, (LONG)mode->Width, (LONG)mode->Height };
        const LONG style = GetWindowLongW(window, GWL_STYLE);
        AdjustWindowRectEx(&size, style, GetMenu(window) != NULL, GetWindowLongW(window, GWL_EXSTYLE));
        GetWindowRect(window, &now);
        now.right = now.left + (size.right - size.left);
        now.bottom = now.top + (size.bottom - size.top);
        place(now, style);
        return S_OK;
    }
    // 还有谁拿着后备缓冲就不能改（真 Windows 答 DXGI_ERROR_INVALID_CALL）；放掉了按新的大小、格式重建，序号回到 0
    HRESULT KGPU_HOOKED ResizeBuffers(UINT count, UINT width, UINT height, DXGI_FORMAT format, UINT flags) override { return resize(count, width, height, format, flags); }
    HRESULT KGPU_HOOKED ResizeBuffers1(UINT count, UINT width, UINT height, DXGI_FORMAT format, UINT flags, const UINT *, IUnknown *const *) override
    {
        return resize(count, width, height, format, flags);
    }
    HRESULT resize(UINT count, UINT width, UINT height, DXGI_FORMAT format, UINT flags)
    {
        for (Resource *each : buffers)
            if (each && each->refs > 1) return DXGI_ERROR_INVALID_CALL;
        // 真 Windows（探针 swap_resize_count）：改大小时个数 1、sRGB 答 E_INVALIDARG（建的时候答 INVALID_CALL）；宽高给 0 也按现在的客户区
        if (count > DXGI_MAX_SWAP_CHAIN_BUFFERS || (count && count < 2)) return E_INVALIDARG;
        DXGI_SWAP_CHAIN_DESC1 next = desc;
        if (count) next.BufferCount = count;
        if (format != DXGI_FORMAT_UNKNOWN) next.Format = format;
        next.Width = width;
        next.Height = height;
        next.Flags = flags;
        fill_size(next.Width, next.Height);
        if (!format_allowed(next.Format)) return E_INVALIDARG;
        // 后备缓冲可能还在 GPU 上用（文档：程序得先等 GPU 做完，这里也等一下，免得放掉还在画的）
        queue->drain();
        kgpu_call(KGPU_WAIT_IDLE, NULL);
        drop_buffers();
        desc = next;
        HRESULT hr = make_buffers();
        kgpu_trace("交换链 ResizeBuffers %ux%u 格式 %u 缓冲 %u 答 %08lx", desc.Width, desc.Height, desc.Format, desc.BufferCount, hr);
        return hr;
    }
    // 帧延迟：等的对象一直是亮的（Present 的 nextDrawable 本来就按显示的快慢压着程序），延迟数照收照答
    HANDLE KGPU_HOOKED GetFrameLatencyWaitableObject() override
    {
        if (!(desc.Flags & DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT)) return NULL;
        if (!latency_event) latency_event = CreateEventW(NULL, TRUE, TRUE, NULL);
        HANDLE copy = NULL;
        DuplicateHandle(GetCurrentProcess(), latency_event, GetCurrentProcess(), &copy, 0, FALSE, DUPLICATE_SAME_ACCESS);
        return copy;
    }
    HRESULT KGPU_HOOKED SetMaximumFrameLatency(UINT n) override
    {
        if (!n || n > DXGI_MAX_SWAP_CHAIN_BUFFERS) return DXGI_ERROR_INVALID_CALL;
        latency = n;
        return S_OK;
    }
    HRESULT KGPU_HOOKED GetMaximumFrameLatency(UINT *n) override
    {
        if (!n) return DXGI_ERROR_INVALID_CALL;
        *n = latency;
        return S_OK;
    }
    // 交了几回，只试一下的不算（探针 swap_counts）
    HRESULT KGPU_HOOKED GetLastPresentCount(UINT *count) override
    {
        if (!count) return DXGI_ERROR_INVALID_CALL;
        *count = presents;
        return S_OK;
    }
    // 上一回什么时候上的屏：还没往回报。照文档答「断了、这一次的数不能用」，程序本来就要会处理（改显示模式以后都是这个）；真 Windows 的 CI 没接显示器，也是这个
    HRESULT KGPU_HOOKED GetFrameStatistics(DXGI_FRAME_STATISTICS *stats) override
    {
        if (!stats) return DXGI_ERROR_INVALID_CALL;
        *stats = {};
        return DXGI_ERROR_FRAME_STATISTICS_DISJOINT;
    }
    // 片子的亮度范围：只在 HDR 颜色空间下有用，我们还不报 HDR（CheckColorSpaceSupport），查过对不对就收下。答什么照探针 swap_hdr
    HRESULT KGPU_HOOKED SetHDRMetaData(DXGI_HDR_METADATA_TYPE type, UINT size, void *data) override
    {
        if (type == DXGI_HDR_METADATA_TYPE_NONE) return size ? E_INVALIDARG : S_OK;
        return type == DXGI_HDR_METADATA_TYPE_HDR10 && size == sizeof(DXGI_HDR_METADATA_HDR10) && data ? S_OK : E_INVALIDARG;
    }
    // 颜色空间：现在只交普通的 sRGB（G22、P709）
    HRESULT KGPU_HOOKED CheckColorSpaceSupport(DXGI_COLOR_SPACE_TYPE space, UINT *support) override
    {
        if (!support) return E_INVALIDARG;
        *support = space == DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 ? DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT : 0;
        return S_OK;
    }
    HRESULT KGPU_HOOKED SetColorSpace1(DXGI_COLOR_SPACE_TYPE space) override
    {
        return space == DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 ? S_OK : E_INVALIDARG;
    }
    static bool format_allowed(DXGI_FORMAT format) // 文档（翻转模型）：只有这四种，sRGB 的也不行（真 Windows 答 DXGI_ERROR_INVALID_CALL）
    {
        return format == DXGI_FORMAT_R8G8B8A8_UNORM || format == DXGI_FORMAT_B8G8R8A8_UNORM || format == DXGI_FORMAT_R10G10B10A2_UNORM ||
               format == DXGI_FORMAT_R16G16B16A16_FLOAT;
    }
};

#include "composed.h"

extern "C" HRESULT WINAPI KeainieCreateSwapChain(IUnknown *factory, IUnknown *owner, HWND window, const DXGI_SWAP_CHAIN_DESC1 *desc, IDXGISwapChain1 **out)
{
    if (!out) return DXGI_ERROR_INVALID_CALL;
    if (!window && owner && desc && factory) return compose(factory, owner, desc, out);
    *out = NULL;
    if (!owner || !window || !desc || !factory) return DXGI_ERROR_INVALID_CALL;
    // 真 Windows（探针 swap_rules）：给设备不给队列、缓冲少于 2 个、不是翻转模型、sRGB 格式都答 DXGI_ERROR_INVALID_CALL
    ID3D12CommandQueue *queue = NULL;
    if (FAILED(owner->QueryInterface(IID_PPV_ARGS(&queue)))) return DXGI_ERROR_INVALID_CALL;
    HRESULT hr = DXGI_ERROR_INVALID_CALL;
    if (desc->BufferCount >= 2 && desc->BufferCount <= DXGI_MAX_SWAP_CHAIN_BUFFERS && desc->SampleDesc.Count == 1 &&
        (desc->SwapEffect == DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL || desc->SwapEffect == DXGI_SWAP_EFFECT_FLIP_DISCARD) && SwapChain::format_allowed(desc->Format)) {
        hr = window_take(window) ? S_OK : E_ACCESSDENIED;
    }
    if (FAILED(hr)) {
        queue->Release();
        return hr;
    }
    SwapChain *chain = new (std::nothrow) SwapChain;
    if (!chain) {
        window_give_back(window);
        queue->Release();
        return E_OUTOFMEMORY;
    }
    chain->queue = static_cast<CommandQueue *>(queue); // 拿着这个引用
    chain->factory = factory;
    factory->AddRef();
    chain->window = window;
    chain->desc = *desc;
    chain->fill_size(chain->desc.Width, chain->desc.Height);
    struct kgpu_window_attach attach = { (uint64_t)(uintptr_t)window, 0 };
    if (kgpu_call(KGPU_WINDOW_ATTACH, &attach) >= 0) chain->surface = attach.window;
    kgpu_trace("建交换链 %ux%u 格式 %u 缓冲 %u 个，%s", chain->desc.Width, chain->desc.Height, chain->desc.Format, chain->desc.BufferCount,
               chain->surface ? "挂上了窗口" : "窗口挂不上，只在屏幕外转");
    hr = chain->make_buffers();
    if (SUCCEEDED(hr)) hr = chain->QueryInterface(__uuidof(IDXGISwapChain1), (void **)out);
    chain->Release();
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
    EnterCriticalSection(&device_lock);
    if (the_device && the_device->add_ref_if_alive()) {
        Device *device = the_device;
        LeaveCriticalSection(&device_lock);
        HRESULT hr = device->QueryInterface(iid, out);
        device->Release();
        return hr;
    }
    Device *device = new (std::nothrow) Device;
    if (device) the_device = device;
    LeaveCriticalSection(&device_lock);
    if (!device) return E_OUTOFMEMORY;
    device->info = info;
    static HANDLE created; // 一直开着，进程退出才关
    if (!created) {
        wchar_t name[64];
        kgpu_device_event_name(name, 64);
        created = CreateEventW(NULL, TRUE, TRUE, name);
    }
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
NOT_DONE_EXPORT(D3D12EnableExperimentalFeatures, (UINT, const IID *, void *, UINT *))
// ---- 根签名序列化 ----
// 摆法照真 Windows 序列化出来的字节（tools/d3d12-probe/answers 的 rootsig_*，三种都逐字节对过）：
// DXBC 容器只有一段 RTS0；RTS0 开头 24 字节 [版本（1 是 1.0，2 是 1.1）, 参数个数, 参数表的位置, 静态采样器个数, 采样器的位置, flags]，
// 接着每个参数 12 字节 [种类, 给哪个着色器看, 内容的位置]，然后按参数次序放内容：描述符表 [范围个数, 范围的位置] 后面紧跟它的范围
// （1.0 一个 20 字节：种类、个数、起始寄存器、空间、表内偏移；1.1 在空间后面多一个 flags，24 字节），
// 根常量 [寄存器, 空间, 几个 32 位数]，根描述符 [寄存器, 空间]（1.1 多 flags），最后是静态采样器，每个就是 D3D12_STATIC_SAMPLER_DESC 原样 52 字节。
// 位置都从 RTS0 内容的开头算。
struct Writer {
    uint8_t *data = NULL;
    size_t used = 0, room = 0;
    bool failed = false;
    ~Writer() { HeapFree(GetProcessHeap(), 0, data); }
    size_t put(uint32_t value)
    {
        if (used + 4 > room) {
            size_t bigger = room ? room * 2 : 256;
            void *moved = data ? HeapReAlloc(GetProcessHeap(), 0, data, bigger) : HeapAlloc(GetProcessHeap(), 0, bigger);
            if (!moved) {
                failed = true;
                return used;
            }
            data = (uint8_t *)moved;
            room = bigger;
        }
        memcpy(data + used, &value, 4);
        used += 4;
        return used - 4;
    }
    void set(size_t at, uint32_t value)
    {
        if (!failed) memcpy(data + at, &value, 4);
    }
};

// 两个版本的描述共用一个写法：Desc 是 D3D12_ROOT_SIGNATURE_DESC 或 _DESC1
template <class Desc> static HRESULT serialize_root(const Desc &desc, uint32_t version, ID3DBlob **out)
{
    if (!out) return E_INVALIDARG;
    *out = NULL;
    if ((desc.NumParameters && !desc.pParameters) || (desc.NumStaticSamplers && !desc.pStaticSamplers)) return E_INVALIDARG;
    Writer w;
    w.put(version);
    w.put(desc.NumParameters);
    w.put(24);
    w.put(desc.NumStaticSamplers);
    size_t samplers_at = w.put(0);
    w.put(desc.Flags);
    size_t headers = w.used;
    for (UINT i = 0; i < desc.NumParameters; i++) {
        w.put(desc.pParameters[i].ParameterType);
        w.put(desc.pParameters[i].ShaderVisibility);
        w.put(0);
    }
    for (UINT i = 0; i < desc.NumParameters; i++) {
        const auto &p = desc.pParameters[i];
        w.set(headers + 12 * i + 8, (uint32_t)w.used);
        switch (p.ParameterType) {
        case D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE: {
            if (p.DescriptorTable.NumDescriptorRanges && !p.DescriptorTable.pDescriptorRanges) return E_INVALIDARG;
            w.put(p.DescriptorTable.NumDescriptorRanges);
            w.put((uint32_t)w.used + 4);
            for (UINT k = 0; k < p.DescriptorTable.NumDescriptorRanges; k++) {
                const auto &r = p.DescriptorTable.pDescriptorRanges[k];
                w.put(r.RangeType);
                w.put(r.NumDescriptors);
                w.put(r.BaseShaderRegister);
                w.put(r.RegisterSpace);
                if constexpr (std::is_same_v<std::decay_t<decltype(r)>, D3D12_DESCRIPTOR_RANGE1>) w.put(r.Flags);
                w.put(r.OffsetInDescriptorsFromTableStart);
            }
            break;
        }
        case D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS:
            w.put(p.Constants.ShaderRegister);
            w.put(p.Constants.RegisterSpace);
            w.put(p.Constants.Num32BitValues);
            break;
        case D3D12_ROOT_PARAMETER_TYPE_CBV:
        case D3D12_ROOT_PARAMETER_TYPE_SRV:
        case D3D12_ROOT_PARAMETER_TYPE_UAV:
            w.put(p.Descriptor.ShaderRegister);
            w.put(p.Descriptor.RegisterSpace);
            if constexpr (std::is_same_v<std::decay_t<decltype(p)>, D3D12_ROOT_PARAMETER1>) w.put(p.Descriptor.Flags);
            break;
        default: return E_INVALIDARG;
        }
    }
    w.set(samplers_at, (uint32_t)w.used);
    for (UINT i = 0; i < desc.NumStaticSamplers; i++) {
        uint32_t words[13];
        static_assert(sizeof(D3D12_STATIC_SAMPLER_DESC) == sizeof words, "静态采样器原样 52 字节");
        memcpy(words, &desc.pStaticSamplers[i], sizeof words);
        for (uint32_t word : words) w.put(word);
    }
    if (w.failed) return E_OUTOFMEMORY;
    // 容器：头 32 字节、一个段偏移、段头 8 字节，再是 RTS0 的内容
    SIZE_T total = 32 + 4 + 8 + w.used;
    Blob *blob = Blob::make(total);
    if (!blob) return E_OUTOFMEMORY;
    uint8_t *file = (uint8_t *)blob->data;
    uint32_t header[] = { 1, (uint32_t)total, 1, 36 };
    memcpy(file, "DXBC", 4);
    memcpy(file + 20, header, sizeof header);
    memcpy(file + 36, "RTS0", 4);
    uint32_t part_size = (uint32_t)w.used;
    memcpy(file + 40, &part_size, 4);
    memcpy(file + 44, w.data, w.used);
    dxbc::seal(file, total);
    *out = blob;
    return S_OK;
}

extern "C" HRESULT WINAPI D3D12SerializeRootSignature(const D3D12_ROOT_SIGNATURE_DESC *desc, D3D_ROOT_SIGNATURE_VERSION version, ID3DBlob **blob,
                                                      ID3DBlob **errors)
{
    if (errors) *errors = NULL;
    if (!desc || version != D3D_ROOT_SIGNATURE_VERSION_1_0) {
        if (blob) *blob = NULL;
        return E_INVALIDARG;
    }
    return serialize_root(*desc, 1, blob);
}

extern "C" HRESULT WINAPI D3D12SerializeVersionedRootSignature(const D3D12_VERSIONED_ROOT_SIGNATURE_DESC *desc, ID3DBlob **blob, ID3DBlob **errors)
{
    if (errors) *errors = NULL;
    if (!desc) return E_INVALIDARG;
    if (desc->Version == D3D_ROOT_SIGNATURE_VERSION_1_0) return serialize_root(desc->Desc_1_0, 1, blob);
    if (desc->Version == D3D_ROOT_SIGNATURE_VERSION_1_1) return serialize_root(desc->Desc_1_1, 2, blob);
    if (blob) *blob = NULL;
    return E_INVALIDARG;
}

// ---- 反过来：把序列化的根签名读回描述 ----
// 文档「D3D12CreateRootSignatureDeserializer」「D3D12CreateVersionedRootSignatureDeserializer」。1.0、1.1 两种样子建的时候就都备好，
// 要哪个给哪个的地址，活到对象没了。字节是程序给的，可能是坏的：每个位置、每个个数用之前都查
struct RootText {
    D3D12_VERSIONED_ROOT_SIGNATURE_DESC old_one = {}, new_one = {};
    uint32_t version = 0;
    void *memory = NULL;
    ~RootText() { HeapFree(GetProcessHeap(), 0, memory); }
    HRESULT read(const void *bytecode, SIZE_T size)
    {
        const uint8_t *file = (const uint8_t *)bytecode, *part;
        if (!file || size < 32) return E_INVALIDARG;
        const uint32_t whole = dxbc::u32(file + 24);
        uint32_t bytes, check[4];
        // 只在校验和盖住的那一段里找
        if (whole < 32 || whole > size || !dxbc::find(bytecode, whole, "RTS0", part, bytes) || bytes < 24) return E_INVALIDARG;
        // 真 Windows 建根签名不查校验和，这里查（探针 root_back_bad）
        dxbc::digest(file, whole, check);
        if (memcmp(check, file + 4, sizeof check)) return E_INVALIDARG;
        version = dxbc::u32(part);
        const uint32_t params = dxbc::u32(part + 4), table = dxbc::u32(part + 8), samplers = dxbc::u32(part + 12), samplers_at = dxbc::u32(part + 16);
        const D3D12_ROOT_SIGNATURE_FLAGS flags = (D3D12_ROOT_SIGNATURE_FLAGS)dxbc::u32(part + 20);
        if (version != 1 && version != 2) return E_INVALIDARG;
        const auto inside = [&](uint64_t at, uint64_t count, uint64_t each) { return at <= bytes && count * each <= bytes - at; };
        const uint32_t range_bytes = version == 1 ? 20 : 24;
        if (!inside(table, params, 12) || !inside(samplers_at, samplers, sizeof(D3D12_STATIC_SAMPLER_DESC))) return E_INVALIDARG;
        uint64_t ranges = 0;
        for (uint32_t i = 0; i < params; i++) {
            const uint8_t *p = part + table + 12 * i;
            const uint32_t kind = dxbc::u32(p), at = dxbc::u32(p + 8);
            const bool descriptor = kind == D3D12_ROOT_PARAMETER_TYPE_CBV || kind == D3D12_ROOT_PARAMETER_TYPE_SRV || kind == D3D12_ROOT_PARAMETER_TYPE_UAV;
            if (kind == D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE) {
                if (!inside(at, 1, 8) || !inside(dxbc::u32(part + at + 4), dxbc::u32(part + at), range_bytes)) return E_INVALIDARG;
                ranges += dxbc::u32(part + at);
            } else if (!(kind == D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS || descriptor) || !inside(at, 1, descriptor && version == 1 ? 8 : 12)) {
                return E_INVALIDARG;
            }
        }
        // 好的里头每个范围各占各的地方；几千张表都指着同一堆范围的是坏的，照着分内存能分出几个 GB
        if (ranges > bytes / range_bytes) return E_INVALIDARG;
        const SIZE_T sizes[] = { params * sizeof(D3D12_ROOT_PARAMETER), params * sizeof(D3D12_ROOT_PARAMETER1), samplers * sizeof(D3D12_STATIC_SAMPLER_DESC), (SIZE_T)ranges * sizeof(D3D12_DESCRIPTOR_RANGE), (SIZE_T)ranges * sizeof(D3D12_DESCRIPTOR_RANGE1) };
        SIZE_T total = 1;
        for (SIZE_T each : sizes) total += (each + 15) & ~(SIZE_T)15;
        memory = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, total);
        if (!memory) return E_OUTOFMEMORY;
        uint8_t *next = (uint8_t *)memory;
        const auto carve = [&](SIZE_T each) { uint8_t *at = next; next += (each + 15) & ~(SIZE_T)15; return (void *)at; };
        D3D12_ROOT_PARAMETER *p0 = (D3D12_ROOT_PARAMETER *)carve(sizes[0]);
        D3D12_ROOT_PARAMETER1 *p1 = (D3D12_ROOT_PARAMETER1 *)carve(sizes[1]);
        D3D12_STATIC_SAMPLER_DESC *s = (D3D12_STATIC_SAMPLER_DESC *)carve(sizes[2]);
        D3D12_DESCRIPTOR_RANGE *r0 = (D3D12_DESCRIPTOR_RANGE *)carve(sizes[3]);
        D3D12_DESCRIPTOR_RANGE1 *r1 = (D3D12_DESCRIPTOR_RANGE1 *)carve(sizes[4]);
        memcpy(s, part + samplers_at, sizes[2]);
        old_one.Version = D3D_ROOT_SIGNATURE_VERSION_1_0;
        old_one.Desc_1_0 = { params, params ? p0 : NULL, samplers, samplers ? s : NULL, flags };
        new_one.Version = D3D_ROOT_SIGNATURE_VERSION_1_1;
        new_one.Desc_1_1 = { params, params ? p1 : NULL, samplers, samplers ? s : NULL, flags };
        for (uint32_t i = 0; i < params; i++, p0++, p1++) {
            const uint8_t *p = part + table + 12 * i, *body = part + dxbc::u32(p + 8);
            p0->ParameterType = p1->ParameterType = (D3D12_ROOT_PARAMETER_TYPE)dxbc::u32(p);
            p0->ShaderVisibility = p1->ShaderVisibility = (D3D12_SHADER_VISIBILITY)dxbc::u32(p + 4);
            if (p0->ParameterType == D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE) {
                const uint32_t many = dxbc::u32(body);
                const uint8_t *r = part + dxbc::u32(body + 4);
                p0->DescriptorTable = { many, r0 }, p1->DescriptorTable = { many, r1 };
                for (uint32_t k = 0; k < many; k++, r += range_bytes, r0++, r1++) {
                    const D3D12_DESCRIPTOR_RANGE_TYPE type = (D3D12_DESCRIPTOR_RANGE_TYPE)dxbc::u32(r);
                    // 1.0 没有标志，转成 1.1 时写最松的：描述符随时会换、数据随时会改；采样器没有数据这一说（探针 root_back_as_11_v10）
                    const uint32_t loose = D3D12_DESCRIPTOR_RANGE_FLAG_DESCRIPTORS_VOLATILE | (type == D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER ? 0u : (uint32_t)D3D12_DESCRIPTOR_RANGE_FLAG_DATA_VOLATILE);
                    *r0 = { type, dxbc::u32(r + 4), dxbc::u32(r + 8), dxbc::u32(r + 12), dxbc::u32(r + range_bytes - 4) };
                    *r1 = { type, r0->NumDescriptors, r0->BaseShaderRegister, r0->RegisterSpace, (D3D12_DESCRIPTOR_RANGE_FLAGS)(version == 1 ? loose : dxbc::u32(r + 16)), r0->OffsetInDescriptorsFromTableStart };
                }
            } else if (p0->ParameterType == D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS) {
                p0->Constants = p1->Constants = { dxbc::u32(body), dxbc::u32(body + 4), dxbc::u32(body + 8) };
            } else {
                p0->Descriptor = { dxbc::u32(body), dxbc::u32(body + 4) };
                p1->Descriptor = { dxbc::u32(body), dxbc::u32(body + 4), version == 1 ? D3D12_ROOT_DESCRIPTOR_FLAG_DATA_VOLATILE : (D3D12_ROOT_DESCRIPTOR_FLAGS)dxbc::u32(body + 8) };
            }
        }
        return S_OK;
    }
};
struct RootReader final : Com<Stub_ID3D12RootSignatureDeserializer> {
    RootText text;
    bool is(REFIID iid) override { return one_of<ID3D12RootSignatureDeserializer>(iid); }
    const D3D12_ROOT_SIGNATURE_DESC *__stdcall GetRootSignatureDesc() override { return &text.old_one.Desc_1_0; }
};
struct RootReaderVersioned final : Com<Stub_ID3D12VersionedRootSignatureDeserializer> {
    RootText text;
    bool is(REFIID iid) override { return one_of<ID3D12VersionedRootSignatureDeserializer>(iid); }
    HRESULT __stdcall GetRootSignatureDescAtVersion(D3D_ROOT_SIGNATURE_VERSION version, const D3D12_VERSIONED_ROOT_SIGNATURE_DESC **out) override
    {
        if (!out) return E_INVALIDARG;
        if (version != D3D_ROOT_SIGNATURE_VERSION_1_0 && version != D3D_ROOT_SIGNATURE_VERSION_1_1) return E_FAIL; // 不动 *out（探针 root_back_as_9）
        *out = version == D3D_ROOT_SIGNATURE_VERSION_1_0 ? &text.old_one : &text.new_one;
        return S_OK;
    }
    const D3D12_VERSIONED_ROOT_SIGNATURE_DESC *__stdcall GetUnconvertedRootSignatureDesc() override { return text.version == 1 ? &text.old_one : &text.new_one; }
};
// 只认自己那一个接口，连 IUnknown 都不给（探针 root_back_bad）
template <class Reader, class Interface> static HRESULT read_root(const void *bytecode, SIZE_T size, REFIID iid, void **out)
{
    if (!out) return E_INVALIDARG;
    *out = NULL;
    Reader *reader = new (std::nothrow) Reader;
    if (!reader) return E_OUTOFMEMORY;
    HRESULT hr = reader->text.read(bytecode, size);
    if (SUCCEEDED(hr)) hr = IsEqualGUID(iid, __uuidof(Interface)) ? reader->QueryInterface(iid, out) : E_NOINTERFACE;
    reader->Release();
    return hr;
}
extern "C" HRESULT WINAPI D3D12CreateRootSignatureDeserializer(LPCVOID bytecode, SIZE_T size, REFIID iid, void **out)
{
    return read_root<RootReader, ID3D12RootSignatureDeserializer>(bytecode, size, iid, out);
}
extern "C" HRESULT WINAPI D3D12CreateVersionedRootSignatureDeserializer(LPCVOID bytecode, SIZE_T size, REFIID iid, void **out)
{
    return read_root<RootReaderVersioned, ID3D12VersionedRootSignatureDeserializer>(bytecode, size, iid, out);
}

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
