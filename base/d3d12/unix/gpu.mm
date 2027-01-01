// SPDX-License-Identifier: MIT
// Keainie 自己写的 D3D12 → Metal，Mac 那一半（约定见 ../kgpu.h）。只用 Metal 的公开接口（<Metal/Metal.h>）。
// 编成 dxgi.so、d3d12.so 两份（同一份代码），放在 dll 旁边的 <处理器>-unix 里；dll 照 Wine 的 unix 库那套办法过桥：
// 表 __wine_unix_call_funcs 里第几项就是 kgpu_call 的第几个，每项 `NTSTATUS (*)(void *)`。
// Objective-C++：着色器翻译（../dxil，C++）直接在这里调。
#include <crt_externs.h>
#include <objc/message.h>
#include <os/lock.h>
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#import <QuartzCore/CAMetalLayer.h>
#import <IOSurface/IOSurfaceRef.h>
#include <dlfcn.h>
#import <objc/runtime.h>
#include "../kgpu.h"
#include "../dxil/dxil.h"
#include <array>
#include <atomic>
#include <condition_variable>
#include <deque>
#include <functional>
#include <map>
#include <memory>
#include <thread>
#include <unordered_map>
#include <unordered_set>
#include <mutex>
#include <shared_mutex>
#include <pthread.h>
#include <set>
#include <strings.h>
#include <sys/stat.h>
#include <sys/sysctl.h>
#include <sys/time.h>

#define STATUS_SUCCESS 0u
#define STATUS_INVALID_PARAMETER 0xC000000Du
#define STATUS_NO_MEMORY 0xC0000017u
#define STATUS_NOT_SUPPORTED 0xC00000BBu

static id<MTLDevice> device(void)
{
    static id<MTLDevice> one;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        one = MTLCreateSystemDefaultDevice();
        // 开着哪些诊断开关，日志里说一声。它们会换掉平常的做法：开游戏的脚本里忘了一个 LATER_PIPELINES，十来局量的都不是平常那条路（手册 v5-72）
        for (char **one_set = *_NSGetEnviron(); one_set && *one_set; one_set++)
            if (!strncmp(*one_set, "KEAINIE_D3D12_", 14)) fprintf(stderr, "keainie-d3d12: 开着的开关 %s\n", *one_set + 14);
    });
    return one;
}

static MTLCompileOptions *compile_options(unsigned version, bool keeps_nan = false); // 在 store.h：存盘的名字要算上它

static id<MTLCommandQueue> queue(void)
{
    static id<MTLCommandQueue> one;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ one = [device() newCommandQueueWithMaxCommandBufferCount:512]; }); // 默认 64：大游戏一帧一百多个，排两帧就堵住交命令的线程
    return one;
}

// 命令缓冲按交的先后编号。编号和在队列里占位置（enqueue）在 commit_lock 里一起做，号码的先后就是 GPU 上的先后；
// 编好、真的交出去可以晚一些、先后也可以乱（几条列表同时编，见 execute）：交出去的记进 gone，sent_to 只连续往前走。
// 一个做完（连同 CPU 上解析时间戳）就记进 finished，done 只连续往前走：done 是 n 说明 1..n 都做完了
static std::mutex commit_lock;
static uint64_t committed;
static std::mutex done_lock;
static std::condition_variable done_changed;
static uint64_t done, sent_to;
static std::set<uint64_t> finished, gone;

// 描述符能指到的对象（纹理和它的视图、缓冲、采样器）：建了登记，放掉时先除名。D3D12 许描述符堆里留着已经放掉的资源的旧格子，
// 只要着色器这一回不去读（探针 freed_ 四行，真 Windows 照样算）；引擎换关卡时大批放资源，旧格子没人清。
// 所以从描述符里拿对象一律问这张表，除了名的当没给（换全 0 的替身），不去碰那个地址（v5-69 以前直接拿来用，访问越界）
static FILE *submit_log(void);
enum class Alive : uint8_t { TEXTURE, BUFFER, SAMPLER };
// 读得极多、改得很少的表用的锁：一条线程读的时候只锁自己那一格，改的人把每一格都锁上。编命令列表的几条线程绑每个资源都要查表，
// 共用一把锁时每次绑从 2.8 微秒涨到 8.2 微秒，四条线程一起编反而比一条还慢（v5-90，影之刃零的战斗里量的）
class ReadersLock {
    struct alignas(128) Slot { os_unfair_lock lock = OS_UNFAIR_LOCK_INIT; }; // 各占各的缓存行
    Slot slots[16];
    static unsigned mine()
    {
        static std::atomic<unsigned> next;
        static thread_local const unsigned slot = next++ % 16;
        return slot;
    }

  public:
    void lock_shared() { os_unfair_lock_lock(&slots[mine()].lock); }
    void unlock_shared() { os_unfair_lock_unlock(&slots[mine()].lock); }
    void lock() { for (Slot &one : slots) os_unfair_lock_lock(&one.lock); }
    void unlock() { for (Slot &one : slots) os_unfair_lock_unlock(&one.lock); }
};
struct Known {
    Alive kind;
    void *views; // 缓冲的类型视图那个单子（KeainieTypedViews，缓冲自己拿着），还没有就是空的。系统取附在对象上的东西也是一把全进程的锁
};
static ReadersLock alive_lock;
static std::unordered_map<uint64_t, Known> alive;
static uint64_t enlist(id object, Alive kind)
{
    const uint64_t handle = (uint64_t)(uintptr_t)(__bridge void *)object;
    std::lock_guard<ReadersLock> hold(alive_lock);
    alive[handle] = { kind, nullptr };
    return handle;
}
static void remember_views(id object, void *views)
{
    std::lock_guard<ReadersLock> hold(alive_lock);
    auto at = alive.find((uint64_t)(uintptr_t)(__bridge void *)object);
    if (at != alive.end()) at->second.views = views;
}
static void strike(id object)
{
    std::lock_guard<ReadersLock> hold(alive_lock);
    alive.erase((uint64_t)(uintptr_t)(__bridge void *)object);
}
static id from_descriptor(uint64_t handle, Alive kind, void **views = nullptr)
{
    id object = nil;
    {
        std::shared_lock<ReadersLock> hold(alive_lock);
        auto at = alive.find(handle);
        if (at != alive.end() && at->second.kind == kind) {
            object = (__bridge id)(void *)(uintptr_t)handle; // 锁里就拿住：别的线程正要放也等得到
            if (views) *views = at->second.views;
        }
    }
    static std::atomic<unsigned> stale;
    if (!object && handle && stale < 40)
        if (FILE *file = submit_log()) { // 诊断：头 40 回记下来
            stale++;
            fprintf(file, "旧格子 %s已经放掉了\n", kind == Alive::TEXTURE ? "纹理" : kind == Alive::BUFFER ? "缓冲" : "采样器");
        }
    return object;
}

static uint64_t give(id object) { return (uint64_t)(uintptr_t)(__bridge_retained void *)object; }
static uint64_t give(id object, Alive kind)
{
    enlist(object, kind);
    return give(object);
}

// 常驻：D3D12 的资源建了就常驻（除非程序 Evict），着色器也可以不经绑定、从描述符堆里按下标直接摸到任何一个（无绑定）。
// Metal 只替绑上的资源管常驻，所以建的缓冲、纹理、堆、视图都进一个常驻集合，挂在队列上；改过的在下一次交命令前生效
static std::mutex resident_lock;
static bool resident_dirty;
static id<MTLResidencySet> resident_set(void)
{
    static id<MTLResidencySet> set;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        MTLResidencySetDescriptor *desc = [MTLResidencySetDescriptor new];
        desc.initialCapacity = 4096;
        NSError *error = nil;
        set = [device() newResidencySetWithDescriptor:desc error:&error];
        if (set) [queue() addResidencySet:set];
    });
    return set;
}
static void resident(id<MTLAllocation> allocation)
{
    if (!allocation) return;
    std::lock_guard<std::mutex> hold(resident_lock);
    [resident_set() addAllocation:allocation];
    resident_dirty = true;
}
static void not_resident(id<MTLAllocation> allocation)
{
    if (!allocation) return;
    std::lock_guard<std::mutex> hold(resident_lock);
    [resident_set() removeAllocation:allocation];
    resident_dirty = true;
}
static size_t resident_count(void)
{
    std::lock_guard<std::mutex> hold(resident_lock);
    return (size_t)resident_set().allocationCount;
}
static void resident_commit(void)
{
    std::lock_guard<std::mutex> hold(resident_lock);
    if (!resident_dirty) return;
    [resident_set() commit];
    resident_dirty = false;
}
static id borrow(uint64_t handle) { return (__bridge id)(void *)(uintptr_t)handle; }

// GPU 虚拟地址 → 缓冲：D3D12 的顶点缓冲、常量缓冲都按地址给，这里认回是哪个缓冲、偏多少
struct Range {
    uint64_t bytes;
    void *buffer; // 不持有：缓冲放掉时从表里拿掉
};
static std::map<uint64_t, Range> by_address; // 单独建的缓冲：各占各的地址，不会叠
// 放在堆里的缓冲可以叠着放（几个大小不同的从同一处起，或者小的在大的中间），一个地址认不出是哪一个；反正指的是同一块内存，
// 所以按堆认：每个堆建一个从头盖到尾的缓冲，堆里哪个地址都用它。以前按缓冲记，后建的小缓冲把大的顶掉，
// 大的后半截就找不到了（v5-68，探针 overlap_*；影之刃零关卡里九万多条顶点缓冲这样读成 0）
struct HeapRange {
    uint64_t bytes;
    id<MTLBuffer> whole;
    void *heap; // 不持有：堆放掉时从表里拿掉
};
static std::map<uint64_t, HeapRange> heaps_by_address;
static ReadersLock address_lock;

static id<MTLBuffer> find_range(uint64_t address, uint64_t &first, uint64_t &bytes) // 连同它从哪起、多长
{
    std::shared_lock<ReadersLock> hold(address_lock);
    auto in = heaps_by_address.upper_bound(address);
    if (in != heaps_by_address.begin() && address - (--in)->first < in->second.bytes) {
        first = in->first;
        bytes = in->second.bytes;
        return in->second.whole;
    }
    auto at = by_address.upper_bound(address);
    if (at == by_address.begin()) return nil;
    --at;
    if (address - at->first >= at->second.bytes) return nil;
    first = at->first;
    bytes = at->second.bytes;
    return (__bridge id<MTLBuffer>)at->second.buffer;
}

// 64 位纹理原子（只有取大、取小）从苹果第 8 代显卡起才有，M1 那一代没有（公开的 Metal Feature Set Tables）
static bool wide_texture_atomics() { return [device() supportsFamily:MTLGPUFamilyApple8]; }
static kdxil::Options shader_options()
{
    kdxil::Options options;
    options.wide_texture_atomics = wide_texture_atomics();
    static const bool levels = device().supportsQueryTextureLOD;
    options.level_queries = levels;
    return options;
}

static unsigned device_info(void *raw)
{
    struct kgpu_device_info *info = (struct kgpu_device_info *)raw;
    memset(info, 0, sizeof *info);
    id<MTLDevice> dev = device();
    if (!dev) return STATUS_SUCCESS;
    info->found = 1;
    NSString *name = dev.name;
    NSUInteger length = MIN(name.length, (NSUInteger)127);
    [name getCharacters:(unichar *)info->name range:NSMakeRange(0, length)];
    info->recommended_bytes = dev.recommendedMaxWorkingSetSize;
    info->registry_id = dev.registryID;
    info->unified_memory = dev.hasUnifiedMemory;
    info->argument_buffers = (uint32_t)dev.argumentBuffersSupport;
    info->allocated_bytes = dev.currentAllocatedSize;
    info->read_write_textures = (uint32_t)dev.readWriteTextureSupport;
    info->wide_texture_atomics = wide_texture_atomics();
    for (uint32_t n = 1; n < 32; n++)
        if ([dev supportsTextureSampleCount:n]) info->sample_counts |= 1u << n;

    // 一个 SIMD 组几个线程：Metal 没有设备级的属性，建一个最小的计算管线问它（只问一次）
    static uint32_t width;
    static std::once_flag once;
    std::call_once(once, [dev] {
        NSError *error = nil;
        id<MTLLibrary> library = [dev newLibraryWithSource:@"kernel void keainie_width() {}" options:compile_options(31) error:&error];
        id<MTLFunction> function = [library newFunctionWithName:@"keainie_width"];
        id<MTLComputePipelineState> state = function ? [dev newComputePipelineStateWithFunction:function error:&error] : nil;
        width = state ? (uint32_t)state.threadExecutionWidth : 0;
    });
    info->simd_width = width;
    return STATUS_SUCCESS;
}

// DXGI_FORMAT 的数 → Metal 的像素格式、哪一类（表在 ../formats.h，两半共用）
static MTLPixelFormat pixel_format(uint32_t dxgi)
{
    switch (dxgi) {
#define F(number, name, bytes, block, metal, kind) \
    case number: return MTLPixelFormat##metal;
#include "../formats.h"
#undef F
    default: return MTLPixelFormatInvalid;
    }
}

// 着色器能在上面做原子的纹理（D3D12 的 InterlockedXxx 只在 32 位整数格式上，64 位的是 RG32Uint 当 ulong）要带 ShaderAtomic 用途（macOS 14 起）
static MTLTextureUsage atomic_usage(MTLPixelFormat format)
{
    if (format != MTLPixelFormatR32Uint && format != MTLPixelFormatR32Sint && format != MTLPixelFormatRG32Uint) return 0;
    if (format == MTLPixelFormatRG32Uint && !wide_texture_atomics()) return 0; // 显卡没有的用途一写上，建纹理时 Metal 会把整个程序停掉
    if (@available(macOS 14.0, *)) return MTLTextureUsageShaderAtomic;
    return 0;
}

// 一格（不压缩的一个像素、压缩的一个 4x4 块）几个字节、几个像素宽。带模板的和认不得的答假
static bool texel_shape(MTLPixelFormat format, uint32_t &bytes, uint32_t &block)
{
    if (format == MTLPixelFormatDepth32Float || format == MTLPixelFormatDepth16Unorm) { // 只有深度：一个像素就是那几个字节
        bytes = format == MTLPixelFormatDepth32Float ? 4 : 2;
        block = 1;
        return true;
    }
    static const struct {
        MTLPixelFormat format;
        uint32_t bytes, block;
        int kind;
    } known[] = {
#define F(number, name, bytes, block, metal, kind) { MTLPixelFormat##metal, bytes, block, kind },
#include "../formats.h"
#undef F
    };
    for (const auto &one : known)
        if (one.format == format && one.kind != KGPU_FORMAT_DEPTH && one.bytes) {
            bytes = one.bytes;
            block = one.block;
            return true;
        }
    return false;
}

static uint32_t format_bytes(uint32_t dxgi)
{
    switch (dxgi) {
#define F(number, name, bytes, block, metal, kind) \
    case number: return block == 1 ? bytes : 0;
#include "../formats.h"
#undef F
    default: return 0;
    }
}

static int format_kind(uint32_t dxgi)
{
    switch (dxgi) {
#define F(number, name, bytes, block, metal, kind) \
    case number: return kind;
#include "../formats.h"
#undef F
    default: return -1;
    }
}

// 深度模板的格式：D3D12 的深度格式，以及建深度纹理时常用的无类型格式（程序要同一张纹理既当深度又给着色器读时这样建）。
// Metal 在苹果芯片上没有 24 位深度加 8 位模板，D24S8 用 32 位浮点深度加 8 位模板（深度只会更准）
static MTLPixelFormat depth_format(uint32_t dxgi)
{
    switch (dxgi) {
    case 40: // D32_FLOAT
    case 39: // R32_TYPELESS
        return MTLPixelFormatDepth32Float;
    case 20: // D32_FLOAT_S8X24_UINT
    case 19: // R32G8X24_TYPELESS
    case 45: // D24_UNORM_S8_UINT
    case 44: // R24G8_TYPELESS
    case 21: case 22: case 46: case 47: // 这两族里平时只当视图格式的四种，拿来建深度缓冲也行（探针 deep_create_）
        return MTLPixelFormatDepth32Float_Stencil8;
    case 55: // D16_UNORM
    case 53: // R16_TYPELESS
        return MTLPixelFormatDepth16Unorm;
    default: return MTLPixelFormatInvalid;
    }
}
static bool has_stencil(MTLPixelFormat format) { return format == MTLPixelFormatDepth32Float_Stencil8; }

// 顶点属性的格式和一个占几个字节（同一份公开文档）
static MTLVertexFormat vertex_format(uint32_t dxgi, uint32_t &bytes)
{
    struct One {
        uint32_t dxgi;
        MTLVertexFormat format;
        uint32_t bytes;
    };
    static const One table[] = {
        { 2, MTLVertexFormatFloat4, 16 },  { 3, MTLVertexFormatUInt4, 16 },  { 4, MTLVertexFormatInt4, 16 },
        { 6, MTLVertexFormatFloat3, 12 },  { 7, MTLVertexFormatUInt3, 12 },  { 8, MTLVertexFormatInt3, 12 },
        { 10, MTLVertexFormatHalf4, 8 },   { 11, MTLVertexFormatUShort4Normalized, 8 }, { 12, MTLVertexFormatUShort4, 8 },
        { 13, MTLVertexFormatShort4Normalized, 8 }, { 14, MTLVertexFormatShort4, 8 },
        { 16, MTLVertexFormatFloat2, 8 },  { 17, MTLVertexFormatUInt2, 8 },  { 18, MTLVertexFormatInt2, 8 },
        { 24, MTLVertexFormatUInt1010102Normalized, 4 }, { 26, MTLVertexFormatFloatRG11B10, 4 },
        { 28, MTLVertexFormatUChar4Normalized, 4 }, { 30, MTLVertexFormatUChar4, 4 }, { 31, MTLVertexFormatChar4Normalized, 4 },
        { 32, MTLVertexFormatChar4, 4 },
        { 34, MTLVertexFormatHalf2, 4 },   { 35, MTLVertexFormatUShort2Normalized, 4 }, { 36, MTLVertexFormatUShort2, 4 },
        { 37, MTLVertexFormatShort2Normalized, 4 }, { 38, MTLVertexFormatShort2, 4 },
        { 41, MTLVertexFormatFloat, 4 },   { 42, MTLVertexFormatUInt, 4 },   { 43, MTLVertexFormatInt, 4 },
        { 49, MTLVertexFormatUChar2Normalized, 2 }, { 50, MTLVertexFormatUChar2, 2 }, { 51, MTLVertexFormatChar2Normalized, 2 }, { 52, MTLVertexFormatChar2, 2 },
        { 54, MTLVertexFormatHalf, 2 },    { 56, MTLVertexFormatUShortNormalized, 2 }, { 57, MTLVertexFormatUShort, 2 },
        { 58, MTLVertexFormatShortNormalized, 2 }, { 59, MTLVertexFormatShort, 2 },
        { 61, MTLVertexFormatUCharNormalized, 1 }, { 62, MTLVertexFormatUChar, 1 }, { 63, MTLVertexFormatCharNormalized, 1 }, { 64, MTLVertexFormatChar, 1 },
        { 87, MTLVertexFormatUChar4Normalized_BGRA, 4 },
    };
    for (const One &one : table)
        if (one.dxgi == dxgi) {
            bytes = one.bytes;
            return one.format;
        }
    bytes = 0;
    return MTLVertexFormatInvalid;
}

// 纹理的描述：建纹理、问放进堆要占多大都用它；格式不认答 nil
static MTLTextureDescriptor *texture_descriptor(const struct kgpu_texture_create *args, MTLStorageMode storage)
{
    MTLPixelFormat format = (args->use & KGPU_USE_DEPTH_STENCIL) ? depth_format(args->dxgi_format) : pixel_format(args->dxgi_format);
    if (format == MTLPixelFormatInvalid || args->dimension < 1 || args->dimension > 3) return nil;
    // 无类型、着色器能写的：多半是要拿整数视图做原子（探针 use_atomic_）。Metal 只许整数格式的纹理带原子用途，视图又从纹理来，所以纹理就建成整数的
    if ((args->use & KGPU_USE_SHADER_WRITE) && !(args->use & KGPU_USE_DEPTH_STENCIL) && (args->dxgi_format == 39 || args->dxgi_format == 15)) // R32_TYPELESS、R32G32_TYPELESS（64 位原子的视图是 R32G32_UINT）
        format = args->dxgi_format == 39 ? MTLPixelFormatR32Uint : MTLPixelFormatRG32Uint;
    MTLTextureDescriptor *desc = [MTLTextureDescriptor new];
    uint32_t layers = MAX(args->depth_or_layers, 1u);
    if (args->dimension == 3) {
        desc.textureType = MTLTextureType3D;
        desc.depth = layers;
        layers = 1;
    } else {
        // 一维的建成高 1 的二维：Metal 的一维纹理不能带 mip、不能当渲染目标（实测：检查层当场停下），D3D12 的都行。着色器那边也当二维读（dxil.cpp）
        desc.textureType = layers > 1 ? MTLTextureType2DArray : MTLTextureType2D;
    }
    desc.pixelFormat = format;
    desc.width = args->width;
    desc.height = args->dimension == 1 ? 1 : args->height;
    desc.arrayLength = layers;
    desc.mipmapLevelCount = MAX(args->mips, 1u);
    desc.storageMode = storage;
    if (args->samples > 1) {
        if (args->dimension != 2 || args->mips > 1 || ![device() supportsTextureSampleCount:args->samples]) return nil;
        desc.textureType = layers > 1 ? MTLTextureType2DMultisampleArray : MTLTextureType2DMultisample;
        desc.sampleCount = args->samples;
    }
    MTLTextureUsage use = MTLTextureUsageShaderRead;
    if (args->use & (KGPU_USE_RENDER_TARGET | KGPU_USE_DEPTH_STENCIL)) use |= MTLTextureUsageRenderTarget;
    if (args->use & KGPU_USE_SHADER_WRITE) use |= MTLTextureUsageShaderWrite | atomic_usage(format);
    // 无类型的要能换格式看；别的不加（加了 Metal 可能不再无损压缩它）
    if (format_kind(args->dxgi_format) == KGPU_FORMAT_TYPELESS) use |= MTLTextureUsagePixelFormatView;
    if (has_stencil(format)) use |= MTLTextureUsagePixelFormatView; // 模板那一面单独看（当贴图读、解析）。深度的加了不多占、不变慢（v5-75 量过），颜色的才会
    desc.usage = use;
    return desc;
}

// 谁也没写过的贴图，读出来该是 0（文档「D3D12_HEAP_FLAGS」：没说 CREATE_NOT_ZEROED 的都清过零；探针 fresh_）。Metal 不管这件事：新内存是 0，
// 可是它会无损压缩的那些，压缩用的记录全 0 解出来是洋红或者全 1（M2 Max 量过：着色器不写、不换格式看、不是 BC 的私有贴图都这样，单独建、放在堆里
// 一样）。哪些会压缩 Metal 不说，每代显卡也不一样，所以除了 BC（量过是 0，也不会再压）一律清。
// 建的时候只记下来，下一次交命令以前先交一个清 0 的（见 settle_blanks）；还没交就放掉了的不用清
static std::mutex blank_lock;
static std::unordered_map<void *, id<MTLTexture>> blanks;
static std::atomic<size_t> blank_count;
static void blank(id<MTLTexture> texture)
{
    uint32_t bytes, block;
    if (texture.storageMode != MTLStorageModePrivate || (texel_shape(texture.pixelFormat, bytes, block) && block > 1)) return;
    std::lock_guard<std::mutex> hold(blank_lock);
    blanks[(__bridge void *)texture] = texture;
    blank_count = blanks.size();
}
// 放在堆里的：这一段头一回有人占才清。占过的里头可能是别的资源还要用的数，内容本来就没有定死（文档「CreatePlacedResource」）。
// 只记要清零的堆；一段段不重叠、不相连，起点到终点
static std::unordered_map<void *, std::map<uint64_t, uint64_t>> heap_taken; // blank_lock 管着
static bool take_from_heap(id<MTLHeap> heap, uint64_t from, uint64_t bytes)
{
    std::lock_guard<std::mutex> hold(blank_lock);
    auto known = heap_taken.find((__bridge void *)heap);
    if (known == heap_taken.end()) return false;
    std::map<uint64_t, uint64_t> &taken = known->second;
    uint64_t to = from + bytes;
    auto at = taken.upper_bound(to);
    bool first = true;
    while (at != taken.begin()) {
        auto before = std::prev(at);
        if (before->second < from) break;
        first = first && (before->second == from || before->first == to); // 只是挨着
        from = MIN(from, before->first), to = MAX(to, before->second);
        at = taken.erase(before);
    }
    taken[from] = to;
    return first;
}

static unsigned texture_create(void *raw)
{
    struct kgpu_texture_create *args = (struct kgpu_texture_create *)raw;
    args->texture = 0;
    id<MTLHeap> heap = args->heap ? (id<MTLHeap>)borrow(args->heap) : nil;
    MTLTextureDescriptor *desc = texture_descriptor(args, heap ? heap.storageMode : args->use & KGPU_USE_CPU ? MTLStorageModeShared : MTLStorageModePrivate);
    if (!desc) return STATUS_NOT_SUPPORTED;
    id<MTLTexture> texture = heap ? [heap newTextureWithDescriptor:desc offset:args->offset] : [device() newTextureWithDescriptor:desc];
    if (!texture) return STATUS_NO_MEMORY;
    if (!heap) resident(texture); // 堆里的跟着堆常驻
    if (heap ? take_from_heap(heap, args->offset, [device() heapTextureSizeAndAlignWithDescriptor:desc].size) : args->zeroed) blank(texture);
    args->texture = give(texture, Alive::TEXTURE);
    return STATUS_SUCCESS;
}

// 共用的纹理：IOSurface 是苹果公开的、能在几个进程之间共用的内存（文档「IOSurface」「newTextureWithDescriptor:iosurface:plane:」）
static id<MTLTexture> texture_on_surface(MTLTextureDescriptor *desc, uint32_t &number)
{
    uint32_t bytes, block;
    if (!texel_shape(desc.pixelFormat, bytes, block) || block != 1) return nil;
    IOSurfaceRef surface;
    if (number) surface = IOSurfaceLookup(number);
    else {
        NSUInteger align = [device() minimumLinearTextureAlignmentForPixelFormat:desc.pixelFormat];
        size_t row = IOSurfaceAlignProperty(kIOSurfaceBytesPerRow, desc.width * bytes);
        row = (row + align - 1) / align * align;
        surface = IOSurfaceCreate((__bridge CFDictionaryRef) @{
            (__bridge id)kIOSurfaceWidth : @(desc.width),
            (__bridge id)kIOSurfaceHeight : @(desc.height),
            (__bridge id)kIOSurfaceBytesPerElement : @(bytes),
            (__bridge id)kIOSurfaceBytesPerRow : @(row),
        });
    }
    if (!surface) return nil;
    id<MTLTexture> texture = nil;
    // 号是别人给的：和说明对不上的，Metal 会停掉整个程序
    if (IOSurfaceGetWidth(surface) >= desc.width && IOSurfaceGetHeight(surface) >= desc.height && IOSurfaceGetBytesPerElement(surface) == bytes)
        texture = [device() newTextureWithDescriptor:desc iosurface:surface plane:0];
    if (texture) number = IOSurfaceGetID(surface);
    CFRelease(surface);
    return texture;
}

static unsigned texture_shared(void *raw)
{
    struct kgpu_texture_shared *args = (struct kgpu_texture_shared *)raw;
    struct kgpu_texture_create *like = &args->texture;
    like->texture = 0;
    const MTLStorageMode storage = device().hasUnifiedMemory ? MTLStorageModeShared : MTLStorageModeManaged;
    MTLTextureDescriptor *desc = texture_descriptor(like, MTLStorageModePrivate);
    if (!desc) return STATUS_NOT_SUPPORTED;
    id<MTLTexture> texture = nil;
    if (args->object) {
        texture = (id<MTLTexture>)borrow(args->object);
        if (![texture conformsToProtocol:@protocol(MTLTexture)] || texture.width != desc.width || texture.height != desc.height) return STATUS_INVALID_PARAMETER;
    } else if (desc.textureType == MTLTextureType2D && desc.mipmapLevelCount == 1 && !(like->use & KGPU_USE_DEPTH_STENCIL)) {
        desc.storageMode = storage;
        texture = texture_on_surface(desc, args->surface);
        if (!texture && args->surface) return STATUS_INVALID_PARAMETER;
    }
    if (!texture) {
        desc.storageMode = MTLStorageModePrivate;
        texture = [device() newTextureWithDescriptor:desc];
        args->surface = 0;
        if (texture && like->zeroed) blank(texture);
    }
    if (!texture) return STATUS_NO_MEMORY;
    resident(texture);
    args->object = (uint64_t)(uintptr_t)(__bridge void *)texture;
    like->texture = give(texture, Alive::TEXTURE);
    return STATUS_SUCCESS;
}

// 共用的围栏。等的人睡在条件变量上：Metal 的通知和「不等了」都叫得醒
@interface KeainieEvent : NSObject {
  @public
    id<MTLSharedEvent> event;
    std::mutex lock;
    std::condition_variable changed;
    uint64_t reached;
    bool stopped;
}
@end
@implementation KeainieEvent
@end

static unsigned shared_event(void *raw)
{
    struct kgpu_event *args = (struct kgpu_event *)raw;
    if (args->what == KGPU_EVENT_NEW) {
        KeainieEvent *made = [KeainieEvent new];
        if (args->object) {
            id given = borrow(args->object);
            if (![given conformsToProtocol:@protocol(MTLSharedEvent)]) return STATUS_INVALID_PARAMETER;
            made->event = given;
        } else {
            made->event = [device() newSharedEvent];
            if (!made->event) return STATUS_NO_MEMORY;
            made->event.signaledValue = args->value;
        }
        args->value = made->reached = made->event.signaledValue;
        args->object = (uint64_t)(uintptr_t)(__bridge void *)made->event;
        args->event = give(made);
        return STATUS_SUCCESS;
    }
    KeainieEvent *shared = borrow(args->event);
    if (args->what == KGPU_EVENT_SIGNAL) {
        if (shared->event.signaledValue < args->value) shared->event.signaledValue = args->value; // 文档：只许往大里走
    } else if (args->what == KGPU_EVENT_STOP) {
        std::lock_guard<std::mutex> hold(shared->lock);
        shared->stopped = true;
        shared->changed.notify_all();
    } else {
        static MTLSharedEventListener *listener = [[MTLSharedEventListener alloc] initWithDispatchQueue:dispatch_queue_create("org.keainie.d3d12.events", DISPATCH_QUEUE_SERIAL)];
        [shared->event notifyListener:listener
                              atValue:args->value + 1
                                block:^(id<MTLSharedEvent>, uint64_t value) {
                                    std::lock_guard<std::mutex> hold(shared->lock);
                                    shared->reached = MAX(shared->reached, value);
                                    shared->changed.notify_all();
                                }];
        std::unique_lock<std::mutex> hold(shared->lock);
        shared->changed.wait(hold, [&] { return shared->stopped || shared->reached > args->value; });
        if (!shared->stopped) args->value = shared->reached;
    }
    return STATUS_SUCCESS;
}

// CPU 直接读写一块（WriteToSubresource、ReadFromSubresource）：Metal 自己管摆法。先后程序管（文档：显卡在用的时候不许碰）
static unsigned texture_bytes(void *raw)
{
    struct kgpu_texture_bytes *args = (struct kgpu_texture_bytes *)raw;
    id<MTLTexture> texture = borrow(args->texture);
    if (!texture || texture.storageMode != MTLStorageModeShared || args->mip >= texture.mipmapLevelCount) return STATUS_INVALID_PARAMETER;
    const NSUInteger wide = MAX(texture.width >> args->mip, (NSUInteger)1), high = MAX(texture.height >> args->mip, (NSUInteger)1),
                     deep = texture.textureType == MTLTextureType3D ? MAX(texture.depth >> args->mip, (NSUInteger)1) : 1;
    if (args->x >= wide || args->y >= high || args->z >= deep) return STATUS_INVALID_PARAMETER;
    const MTLRegion region = MTLRegionMake3D(args->x, args->y, args->z, MIN((NSUInteger)args->width, wide - args->x), MIN((NSUInteger)args->height, high - args->y),
                                             MIN((NSUInteger)args->depth, deep - args->z));
    void *data = (void *)(uintptr_t)args->data;
    const NSUInteger image = texture.textureType == MTLTextureType3D ? args->slice_pitch : 0;
    if (args->write) [texture replaceRegion:region mipmapLevel:args->mip slice:args->layer withBytes:data bytesPerRow:args->row_pitch bytesPerImage:image];
    else [texture getBytes:data bytesPerRow:args->row_pitch bytesPerImage:image fromRegion:region mipmapLevel:args->mip slice:args->layer];
    return STATUS_SUCCESS;
}

static const uint32_t NOWHERE = 0xffffffff;
// 时间戳采在第几格；NOWHERE 是不在格子里了（跑完抄出来的，或者从来没采过），数在 kept
struct Tick {
    uint32_t slot = NOWHERE;
    uint64_t kept = 0;       // 跑完以后抄出来的
    // 不会早于这个时刻：合用的是前一条列表采的那一格，那一格可能早就采完了。0 是还没交给显卡；交的时候填那一刻
    // （不能填占位置的时候：长的列表编几毫秒，会算成显卡在忙，探针 stamp_encode）。也不能用显卡真开始做它的时刻：
    // 后一条跟它没有牵连的话会先开工，这一条开始得反而更晚，后面采的就比它早了（stamp_between）
    std::shared_ptr<std::atomic<uint64_t>> floor;
    uint64_t when(uint64_t sampled) const { return floor ? MAX(sampled, floor->load()) : sampled; }
};
// 查询堆。遮挡：一个可见性结果缓冲，渲染过程用「累加」，开始查询时那一格必须是 0（建的时候清 0，解析完清 0；
// 没解析又开始的，先停下渲染过程单独清那一格）。时间戳：Metal 的计数器采样缓冲，挂在一个小的拷贝过程上、结束时采（苹果芯片只能在过程的边上采）
@interface KeainieQueryHeap : NSObject {
@public
    uint32_t type, count;
    id<MTLBuffer> values;                // 遮挡的结果、管线统计的 0
    std::vector<uint8_t> dirty;          // 遮挡：这一格开始过、还没清 0
    std::vector<Tick> ticks;             // 时间戳：每一号的数在哪。只在 commit_lock 里、照交的次序改（另有 tick_lock 管着和池子的账）
}
@end
// 时间戳的格子整个进程共用：系统一共只给 32 个采样缓冲（v5-72 量的，和一个多大没关系），一个查询堆一个迟早不够，
// 虚幻建到后面建不出查询堆，就当成显存没了自己退出。一块一块添；快用完时把跑完的数抄出来，格子还回去
static const uint32_t TICK_BLOCKS_AT_EASE = 4; // 到这么多块以后先抄再添
struct TickSlot {
    uint32_t users = 0;           // 有几号的数在这一格：中间没有别的活、挨着采的几号合用一格
    uint64_t taken = 0, read = 0; // 采它的、最后解析它的各是第几次交的命令。解析是那次跑完以后在 CPU 上读的，没跑完以前不能又往里采
};
static std::mutex tick_lock; // 下面这些和各堆的 ticks。拿着它的时候不放任何对象
static uint32_t tick_block = 4096;
static std::vector<id<MTLCounterSampleBuffer>> tick_blocks;
static std::vector<TickSlot> tick_slots;
static std::set<std::vector<Tick> *> tick_heaps; // 活着的时间戳堆的 ticks（不经过对象：正在放掉的对象不许再加引用）
static uint32_t tick_next;
static bool tick_grow()
{
    static id<MTLCounterSet> timestamps = [] {
        for (id<MTLCounterSet> set in device().counterSets)
            if ([set.name isEqualToString:MTLCommonCounterSetTimestamp]) return set;
        return (id<MTLCounterSet>)nil;
    }();
    if (!timestamps) return false;
    static const bool small = [] { // 测试用：一块只要几格，走得到「抄出来还格子」那条路
        const char *text = getenv("KEAINIE_D3D12_TICK_BLOCK");
        if (text && atoi(text) > 1) tick_block = atoi(text);
        return true;
    }();
    (void)small;
    for (;;) {
        MTLCounterSampleBufferDescriptor *desc = [MTLCounterSampleBufferDescriptor new];
        desc.counterSet = timestamps;
        desc.sampleCount = tick_block;
        desc.storageMode = MTLStorageModeShared;
        NSError *failed = nil;
        id<MTLCounterSampleBuffer> made = [device() newCounterSampleBufferWithDescriptor:desc error:&failed];
        if (made) {
            tick_blocks.push_back(made);
            tick_slots.resize(tick_slots.size() + tick_block);
            tick_slots.back().users = 1; // 每块最后一格是废格子，见 KGPU_OP_QUERY
            return true;
        }
        if (!tick_blocks.empty() || tick_block <= 64) return false; // 一块多大只在头一块定
        tick_block /= 2;
    }
}
// 读出来：from 是每一号在哪，挨得近的一起解析。拿着 tick_lock
static void ticks_read(const Tick *from, size_t count, uint8_t *to)
{
    for (size_t i = 0; i < count;) {
        if (from[i].slot == NOWHERE) {
            const uint64_t value = from[i].when(from[i].kept);
            memcpy(to + i * 8, &value, 8);
            i++;
            continue;
        }
        const uint32_t block = from[i].slot / tick_block;
        uint32_t low = from[i].slot, high = low;
        size_t j = i + 1;
        for (; j < count && from[j].slot != NOWHERE && from[j].slot / tick_block == block; j++) {
            const uint32_t l = MIN(low, from[j].slot), h = MAX(high, from[j].slot);
            if (h - l > 64 + 2 * (j - i)) break;
            low = l, high = h;
        }
        NSData *values = [tick_blocks[block] resolveCounterRange:NSMakeRange(low % tick_block, high - low + 1)];
        if (values.length >= (high - low + 1) * 8ull)
            for (size_t k = i; k < j; k++) {
                uint64_t value;
                memcpy(&value, (const uint8_t *)values.bytes + (from[k].slot - low) * 8ull, 8);
                value = from[k].when(value);
                memcpy(to + k * 8, &value, 8);
            }
        i = j;
    }
}
// 跑完了的都抄出来，格子还回去
static void ticks_keep(uint64_t ran)
{
    std::vector<uint64_t> values(tick_slots.size());
    for (size_t b = 0; b < tick_blocks.size(); b++) {
        NSData *block = [tick_blocks[b] resolveCounterRange:NSMakeRange(0, tick_block)];
        if (block.length >= tick_block * 8ull) memcpy(&values[b * tick_block], block.bytes, tick_block * 8ull);
    }
    for (std::vector<Tick> *ticks : tick_heaps)
        for (Tick &tick : *ticks) {
            if (tick.slot == NOWHERE || tick_slots[tick.slot].taken > ran) continue;
            tick_slots[tick.slot].users--;
            tick = { NOWHERE, values[tick.slot], tick.floor };
        }
}
// 这一号要重新采：给它一格没有别的号在用、也没有等着读的。ran 是已经跑完的最后一次交的。实在没有就答 NOWHERE，这一号留着原来的数
static uint32_t tick_take(KeainieQueryHeap *heap, uint32_t index, uint64_t ticket, uint64_t ran)
{
    std::lock_guard<std::mutex> hold(tick_lock);
    auto find = [&] {
        for (size_t i = 0; i < tick_slots.size(); i++) {
            const uint32_t at = tick_next;
            tick_next = at + 1 == tick_slots.size() ? 0 : at + 1;
            if (!tick_slots[at].users && tick_slots[at].read <= ran) return at;
        }
        return NOWHERE;
    };
    uint32_t slot = find();
    if (slot == NOWHERE && tick_blocks.size() < TICK_BLOCKS_AT_EASE && tick_grow()) slot = tick_next = (uint32_t)tick_slots.size() - tick_block;
    if (slot == NOWHERE) ticks_keep(ran), slot = find();
    if (slot == NOWHERE && tick_grow()) slot = tick_next = (uint32_t)tick_slots.size() - tick_block;
    if (slot == NOWHERE) {
        static bool said;
        if (!said) fprintf(stderr, "keainie-d3d12: 时间戳的格子用光了（%zu 格都还没跑完），后面的采样丢掉\n", tick_slots.size());
        said = true;
        return NOWHERE;
    }
    Tick &tick = heap->ticks[index];
    if (tick.slot != NOWHERE) tick_slots[tick.slot].users--;
    tick_slots[slot].users++;
    tick_slots[slot].taken = ticket;
    tick = { slot, 0, nullptr };
    return slot;
}
static struct { uint64_t ticket; uint32_t slot; } last_tick = { 0, NOWHERE }; // 上一次采的时间戳是哪一号交的、在哪一格，采完以后有过活就是 NOWHERE；commit_lock 管
static uint64_t gpu_now()
{
    MTLTimestamp cpu = 0, gpu = 0;
    [device() sampleTimestamps:&cpu gpuTimestamp:&gpu];
    return gpu;
}
static void tick_share(KeainieQueryHeap *heap, uint32_t index, uint32_t slot, const std::shared_ptr<std::atomic<uint64_t>> &floor)
{
    std::lock_guard<std::mutex> hold(tick_lock);
    Tick &tick = heap->ticks[index];
    if (tick.slot != NOWHERE) tick_slots[tick.slot].users--;
    tick_slots[slot].users++;
    tick = { slot, 0, floor };
}
static id<MTLCounterSampleBuffer> tick_samples(uint32_t slot)
{
    std::lock_guard<std::mutex> hold(tick_lock);
    return tick_blocks[slot / tick_block];
}
@implementation KeainieQueryHeap
- (void)dealloc
{
    if (ticks.empty()) return;
    std::lock_guard<std::mutex> hold(tick_lock);
    tick_heaps.erase(&ticks);
    for (const Tick &tick : ticks)
        if (tick.slot != NOWHERE) tick_slots[tick.slot].users--;
}
@end

static unsigned query_heap_create(void *raw)
{
    struct kgpu_query_heap_create *args = (struct kgpu_query_heap_create *)raw;
    args->heap = 0;
    if (!args->count || args->type > KGPU_QUERY_STATISTICS) return STATUS_INVALID_PARAMETER;
    KeainieQueryHeap *heap = [KeainieQueryHeap new];
    heap->type = args->type;
    heap->count = args->count;
    NSUInteger each = args->type == KGPU_QUERY_STATISTICS ? 88 : 8;
    if (args->type != KGPU_QUERY_TIMESTAMP) {
        heap->values = [device() newBufferWithLength:each * args->count options:MTLResourceStorageModeShared];
        if (!heap->values) return STATUS_NO_MEMORY;
        memset(heap->values.contents, 0, each * args->count);
    }
    heap->dirty.assign(args->count, 0);
    if (args->type == KGPU_QUERY_TIMESTAMP) {
        std::lock_guard<std::mutex> hold(tick_lock);
        if (tick_blocks.empty() && !tick_grow()) return STATUS_NOT_SUPPORTED;
        heap->ticks.resize(args->count);
        tick_heaps.insert(&heap->ticks);
    }
    args->heap = give(heap);
    return STATUS_SUCCESS;
}

static unsigned gpu_clock(void *raw)
{
    struct kgpu_clock *args = (struct kgpu_clock *)raw;
    args->gpu = gpu_now();
    return STATUS_SUCCESS;
}

// 解析查询：一格一个线程照抄（二值的折成 0、1），遮挡的抄完把那一格清 0
static id<MTLComputePipelineState> small_pipeline(const char *source, const char *name)
{
    NSError *failed = nil;
    id<MTLLibrary> library = [device() newLibraryWithSource:[NSString stringWithUTF8String:source] options:compile_options(31) error:&failed];
    id<MTLFunction> function = [library newFunctionWithName:[NSString stringWithUTF8String:name]];
    return function ? [device() newComputePipelineStateWithFunction:function error:&failed] : nil;
}
static id<MTLComputePipelineState> resolve_pipeline()
{
    static id<MTLComputePipelineState> made;
    static std::once_flag once;
    std::call_once(once, [] {
        made = small_pipeline(R"(#include <metal_stdlib>
using namespace metal;
kernel void keainie_resolve(device ulong *from [[buffer(0)]], device ulong *to [[buffer(1)]], constant uint4 &p [[buffer(2)]], uint i [[thread_position_in_grid]])
{
    // p.x 从第几个 8 字节起、p.y 一共几个、p.z 二值、p.w 抄完清 0
    if (i >= p.y) return;
    ulong value = from[p.x + i];
    to[i] = p.z ? (value != 0 ? 1ul : 0ul) : value;
    if (p.w) from[p.x + i] = 0;
}
)", "keainie_resolve");
    });
    return made;
}
// 时间戳解析到 CPU 写不了的缓冲：用到的几段先解析到中转，这里照表抄（第几个数在中转的第几格、不早于几时）
static id<MTLComputePipelineState> tick_pipeline()
{
    static id<MTLComputePipelineState> made;
    static std::once_flag once;
    std::call_once(once, [] {
        made = small_pipeline(R"(#include <metal_stdlib>
using namespace metal;
struct Place { ulong at, floor; };
kernel void keainie_ticks(device const ulong *from [[buffer(0)]], device ulong *to [[buffer(1)]], device const Place *places [[buffer(2)]], uint i [[thread_position_in_grid]])
{
    to[i] = max(from[places[i].at], places[i].floor);
}
)", "keainie_ticks");
    });
    return made;
}
// 采时间戳的小过程都写这一个缓冲：Metal 跟踪到写同一个缓冲，就让它们一个等一个，时间戳只往前走
// （不这样的话互不相干的过程会交叠，后采的可能比先采的早，v5-38 撞上过）
static id<MTLBuffer> tick_buffer()
{
    static id<MTLBuffer> made;
    static std::once_flag once;
    std::call_once(once, [] { made = [device() newBufferWithLength:16 options:MTLResourceStorageModePrivate]; });
    return made;
}

// 视图挂在纹理身上（objc_setAssociatedObject，公开的运行时接口），纹理没了视图跟着没。
// 形状能换的只有 Metal 文档列的那几种（二维和二维数组互换、二维数组当立方体看…），别的照原来的纹理答，不建
static char views_key;
static bool shape_fits(MTLTextureType from, MTLTextureType to, NSUInteger layers)
{
    if (from == to) return true;
    switch (to) {
    case MTLTextureType2D: return (from == MTLTextureType2DArray || from == MTLTextureTypeCube) && layers == 1;
    case MTLTextureType2DArray: return from == MTLTextureType2D || from == MTLTextureTypeCube;
    case MTLTextureTypeCube: return (from == MTLTextureType2DArray) && layers == 6;
    case MTLTextureTypeCubeArray: return (from == MTLTextureType2DArray || from == MTLTextureTypeCube) && layers && layers % 6 == 0;
    case MTLTextureType2DMultisample: return from == MTLTextureType2DMultisampleArray && layers == 1;
    case MTLTextureType2DMultisampleArray: return from == MTLTextureType2DMultisample;
    default: return false;
    }
}
static unsigned texture_view(void *raw)
{
    struct kgpu_texture_view *args = (struct kgpu_texture_view *)raw;
    id<MTLTexture> texture = borrow(args->texture);
    args->view = args->texture;
    if (!texture) return STATUS_INVALID_PARAMETER;
    MTLPixelFormat format = pixel_format(args->dxgi_format);
    // 深度纹理不换格式（Metal 不能把深度当颜色看），只换形状和范围
    const bool deep = texture.pixelFormat >= MTLPixelFormatDepth16Unorm && texture.pixelFormat <= MTLPixelFormatX24_Stencil8;
    if (format == MTLPixelFormatInvalid || format_kind(args->dxgi_format) == KGPU_FORMAT_DEPTH || deep) format = texture.pixelFormat;
    // 看模板那一面（X24_TYPELESS_G8_UINT、X32_TYPELESS_G8X24_UINT）：D3D12 的数在 G，Metal 的在 R，换过去；别的分量照真 Windows（探针 planes_stencil_）
    const bool stencil = has_stencil(texture.pixelFormat) && (args->dxgi_format == 47 || args->dxgi_format == 22);
    if (stencil) format = MTLPixelFormatX32_Stencil8;
    MTLTextureSwizzle channel[4] = { MTLTextureSwizzleRed, MTLTextureSwizzleGreen, MTLTextureSwizzleBlue, MTLTextureSwizzleAlpha };
    if (deep) channel[1] = channel[2] = MTLTextureSwizzleZero, channel[3] = MTLTextureSwizzleOne; // 深度只在 R，Metal 抄到三个分量上（planes_depth_）
    if (stencil) channel[0] = MTLTextureSwizzleZero, channel[1] = MTLTextureSwizzleRed;
    MTLTextureSwizzle picked[4];
    for (uint32_t i = 0; i < 4; i++) {
        const uint32_t from = args->mapping ? args->mapping >> (3 * i) & 7 : i; // D3D12_SHADER_COMPONENT_MAPPING：0～3 是哪个分量，4 是 0，5 是 1
        picked[i] = from < 4 ? channel[from] : from == 5 ? MTLTextureSwizzleOne : MTLTextureSwizzleZero;
    }
    const bool swapped = args->mapping || deep;
    static const MTLTextureType shapes[] = { MTLTextureType2D, MTLTextureType2D, MTLTextureType2DArray, MTLTextureType2D, MTLTextureType2DArray, // 一维的就是高 1 的二维
                                             MTLTextureType2DMultisample, MTLTextureType2DMultisampleArray, MTLTextureType3D, MTLTextureTypeCube,
                                             MTLTextureTypeCubeArray };
    MTLTextureType type = args->shape && args->shape < sizeof shapes / sizeof *shapes ? shapes[args->shape] : texture.textureType;
    NSUInteger levels = texture.mipmapLevelCount;
    NSUInteger all_layers = texture.textureType == MTLTextureType3D ? 1 : texture.arrayLength * (texture.textureType == MTLTextureTypeCube ? 6 : 1);
    if (args->first_mip >= levels || args->first_layer >= all_layers) return STATUS_INVALID_PARAMETER;
    NSUInteger mips = args->mips == KGPU_ALL || !args->mips ? levels - args->first_mip : MIN((NSUInteger)args->mips, levels - args->first_mip);
    NSUInteger layers = args->layers == KGPU_ALL || !args->layers ? all_layers - args->first_layer : MIN((NSUInteger)args->layers, all_layers - args->first_layer);
    if (!swapped && type == texture.textureType && format == texture.pixelFormat && !args->first_mip && mips == levels && !args->first_layer && layers == all_layers)
        return STATUS_SUCCESS;
    if (!shape_fits(texture.textureType, type, layers)) return STATUS_NOT_SUPPORTED;
    NSString *key = [NSString stringWithFormat:@"%u:%lu:%lu:%lu:%lu:%lu:%lu", args->mapping, (unsigned long)format, (unsigned long)type, (unsigned long)args->first_mip,
                                               (unsigned long)mips, (unsigned long)args->first_layer, (unsigned long)layers];
    @synchronized(texture) {
        NSMutableDictionary *views = objc_getAssociatedObject(texture, &views_key);
        if (!views) {
            views = [NSMutableDictionary new];
            objc_setAssociatedObject(texture, &views_key, views, OBJC_ASSOCIATION_RETAIN);
        }
        id<MTLTexture> view = views[key];
        if (!view) {
            const NSRange levels_seen = NSMakeRange(args->first_mip, mips), layers_seen = NSMakeRange(args->first_layer, type == MTLTextureType3D ? 1 : layers);
            view = swapped ? [texture newTextureViewWithPixelFormat:format textureType:type levels:levels_seen slices:layers_seen
                                                            swizzle:MTLTextureSwizzleChannelsMake(picked[0], picked[1], picked[2], picked[3])]
                           : [texture newTextureViewWithPixelFormat:format textureType:type levels:levels_seen slices:layers_seen];
            if (!view) return STATUS_NOT_SUPPORTED;
            views[key] = view;
            resident(view);
            enlist(view, Alive::TEXTURE);
        }
        args->view = (uint64_t)(uintptr_t)(__bridge void *)view;
    }
    return STATUS_SUCCESS;
}

// 纹理是哪种形状，用 DXIL 的 ResourceKind 编号；一维的就是高 1 的二维，并进二维
static uint8_t shape_of(MTLTextureType type)
{
    switch (type) {
    case MTLTextureType2DMultisample: return 3;
    case MTLTextureType3D: return 4;
    case MTLTextureTypeCube: return 5;
    case MTLTextureType2DArray: return 7;
    case MTLTextureType2DMultisampleArray: return 8;
    case MTLTextureTypeCubeArray: return 9;
    default: return 2;
    }
}
static uint8_t shape_declared(unsigned shape) { return (uint8_t)(shape == 1 ? 2 : shape == 6 ? 7 : shape); }
// 视图是一种形状、着色器声明的是另一种：答换成 shape 那种的视图，从头一层起。换不成的（二维当立方体看这类，各家显卡答的不一样）答 nil。
// 文档说两边要一样，可是真 Windows 二维和数组互换都读得到，有引擎靠它（探针 shape_*）；Metal 形状对不上就读到 0、写了没有
static id<MTLTexture> reshaped(id<MTLTexture> texture, unsigned shape)
{
    const bool cubes = texture.textureType == MTLTextureTypeCube || texture.textureType == MTLTextureTypeCubeArray;
    const NSUInteger layers = texture.arrayLength * (cubes ? 6 : 1);
    MTLTextureType type;
    NSUInteger seen = layers;
    switch (shape) {
    case 2: type = MTLTextureType2D, seen = 1; break;
    case 3: type = MTLTextureType2DMultisample, seen = 1; break;
    case 5: type = MTLTextureTypeCube, seen = 6; break;
    case 7: type = MTLTextureType2DArray; break;
    case 8: type = MTLTextureType2DMultisampleArray; break;
    case 9: type = MTLTextureTypeCubeArray, seen = layers / 6 * 6; break;
    default: return nil;
    }
    if (texture.textureType == type) return texture;
    const bool many = texture.sampleCount > 1, solid = texture.textureType == MTLTextureType3D || texture.textureType == MTLTextureTypeTextureBuffer;
    if (solid || many != (shape == 3 || shape == 8) || !seen || seen > layers || (!cubes && (shape == 5 || shape == 9))) return nil;
    @synchronized(texture) {
        NSMutableDictionary *views = objc_getAssociatedObject(texture, &views_key);
        if (!views) {
            views = [NSMutableDictionary new];
            objc_setAssociatedObject(texture, &views_key, views, OBJC_ASSOCIATION_RETAIN);
        }
        id<MTLTexture> view = views[@(shape)];
        if (!view) {
            view = [texture newTextureViewWithPixelFormat:texture.pixelFormat textureType:type levels:NSMakeRange(0, texture.mipmapLevelCount) slices:NSMakeRange(0, seen)];
            if (!view) return nil;
            views[@(shape)] = view;
            resident(view);
            enlist(view, Alive::TEXTURE);
        }
        return view;
    }
}
// 填纹理那一格的两个句柄和形状（kgpu.h 的 kgpu_descriptor）
static void describe_texture(struct kgpu_descriptor *d, id<MTLTexture> texture)
{
    const uint8_t shape = d->shift = shape_of(texture.textureType);
    d->gpu = d->offset = texture.gpuResourceID._impl;
    id<MTLTexture> single = shape >= 7 ? reshaped(texture, shape == 7 ? 2 : shape == 8 ? 3 : 5) : nil;
    if (single) d->gpu = single.gpuResourceID._impl;
}

// 类型缓冲的视图：缓冲上建的纹理缓冲，照格式转。每种格式只建一个，盖着整块缓冲（大过一个窗的几个，见 TYPED_WINDOW），
// 程序的视图从第几个元素起、几个，由着色器自己加、自己比（dxil.cpp 的 typed_at）。
// 以前照程序给的位置和长度一样建一个：虚幻引擎每帧在一块一直活着的大缓冲里换着位置建几个，半小时攒到 74 万个、占 1.1 GB，
// 常驻集合再也加不进去，系统当场停掉程序（IOGPU「Unable to add allocation to set」，v5-88）
static char typed_views_key;
struct TypedView {
    uint32_t dxgi, write;
    uint64_t window;
    id<MTLTexture> view;
};
@interface KeainieTypedViews : NSObject { // 类名同 KeainiePipeline，build.sh 按 dll 改名
  @public
    os_unfair_lock lock;
    std::vector<TypedView> made; // 几个而已，挨个找
}
@end
@implementation KeainieTypedViews
@end
static id<MTLBuffer> blank_buffer(void);
// first 答从视图的第几个元素起，count 答看几个。空视图的替身：count 是 0，取哪一个都在外面，读到 0、写不进去、问尺寸答 0
static id<MTLTexture> typed_view(id<MTLBuffer> buffer, uint32_t dxgi, uint64_t offset, uint32_t size, bool write, uint32_t &first, uint32_t &count, void *known = nullptr)
{
    first = count = 0;
    if (!buffer) return nil;
    const uint32_t bytes = format_bytes(dxgi);
    if (!bytes || offset % bytes) return nil;
    if (buffer == blank_buffer()) offset = 0;
    else if (offset >= buffer.length) return nil;
    else count = (uint32_t)MIN((size ? MIN((uint64_t)size, buffer.length - offset) : buffer.length - offset) / bytes, (uint64_t)kdxil::TYPED_WINDOW);
    first = (uint32_t)(offset / bytes % kdxil::TYPED_WINDOW);
    const uint64_t window = offset / bytes / kdxil::TYPED_WINDOW;
    KeainieTypedViews *views = known ? (__bridge KeainieTypedViews *)known : objc_getAssociatedObject(buffer, &typed_views_key);
    if (!views) {
        @synchronized(buffer) { // 两个线程一起头一次来
            views = objc_getAssociatedObject(buffer, &typed_views_key);
            if (!views) {
                views = [KeainieTypedViews new];
                objc_setAssociatedObject(buffer, &typed_views_key, views, OBJC_ASSOCIATION_RETAIN);
                remember_views(buffer, (__bridge void *)views);
            }
        }
    }
    id<MTLTexture> view = nil;
    os_unfair_lock_lock(&views->lock);
    for (const TypedView &one : views->made)
        if (one.dxgi == dxgi && one.write == write && one.window == window) {
            view = one.view;
            break;
        }
    if (!view) {
        const MTLPixelFormat format = pixel_format(dxgi);
        const uint64_t start = window * kdxil::TYPED_WINDOW * bytes, width = MIN((buffer.length - start) / bytes, (uint64_t)kdxil::TYPED_WINDOW * 2 - 1);
        if (format != MTLPixelFormatInvalid && width) {
            MTLTextureUsage usage = MTLTextureUsageShaderRead | (write ? MTLTextureUsageShaderWrite | atomic_usage(format) : 0);
            MTLTextureDescriptor *desc = [MTLTextureDescriptor textureBufferDescriptorWithPixelFormat:format width:(NSUInteger)width
                                                                                     resourceOptions:buffer.resourceOptions usage:usage];
            view = [buffer newTextureWithDescriptor:desc offset:(NSUInteger)start bytesPerRow:(NSUInteger)(width * bytes)];
        }
        if (view) resident(view), views->made.push_back({ dxgi, write, window, view });
    }
    os_unfair_lock_unlock(&views->lock);
    return view;
}

// 这一级 mip 从 (x, y, z) 起还剩多大：块压缩的宽高按块凑整给过来，拷的时候夹到边上
static MTLSize clamp_size(id<MTLTexture> texture, uint32_t mip, uint32_t x, uint32_t y, uint32_t z, uint32_t width, uint32_t height, uint32_t depth)
{
    NSUInteger w = MAX(texture.width >> mip, (NSUInteger)1), h = MAX(texture.height >> mip, (NSUInteger)1),
               d = texture.textureType == MTLTextureType3D ? MAX(texture.depth >> mip, (NSUInteger)1) : 1;
    w = x < w ? w - x : 0;
    h = y < h ? h - y : 0;
    d = z < d ? d - z : 0;
    return MTLSizeMake(width ? MIN((NSUInteger)width, w) : w, height ? MIN((NSUInteger)height, h) : h, depth ? MIN((NSUInteger)depth, d) : d);
}

static unsigned allocation_info(void *raw)
{
    struct kgpu_allocation_info *args = (struct kgpu_allocation_info *)raw;
    args->bytes = args->alignment = 0;
    MTLTextureDescriptor *desc = texture_descriptor(&args->texture, MTLStorageModePrivate);
    if (!desc) return STATUS_NOT_SUPPORTED;
    MTLSizeAndAlign need = [device() heapTextureSizeAndAlignWithDescriptor:desc];
    args->bytes = need.size;
    args->alignment = need.align;
    return STATUS_SUCCESS;
}

// 堆：Metal 的放置堆（资源放在哪由我们给偏移，放在同一处的共用内存，和 D3D12 一样）
static unsigned heap_create(void *raw)
{
    struct kgpu_heap_create *args = (struct kgpu_heap_create *)raw;
    args->heap = 0;
    MTLHeapDescriptor *desc = [MTLHeapDescriptor new];
    desc.type = MTLHeapTypePlacement;
    desc.size = MAX(args->bytes, (uint64_t)1);
    desc.storageMode = args->cpu_visible ? MTLStorageModeShared : MTLStorageModePrivate;
    desc.hazardTrackingMode = MTLHazardTrackingModeTracked; // 屏障还没翻译，先让 Metal 自己管先后
    id<MTLHeap> heap = [device() newHeapWithDescriptor:desc];
    if (!heap) return STATUS_NO_MEMORY;
    resident(heap);
    if (args->zeroed && !args->cpu_visible) {
        std::lock_guard<std::mutex> hold(blank_lock);
        heap_taken[(__bridge void *)heap];
    }
    args->heap = give(heap);
    return STATUS_SUCCESS;
}

// 堆里建了一个缓冲：头一回时给整个堆建一个盖满的缓冲记下来（要拿着 address_lock）。地址对不上、建不出就答假，退回按缓冲记
static bool whole_heap(id<MTLHeap> heap, uint64_t offset, uint64_t address)
{
    auto known = heaps_by_address.find(address - offset);
    if (known != heaps_by_address.end() && known->second.heap == (__bridge void *)heap) return true;
    MTLResourceOptions options = heap.storageMode == MTLStorageModeShared ? MTLResourceStorageModeShared : MTLResourceStorageModePrivate;
    id<MTLBuffer> whole = [heap newBufferWithLength:heap.size options:options offset:0];
    if (!whole || whole.gpuAddress + offset != address) {
        static bool said;
        if (!said) fprintf(stderr, "keainie-d3d12: 堆的整块缓冲建不出（%llu 字节），叠着放的缓冲可能认错\n", (unsigned long long)heap.size);
        said = true;
        return false;
    }
    heaps_by_address[whole.gpuAddress] = { heap.size, whole, (__bridge void *)heap };
    return true;
}

static unsigned buffer_create(void *raw)
{
    struct kgpu_buffer_create *args = (struct kgpu_buffer_create *)raw;
    args->buffer = args->contents = args->gpu_address = 0;
    MTLResourceOptions options = args->cpu_visible ? MTLResourceStorageModeShared : MTLResourceStorageModePrivate;
    id<MTLBuffer> buffer;
    if (args->heap) {
        id<MTLHeap> heap = (id<MTLHeap>)borrow(args->heap);
        options = heap.storageMode == MTLStorageModeShared ? MTLResourceStorageModeShared : MTLResourceStorageModePrivate;
        buffer = [heap newBufferWithLength:MAX(args->bytes, (uint64_t)1) options:options offset:args->offset];
        take_from_heap(heap, args->offset, MAX(args->bytes, (uint64_t)1));
    } else {
        buffer = [device() newBufferWithLength:MAX(args->bytes, (uint64_t)1) options:options];
    }
    if (!buffer) return STATUS_NO_MEMORY;
    if (!args->heap) resident(buffer);
    if (buffer.storageMode == MTLStorageModeShared) args->contents = (uint64_t)(uintptr_t)buffer.contents;
    args->gpu_address = buffer.gpuAddress;
    args->buffer = give(buffer, Alive::BUFFER);
    {
        std::lock_guard<ReadersLock> hold(address_lock);
        if (!args->heap || !whole_heap((id<MTLHeap>)borrow(args->heap), args->offset, args->gpu_address))
            by_address[args->gpu_address] = { MAX(args->bytes, (uint64_t)1), (__bridge void *)buffer };
    }
    return STATUS_SUCCESS;
}

// 把挂在它身上的视图放掉。视图上还可能挂着换了形状的视图（reshaped），一层一层都要放
static void drop_views(id object)
{
    NSMutableDictionary *views = objc_getAssociatedObject(object, &views_key);
    if (!views) return;
    @synchronized(object) {
        for (id view in views.allValues) {
            drop_views(view);
            strike(view);
            not_resident((id<MTLAllocation>)view);
        }
        [views removeAllObjects];
    }
}
static void forget(id object) // 放掉之前：从各张表里除名，断开它和视图互相拉着的环
{
    strike(object);
    if (blank_count.load()) {
        std::lock_guard<std::mutex> hold(blank_lock);
        blanks.erase((__bridge void *)object);
        blank_count = blanks.size();
    }
    if ([object conformsToProtocol:@protocol(MTLBuffer)]) {
        std::lock_guard<ReadersLock> hold(address_lock);
        auto at = by_address.find(((id<MTLBuffer>)object).gpuAddress);
        if (at != by_address.end() && at->second.buffer == (__bridge void *)object) by_address.erase(at);
    }
    if ([object conformsToProtocol:@protocol(MTLHeap)]) {
        {
            std::lock_guard<std::mutex> hold(blank_lock);
            heap_taken.erase((__bridge void *)object);
        }
        std::lock_guard<ReadersLock> hold(address_lock);
        for (auto at = heaps_by_address.begin(); at != heaps_by_address.end(); ++at)
            if (at->second.heap == (__bridge void *)object) {
                heaps_by_address.erase(at);
                break;
            }
    }
    if ([object conformsToProtocol:@protocol(MTLAllocation)]) { // 连同挂在它身上的视图一起出常驻集合
        not_resident((id<MTLAllocation>)object);
        // 视图拿着它的纹理（缓冲），纹理又拿着挂视图的字典：不清掉就谁也放不掉（量过：20 张 4 MB 的图漏 80 MB）
        if (KeainieTypedViews *typed = objc_getAssociatedObject(object, &typed_views_key)) {
            std::vector<TypedView> made;
            os_unfair_lock_lock(&typed->lock);
            made.swap(typed->made);
            os_unfair_lock_unlock(&typed->lock);
            for (const TypedView &one : made) not_resident(one.view);
        }
        drop_views(object);
    }
}

static unsigned release_object(void *raw)
{
    struct kgpu_release *args = (struct kgpu_release *)raw;
    if (!args->object) return STATUS_SUCCESS;
    @autoreleasepool { // 碰过的视图、字典当场还掉，不留到线程的池子里
        forget(borrow(args->object));
    }
    CFRelease((void *)(uintptr_t)args->object);
    return STATUS_SUCCESS;
}

// 诊断：KEAINIE_D3D12_SUBMIT_LOG 给一个文件，每个命令缓冲交之前记一行（里面几条画、算，网格画多大）、GPU 做完再记一行。
// GPU 卡住的时候看最后哪个「交」没有「完」（v5-64：影之刃零进一局把 GPU 卡死、整台机器跟着卡，重启后什么记录都没留下）
static FILE *submit_log(void)
{
    static FILE *file;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        const char *path = getenv("KEAINIE_D3D12_SUBMIT_LOG");
        if (path && *path) file = fopen(path, "a");
    });
    return file;
}

// 再细一层：记录文件旁边有同名加 .split 的文件时，每条画、算、间接各交一个命令缓冲，记下是哪个着色器、多大（「分交」「分完」）。
// 卡住的就是最后那条没有「分完」的。平时不开：一条一交慢得多
static bool submit_split(void)
{
    static std::string path;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        const char *log = getenv("KEAINIE_D3D12_SUBMIT_LOG");
        if (log && *log) path = std::string(log) + ".split";
    });
    return submit_log() && !path.empty() && access(path.c_str(), F_OK) == 0;
}
// 诊断：交完记录旁边同名加 .ctl 的文件，程序跑着的时候随时改，每次显示一帧看一眼变没变：
//   hide <着色器名字>  用到这个着色器的画、算都跳过（二分找画错的是哪一条画）。往缓冲里写数的计算不跳：后面的个数、循环次数可能
//                      就是它算的，跳了 GPU 会转不出来（v5-69 这样卡住过一局）
//   list               把下一帧里每条画、算记进同名加 .draws 的文件
//   time <几帧>        接下来几帧每个编码器、每次计算各交一个命令缓冲，GPU 从几时到几时记进同名加 .times 的文件（微秒）。
//                      用命令缓冲自己的起止时间，不用计数器采样（计算过程挂采样会把 GPU 弄坏，v5-60）
//   passes <几帧>      同 time，但计算不一次一次地拆开，照平时那样一个编码器装一串（量并排跑的好处只能用它）
//   order <数>         计算怎么排先后，临时换掉 KEAINIE_D3D12_CONCURRENT（见 compute_order）
//   tidy <数>          省不省小过程，临时换掉 KEAINIE_D3D12_TIDY（见 tidy）
//   encoders <数>      1 是命令列表都在交的那条线程上编，更大的是都分给几条线程（见 EncodeLoad）
//   cost <几帧>        接下来几帧里翻命令串的时间分到每一种命令、每一道手续头上，记进同名加 .costs 的文件（见 Cost）
//   fresh <0|1>        从现在起编的着色器当成系统没存过（量「第一次用」的停顿，见 compile_library）
//   always <着色器名字> 用到这个着色器的画，深度测试改成总是通过（分清是深度没对上，还是颜色算错）
static std::mutex control_lock;
static std::atomic<int> control_timing{ 0 };  // 还要记几帧
static std::atomic<bool> control_split{ true }; // 每次计算各算一段
static std::atomic<int> control_order{ -1 };
static std::atomic<int> control_tidy{ -1 };
static std::atomic<int> control_encoders{ -1 };
static std::atomic<int> control_costing{ 0 }; // 还要记几帧
static std::atomic<bool> control_fresh{ false };
static FILE *control_times;
static std::set<uint64_t> control_always;
static std::atomic<bool> control_passing{ false };
static std::set<uint64_t> control_hide;
static std::atomic<bool> control_hiding{ false };
static FILE *control_draws; // 不空就是正在记这一帧
static std::atomic<bool> control_listing{ false }; // 同上，不拿锁就能看：平时每条命令只多读这一下
static std::string control_name(const char *tail)
{
    const char *log = getenv("KEAINIE_D3D12_SUBMIT_LOG");
    return log && *log ? std::string(log) + tail : std::string();
}
static int control_cost_frames;
// 翻命令串的处理器时间花在哪：一个线程同一时刻只在一样上，换一样就把刚才那段记到前一样头上，所以合起来正好是总数
static struct { const char *name; std::atomic<uint64_t> spent, times; } cost_table[80];
static thread_local int cost_now;
static thread_local uint64_t cost_since;
static int cost_named(const char *name) // 编译时写死的几个名字，用地址认
{
    for (int i = 64; i < 80; i++) {
        if (cost_table[i].name == name) return i;
        if (!cost_table[i].name) {
            static std::mutex adding;
            std::lock_guard<std::mutex> hold(adding);
            if (!cost_table[i].name) cost_table[i].name = name;
            if (cost_table[i].name == name) return i;
        }
    }
    return 0;
}
static int cost_turn(int next, bool back = false) // back：里头那样做完了，换回外头那样，不算又做了一次
{
    const uint64_t now = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    if (cost_since) cost_table[cost_now].spent += now - cost_since;
    if (!back) cost_table[next].times++;
    cost_since = now;
    return std::exchange(cost_now, next);
}
struct Cost {
    int before = -1;
    explicit Cost(const char *name) { if (name && control_costing > 0) before = cost_turn(cost_named(name)); }
    ~Cost()
    {
        if (before >= 0) cost_turn(before, true);
        if (!before) cost_since = 0; // 最外头的做完了：到下一条列表以前的空闲不算
    }
};
static void control_frame(void) // 每次显示一帧调一回
{
    static std::string path = control_name(".ctl");
    static struct timespec seen;
    struct stat now;
    if (path.empty()) return;
    std::lock_guard<std::mutex> hold(control_lock);
    if (control_draws) fclose(control_draws), control_draws = nullptr, control_listing = false;
    if (control_timing > 0) {
        control_timing--;
        fprintf(control_times, "帧\n");
        fflush(control_times);
    }
    if (control_costing > 0 && !--control_costing)
        if (FILE *to = fopen(control_name(".costs").c_str(), "a")) {
            fprintf(to, "账 %d 帧\n", control_cost_frames);
            for (int i = 0; i < 80; i++)
                if (uint64_t times = cost_table[i].times.exchange(0), spent = cost_table[i].spent.exchange(0); times)
                    fprintf(to, "%d %s %llu %llu\n", i, cost_table[i].name ?: "-", (unsigned long long)times, (unsigned long long)spent);
            fclose(to);
        }
    if (stat(path.c_str(), &now) || (now.st_mtimespec.tv_sec == seen.tv_sec && now.st_mtimespec.tv_nsec == seen.tv_nsec)) return;
    seen = now.st_mtimespec;
    FILE *from = fopen(path.c_str(), "r");
    if (!from) return;
    control_hide.clear();
    control_always.clear();
    control_order = -1;
    control_tidy = -1;
    control_encoders = -1;
    control_fresh = false;
    char word[64];
    unsigned long long key;
    while (fscanf(from, "%63s", word) == 1) {
        if (!strcmp(word, "hide") && fscanf(from, "%llx", &key) == 1) control_hide.insert(key);
        else if (!strcmp(word, "always") && fscanf(from, "%llx", &key) == 1) control_always.insert(key);
        else if (!strcmp(word, "order") && fscanf(from, "%llu", &key) == 1) control_order = (int)key;
        else if (!strcmp(word, "tidy") && fscanf(from, "%llu", &key) == 1) control_tidy = (int)key;
        else if (!strcmp(word, "encoders") && fscanf(from, "%llu", &key) == 1) control_encoders = (int)key;
        else if (!strcmp(word, "cost") && fscanf(from, "%llu", &key) == 1) control_cost_frames = (int)key, control_costing = (int)key;
        else if (!strcmp(word, "fresh") && fscanf(from, "%llu", &key) == 1) control_fresh = key != 0;
        else if ((!strcmp(word, "time") || !strcmp(word, "passes")) && fscanf(from, "%llu", &key) == 1) {
            control_split = word[0] == 't';
            if (!control_times) control_times = fopen(control_name(".times").c_str(), "a");
            if (control_times) control_timing = (int)key;
        } else if (!strcmp(word, "list")) control_draws = fopen(control_name(".draws").c_str(), "w"), control_listing = control_draws != nullptr;
    }
    fclose(from);
    control_hiding = !control_hide.empty();
    control_passing = !control_always.empty();
}
// 一个计算编码器里的几次计算怎么排先后：
//   0 一个接一个（Metal 默认的）。
//   1 平常用这个（影之刃零第一关原地站着，每帧显卡忙 72.1 → 51.4 毫秒，来回切 5 遍都一样，手册 v5-69）。能并排的并排：程序在两次计算之间放了屏障（文档「ResourceBarrier」：有先后要求的一定要放）才等；
//     直接算换了管线也等一等（程序漏放屏障、在真显卡上碰巧没事的，多半是这种，换来的只是一小份）；间接参数是这个编码器里刚算出来的，
//     换一个编码器再读：苹果的文档只说参数要在「这个计算过程开始执行以前」备好（Specifying drawing and dispatch arguments indirectly）。
//     光换编码器还不够，中间要自己带栅栏，见 Recorder 的 steps。
//   2 同 1，直接算也只听程序的屏障。
//   9 并排的编码器，可每次计算之前都等（画面不对时分清是编码器的事还是漏了屏障）。
static int compute_order(void)
{
    static const int usual = [] { const char *text = getenv("KEAINIE_D3D12_CONCURRENT"); return text ? atoi(text) : 1; }();
    int now = control_order.load(std::memory_order_relaxed);
    return now >= 0 ? now : usual;
}
// 省下的小过程，一位一样：1 挨着采的时间戳合成一次，2 清屏并进后面那一趟画，4 没隔屏障的计算重的先开工，8 时间戳隔着命令列表也合。KEAINIE_D3D12_TIDY 或控制文件里的 tidy 可以改（比对、量快慢用）
static int tidy(void)
{
    static const int usual = [] { const char *text = getenv("KEAINIE_D3D12_TIDY"); return text && *text ? atoi(text) : 15; }();
    const int now = control_tidy.load(std::memory_order_relaxed);
    return now >= 0 ? now : usual;
}
static bool control_passes(uint64_t key)
{
    if (!control_passing.load(std::memory_order_relaxed)) return false;
    std::lock_guard<std::mutex> hold(control_lock);
    return control_always.count(key) != 0;
}
static bool control_hidden(uint64_t a, uint64_t b)
{
    if (!control_hiding.load(std::memory_order_relaxed)) return false;
    std::lock_guard<std::mutex> hold(control_lock);
    return control_hide.count(a) || control_hide.count(b);
}
static void control_note(const char *what, uint64_t a, uint64_t b, uint32_t x, uint32_t y, uint32_t z, uint32_t w)
{
    if (!control_listing.load(std::memory_order_relaxed)) return;
    std::lock_guard<std::mutex> hold(control_lock);
    if (control_draws) fprintf(control_draws, "%s %016llx %016llx %u %u %u %u\n", what, (unsigned long long)a, (unsigned long long)b, x, y, z, w);
}

static uint64_t submit_key(uint64_t bytes, uint64_t size)
{
    if (!submit_log() || !bytes) return 0;
    uint64_t hash = 1469598103934665603ull;
    const uint8_t *at = (const uint8_t *)(uintptr_t)bytes;
    for (uint64_t i = 0; i < size; i++) hash = (hash ^ at[i]) * 1099511628211ull;
    return hash;
}

// 一个视图在这张纹理上看几层（从 first 起、要 count 层，夹在纹理里）。纹理数组、立方体、三维纹理（按片）能分层；别的答 0
static NSUInteger view_layers(id<MTLTexture> texture, uint32_t mip, uint32_t first, uint32_t count)
{
    NSUInteger all;
    switch (texture.textureType) {
    case MTLTextureType2DArray:
    case MTLTextureType2DMultisampleArray: all = texture.arrayLength; break;
    case MTLTextureTypeCube: all = 6; break;
    case MTLTextureTypeCubeArray: all = texture.arrayLength * 6; break;
    case MTLTextureType3D: all = MAX(texture.depth >> mip, (NSUInteger)1); break;
    default: return 0;
    }
    return MIN((NSUInteger)MAX(count, 1u), all > first ? all - first : 1);
}

// 读不到的顶点（没设、过界）读这一块：256 字节的 0
static id<MTLBuffer> zero_vertices(void)
{
    static id<MTLBuffer> one;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        one = [device() newBufferWithLength:256 options:MTLResourceStorageModePrivate];
        resident(one);
    });
    return one;
}

// 空描述符的替身：一块 64K 的 0（CPU 看得见，系统给的就是清过 0 的），和按形状、格式的 1x1 纹理（建的时候清 0）
static id<MTLBuffer> blank_buffer(void)
{
    static id<MTLBuffer> one;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        one = [device() newBufferWithLength:65536 options:MTLResourceStorageModeShared];
        resident(one);
        enlist(one, Alive::BUFFER);
    });
    return one;
}
// 空的可读写缓冲写进去的东西落在这里：和 blank_buffer 分开，写脏了不连累别的空视图读到的 0
static id<MTLBuffer> scrap_buffer(void)
{
    static id<MTLBuffer> one;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        one = [device() newBufferWithLength:65536 options:MTLResourceStorageModeShared];
        resident(one);
        enlist(one, Alive::BUFFER);
    });
    return one;
}
static id<MTLTexture> blank_texture(uint32_t shape, uint32_t dxgi, bool writable)
{
    static std::mutex lock;
    static NSMutableDictionary *made;
    MTLPixelFormat format = pixel_format(dxgi);
    if (format == MTLPixelFormatInvalid || format_kind(dxgi) == KGPU_FORMAT_DEPTH) format = MTLPixelFormatR32Float;
    std::lock_guard<std::mutex> hold(lock);
    if (!made) made = [NSMutableDictionary new];
    NSString *key = [NSString stringWithFormat:@"%u:%lu:%d", shape, (unsigned long)format, writable];
    id<MTLTexture> texture = made[key];
    if (texture) return texture;
    MTLTextureDescriptor *desc = [MTLTextureDescriptor new];
    desc.pixelFormat = format;
    desc.width = desc.height = 1;
    desc.storageMode = MTLStorageModeShared;
    desc.usage = MTLTextureUsageShaderRead | (writable ? MTLTextureUsageShaderWrite | atomic_usage(format) : 0);
    switch (shape) {
    case KGPU_SHAPE_1D_ARRAY:
    case KGPU_SHAPE_2D_ARRAY: desc.textureType = MTLTextureType2DArray; break;
    case KGPU_SHAPE_2D_MS: desc.textureType = MTLTextureType2DMultisample; break;
    case KGPU_SHAPE_2D_MS_ARRAY: desc.textureType = MTLTextureType2DMultisampleArray; break;
    case KGPU_SHAPE_3D: desc.textureType = MTLTextureType3D; break;
    case KGPU_SHAPE_CUBE: desc.textureType = MTLTextureTypeCube; break;
    case KGPU_SHAPE_CUBE_ARRAY: desc.textureType = MTLTextureTypeCubeArray; break;
    default: desc.textureType = MTLTextureType2D; break;
    }
    if (desc.textureType == MTLTextureType2DMultisample || desc.textureType == MTLTextureType2DMultisampleArray) {
        desc.sampleCount = 4;
        desc.storageMode = MTLStorageModePrivate; // 多重采样的不能放 CPU 看得见的内存，建完让显卡清
        desc.usage |= MTLTextureUsageRenderTarget;
    }
    texture = [device() newTextureWithDescriptor:desc];
    if (!texture) return nil;
    if (desc.storageMode == MTLStorageModeShared) {
        static const uint8_t zeros[16 * 6] = {};
        NSUInteger faces = desc.textureType == MTLTextureTypeCube || desc.textureType == MTLTextureTypeCubeArray ? 6 : 1;
        for (NSUInteger f = 0; f < faces; f++)
            [texture replaceRegion:MTLRegionMake2D(0, 0, 1, 1) mipmapLevel:0 slice:f withBytes:zeros bytesPerRow:16 bytesPerImage:16];
    } else {
        // 另开一条队列：大家用的那条里前面可能有占了位置还没交的，排在它们后面等会等死。一种只清一回
        static id<MTLCommandQueue> aside = [device() newCommandQueue];
        MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
        pass.colorAttachments[0].texture = texture;
        pass.colorAttachments[0].loadAction = MTLLoadActionClear;
        pass.colorAttachments[0].clearColor = MTLClearColorMake(0, 0, 0, 0);
        pass.colorAttachments[0].storeAction = MTLStoreActionStore;
        id<MTLCommandBuffer> once = [aside commandBuffer];
        [[once renderCommandEncoderWithDescriptor:pass] endEncoding];
        [once commit];
        [once waitUntilCompleted];
    }
    resident(texture);
    enlist(texture, Alive::TEXTURE);
    made[key] = texture;
    return texture;
}

// 填描述符那一格给 GPU 读的部分（kgpu.h 的 kgpu_descriptor）。Windows 那一半只为纹理、采样器、类型缓冲来问；
// 别的缓冲、常量缓冲那边自己填 GPU 地址
static unsigned describe(void *raw)
{
    struct kgpu_describe *args = (struct kgpu_describe *)raw;
    struct kgpu_descriptor *d = (struct kgpu_descriptor *)(uintptr_t)args->slot;
    bool typed = d->shift != 0; // 空的缓冲视图：Windows 那一半借 shift 说它是不是类型缓冲
    d->gpu = 0;
    d->shift = 0;
    id object = borrow(d->object);
    if (!object) { // 空的视图：换成全 0 的替身，替身的句柄写回 object（替身留到进程结束，不归这一格管）
        switch (d->kind) {
        case KGPU_DESCRIPTOR_TEXTURE:
        case KGPU_DESCRIPTOR_RW_TEXTURE: {
            id<MTLTexture> stand_in = blank_texture(d->size, d->format, d->kind == KGPU_DESCRIPTOR_RW_TEXTURE);
            d->size = 0;
            if (!stand_in) return STATUS_NOT_SUPPORTED;
            d->object = (uint64_t)(uintptr_t)(__bridge void *)stand_in;
            describe_texture(d, stand_in);
            return STATUS_SUCCESS;
        }
        case KGPU_DESCRIPTOR_BUFFER:
        case KGPU_DESCRIPTOR_RW_BUFFER:
        {
            id<MTLBuffer> stand_in = typed || d->kind == KGPU_DESCRIPTOR_BUFFER ? blank_buffer() : scrap_buffer();
            d->object = (uint64_t)(uintptr_t)(__bridge void *)stand_in;
            d->offset = 0;
            if (!typed) {
                d->gpu = stand_in.gpuAddress;
                return STATUS_SUCCESS;
            }
        }
            object = blank_buffer();
            break;
        case KGPU_DESCRIPTOR_CONSTANTS:
            d->offset = d->gpu = blank_buffer().gpuAddress; // 普通绑定那条路按 offset 找缓冲
            return STATUS_SUCCESS;
        default: return STATUS_SUCCESS;
        }
    }
    switch (d->kind) {
    case KGPU_DESCRIPTOR_TEXTURE:
    case KGPU_DESCRIPTOR_RW_TEXTURE: describe_texture(d, (id<MTLTexture>)object); break;
    case KGPU_DESCRIPTOR_SAMPLER: d->gpu = ((id<MTLSamplerState>)object).gpuResourceID._impl; break;
    case KGPU_DESCRIPTOR_BUFFER:
    case KGPU_DESCRIPTOR_RW_BUFFER: {
        uint32_t first, count;
        id<MTLTexture> view = typed_view((id<MTLBuffer>)object, d->format, d->offset, d->size, d->kind == KGPU_DESCRIPTOR_RW_BUFFER, first, count);
        if (!view) return STATUS_NOT_SUPPORTED;
        d->gpu = view.gpuResourceID._impl;
        d->size = count * format_bytes(d->format); // 着色器从堆里取的时候照这个拦：出了缓冲的、空的都算好了
        d->shift = (uint8_t)__builtin_ctz(format_bytes(d->format));
        break;
    }
    default: return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

static unsigned heap_memory(void *raw)
{
    struct kgpu_heap_memory *args = (struct kgpu_heap_memory *)raw;
    args->buffer = 0;
    id<MTLBuffer> buffer = [device() newBufferWithBytesNoCopy:(void *)(uintptr_t)args->memory length:(NSUInteger)args->bytes
                                                      options:MTLResourceStorageModeShared deallocator:nil];
    if (!buffer) return STATUS_NOT_SUPPORTED;
    resident(buffer);
    args->buffer = give(buffer);
    return STATUS_SUCCESS;
}

// ---- 管线状态 ----

// 类名在 build.sh 里按 dll 改成各自的（KeainiePipeline_d3d12 这样），两份 .so 同在一个进程也不撞
@interface KeainiePipeline : NSObject {
  @public
    std::vector<kdxil::Resource> vertex_resources, fragment_resources, compute_resources; // 着色器要的资源，画之前照根签名找来绑上
    std::vector<kdxil::HeapView> vertex_heaps, fragment_heaps, compute_heaps;            // 着色器从描述符堆里取资源：这几个槽绑当前的堆
    MTLSize threads;                                                                     // 计算着色器一组几个线程
    uint8_t vertex_index[KGPU_INPUT_SLOTS]; // D3D 的输入槽 → Metal 的第几个缓冲位置（网格那条路是它自己那一段的第几个；0xff 是没用到）
    uint32_t vertex_need[KGPU_INPUT_SLOTS]; // 每个槽一个顶点要读到第几个字节（着色器用到的项里最远的那一项的末尾）：视图比这个短就一项都读不到
    bool is_compute;                        // 后台建的时候 compute 先是 nil，靠这个分图形、计算
    uint32_t samples;                       // 图形管线的多重采样数：没有渲染目标时开渲染过程要用
    // 带几何着色器、外壳和域着色器的（拿网格着色器做，见 kdxil::mesh_entry、patch_entry）：几何（或域）着色器的资源、外壳着色器的资源，
    // 一个输入图元几个顶点（或一块面几个控制点）、几何实例数。object_threads 不是 0：曲面细分，物体、网格各一组几条线程
    bool mesh;
    std::vector<kdxil::Resource> geometry_resources, hull_resources;
    uint32_t gs_vertices, gs_instances, object_threads, mesh_threads;
    bool picks_view, picks_layer; // 着色器自己说用第几个视口；顶点着色器自己说画到第几层（几何着色器说的不算，见 kdxil::LAYERS_SLOT）
    uint32_t strip_cut; // 索引条带断开值：1 是 0xffff，2 是 0xffffffff
    int swapped; // 诊断用：换到第几份了（swap_shader）
    std::map<int, id> kept; // 同上，第几份 → 建好的：换回来不用再编；换下来的可能还在显卡上用着
    uint32_t weight;    // 计算着色器的 DXIL 有多少字节：猜它一次要做多久用（line_up）
    bool writes;        // 图形管线：有哪个着色器往可读写资源里写
    uint32_t commutes;  // 计算着色器换着次序做也一样（kdxil::Shader::commutes）
    uint32_t depth_how; // 诊断用：深度比较（D3D12 的数），写深度再加 16
    uint64_t shader_keys[3]; // KEAINIE_D3D12_SUBMIT_LOG 开着时：顶点（或计算）、像素、几何（或域）着色器字节的 FNV-1a（和 KEAINIE_D3D12_DUMP 存的文件名一样）
    os_unfair_lock plan_lock;
    std::vector<std::shared_ptr<const struct Plan>> plans; // 这条管线的着色器要的资源各从根签名的哪一项来，一个根签名一份（plan_for）
    std::shared_ptr<struct LaterBuild> later; // 不是 nullptr：苹果那边的编译放到了后台（later_threads），交命令前要等它建完
}
@property(strong) id<MTLRenderPipelineState> state;
@property(strong) id<MTLRenderPipelineState> cuts; // 走网格那条路、开了断开值的：画以前列表用（kdxil::cut_entries）
@property(strong) id<MTLComputePipelineState> compute;
@property MTLCullMode cull;
@property MTLWinding front;
@property MTLTriangleFillMode fill;
@property MTLDepthClipMode clip;
@property(strong) id<MTLDepthStencilState> depth;
@property(strong) MTLRenderPipelineDescriptor *recipe; // 诊断的换着色器（swap_shader）用；平时是空的
@property(strong) id<MTLDepthStencilState> depth_always; // 诊断的 always 用；没开交完记录时是空的
@property float bias, bias_slope, bias_clamp;
@end
@implementation KeainiePipeline
@end
// 诊断的 hide 能不能跳过这条计算（见 control_frame 前面的说明）
// 查画面用（手册 v5-69）：KEAINIE_D3D12_SWAP 是一个文件夹（Mac 的路径），里面有 <着色器名字>.metal，就拿它顶替翻出来的那份像素或计算着色器；
// 文件改了，跑着的管线当场跟着换（每次绑管线看一眼时间），不用重开程序。名字和 KEAINIE_D3D12_DUMP 存的一样，要开着 KEAINIE_D3D12_SUBMIT_LOG。
// 画面错在一个大着色器里头时，把它按屏幕分成几块、每块换一种算法，或者把读到的贴图直接画出来，一局就能分清是哪一步
static const char *swap_folder(void)
{
    static const char *folder = [] { const char *text = getenv("KEAINIE_D3D12_SWAP"); return text && *text && submit_log() ? text : nullptr; }();
    return folder;
}
static void swap_shader(KeainiePipeline *pipeline)
{
    struct Other { struct timespec seen; id<MTLFunction> function; int serial; std::map<std::string, std::pair<int, id<MTLFunction>>> tried; };
    static std::mutex lock;
    static std::map<uint64_t, Other> others;
    uint64_t key = pipeline->shader_keys[pipeline->is_compute ? 0 : 1];
    char path[1200];
    snprintf(path, sizeof path, "%s/%016llx.metal", swap_folder(), (unsigned long long)key);
    struct stat now;
    if (stat(path, &now)) return;
    std::lock_guard<std::mutex> hold(lock);
    Other &other = others[key];
    NSError *failed = nil;
    if (now.st_mtimespec.tv_sec != other.seen.tv_sec || now.st_mtimespec.tv_nsec != other.seen.tv_nsec) {
        other.seen = now.st_mtimespec;
        NSString *source = [NSString stringWithContentsOfFile:@(path) encoding:NSUTF8StringEncoding error:&failed];
        auto &tried = other.tried[source.UTF8String ?: ""];
        if (!tried.second) {
            id<MTLLibrary> library = source ? [device() newLibraryWithSource:source options:compile_options(32) error:&failed] : nil;
            tried = { (int)other.tried.size(), [library newFunctionWithName:@"keainie_main"] };
            fprintf(submit_log(), "换 %016llx %s\n", (unsigned long long)key, library ? "好" : failed.localizedDescription.UTF8String ?: "读不了");
        }
        if (tried.second) other.serial = tried.first, other.function = tried.second;
    }
    if (!other.function || pipeline->swapped == other.serial) return;
    pipeline->swapped = other.serial;
    failed = nil; // 编得过、只有警告时这里也不是空的
    __strong id &ready = pipeline->kept[other.serial];
    if (!pipeline->kept[0]) pipeline->kept[0] = pipeline->is_compute ? (id)pipeline.compute : (id)pipeline.state;
    if (ready) {
        if (pipeline->is_compute) pipeline.compute = ready;
        else pipeline.state = ready;
        return;
    }
    if (pipeline->is_compute) {
        id<MTLComputePipelineState> state = [device() newComputePipelineStateWithFunction:other.function error:&failed];
        if (state) pipeline.compute = ready = state;
    } else if (pipeline.recipe) {
        MTLRenderPipelineDescriptor *desc = [pipeline.recipe copy];
        desc.fragmentFunction = other.function;
        id<MTLRenderPipelineState> state = [device() newRenderPipelineStateWithDescriptor:desc error:&failed];
        if (state) pipeline.state = ready = state;
    }
    if (failed) fprintf(submit_log(), "换不上 %016llx %s\n", (unsigned long long)key, failed.localizedDescription.UTF8String);
}
// 点了名又不许藏的，记进交完记录（一个着色器一行）：不说出来，「藏了没变化」就分不清是没藏还是不相干
static void control_refused(uint64_t key)
{
    static std::set<uint64_t> told;
    std::lock_guard<std::mutex> hold(control_lock);
    if (submit_log() && told.insert(key).second) fprintf(submit_log(), "不藏 %016llx\n", (unsigned long long)key);
}
static bool control_hidden_compute(KeainiePipeline *pipeline)
{
    if (!control_hidden(pipeline->shader_keys[0], 0)) return false;
    bool safe = pipeline->compute_heaps.empty();
    for (const kdxil::Resource &r : pipeline->compute_resources)
        if (r.cls == kdxil::CLASS_UAV && (r.buffer || r.shape == 10)) safe = false;
    if (!safe) control_refused(pipeline->shader_keys[0]);
    return safe;
}

static void say(struct kgpu_pipeline_create *args, NSString *what)
{
    snprintf(args->error, sizeof args->error, "%s", what.UTF8String);
}

// D3D12_COMPARISON_FUNC（1 从不 … 8 总是）、D3D12_STENCIL_OP（1 保留 … 8 减一回绕）→ Metal
static MTLCompareFunction compare_function(uint32_t f)
{
    static const MTLCompareFunction table[] = { MTLCompareFunctionAlways, MTLCompareFunctionNever, MTLCompareFunctionLess, MTLCompareFunctionEqual,
                                                MTLCompareFunctionLessEqual, MTLCompareFunctionGreater, MTLCompareFunctionNotEqual,
                                                MTLCompareFunctionGreaterEqual, MTLCompareFunctionAlways };
    return table[f < 9 ? f : 0];
}
static MTLStencilOperation stencil_operation(uint32_t op)
{
    static const MTLStencilOperation table[] = { MTLStencilOperationKeep, MTLStencilOperationKeep, MTLStencilOperationZero, MTLStencilOperationReplace,
                                                 MTLStencilOperationIncrementClamp, MTLStencilOperationDecrementClamp, MTLStencilOperationInvert,
                                                 MTLStencilOperationIncrementWrap, MTLStencilOperationDecrementWrap };
    return table[op < 9 ? op : 0];
}
// 深度没开：D3D12 既不测也不写（不是「测了总过」那么简单：写也关掉）
static id<MTLDepthStencilState> depth_state(const struct kgpu_pipeline_create *args, MTLPixelFormat format)
{
    MTLDepthStencilDescriptor *d = [MTLDepthStencilDescriptor new];
    if (format != MTLPixelFormatInvalid && args->depth_enable) {
        d.depthCompareFunction = compare_function(args->depth_func);
        d.depthWriteEnabled = args->depth_write != 0;
    }
    if (has_stencil(format) && args->stencil_enable) {
        MTLStencilDescriptor *front = [MTLStencilDescriptor new], *back = [MTLStencilDescriptor new];
        front.stencilFailureOperation = stencil_operation(args->front_fail);
        front.depthFailureOperation = stencil_operation(args->front_depth_fail);
        front.depthStencilPassOperation = stencil_operation(args->front_pass);
        front.stencilCompareFunction = compare_function(args->front_func);
        back.stencilFailureOperation = stencil_operation(args->back_fail);
        back.depthFailureOperation = stencil_operation(args->back_depth_fail);
        back.depthStencilPassOperation = stencil_operation(args->back_pass);
        back.stencilCompareFunction = compare_function(args->back_func);
        front.readMask = back.readMask = args->stencil_read_mask & 0xff;
        front.writeMask = back.writeMask = args->stencil_write_mask & 0xff;
        d.frontFaceStencil = front;
        d.backFaceStencil = back;
    }
    return [device() newDepthStencilStateWithDescriptor:d];
}

// 编译日志（诊断用，手册 v5-60）：KEAINIE_D3D12_COMPILE_LOG=<Mac 上的文件> 时，每次让系统编着色器、建管线，去之前写一行「开始」、回来写一行「结束」带毫秒。
// 有开始没结束的，就是系统那边没回来的（编译服务卡住了，或者进程正好在那时被停掉）；着色器的号和 KEAINIE_D3D12_DUMP 存的文件名是同一个摘要。平常不设，不写
struct CompileNote {
    static FILE *file()
    {
        static FILE *opened = [] {
            const char *path = getenv("KEAINIE_D3D12_COMPILE_LOG");
            return path && *path ? fopen(path, "a") : (FILE *)nullptr;
        }();
        return opened;
    }
    static std::mutex &lock()
    {
        static std::mutex one;
        return one;
    }
    static uint64_t digest(uint64_t bytes, uint64_t size)
    {
        uint64_t hash = 1469598103934665603ull; // FNV-1a，和存着色器时的名字一样
        for (uint64_t i = 0; i < size; i++) hash = (hash ^ ((const uint8_t *)(uintptr_t)bytes)[i]) * 1099511628211ull;
        return hash;
    }
    unsigned number = 0;
    CFAbsoluteTime started = 0;
    CompileNote(const char *what, uint64_t bytes = 0, uint64_t size = 0)
    {
        if (!file()) return;
        static unsigned count;
        uint64_t thread = 0;
        pthread_threadid_np(NULL, &thread);
        uint64_t hash = bytes && size ? digest(bytes, size) : 0;
        std::lock_guard<std::mutex> hold(lock());
        number = ++count;
        started = CFAbsoluteTimeGetCurrent();
        if (hash) fprintf(file(), "开始 %u 线程 %llu %s %016llx\n", number, thread, what, hash);
        else fprintf(file(), "开始 %u 线程 %llu %s\n", number, thread, what);
        fflush(file());
    }
    ~CompileNote()
    {
        if (!number) return;
        std::lock_guard<std::mutex> hold(lock());
        static CFAbsoluteTime first = started; // 头一条记录开始的时刻；「在几秒」是这一条结束时离它多久
        CFAbsoluteTime now = CFAbsoluteTimeGetCurrent();
        fprintf(file(), "结束 %u %.0f 毫秒 在 %.1f 秒\n", number, (now - started) * 1000.0, now - first);
        fflush(file());
    }
};

// 最近编过的着色器留着（手册 v5-61）。程序建管线时同一个着色器会一用再用（同一个顶点着色器配几十种状态）：影之刃零一次预编里
// 编着色器库 110425 次，不同的只有 49695 个。系统按源码存的磁盘缓存有上限（库和管线各约 2 GB，满了就不再收），指望不上它接住重复的；
// 接不住时每个重复的都要重翻、重编一遍（平均 40 毫秒线程时间）。只留最近 256 个：那一次里能接住 88% 的重复，全留也只多接 12%，
// 而一个库在进程里占一百多 KB，四万多个全留要几个 GB。
// 键是着色器字节的两个互不相干的 64 位摘要加长度；值是翻译的结果（源码编完就丢）和编好的函数，编不成的也留着（连同原因），免得每次重试。
struct CompiledShader {
    uint64_t key[3] = {}; // 着色器字节的摘要（compiled_shader 填）
    std::mutex building; // 头一个来的拿着它翻、编，同时来要同一个的等它
    bool translated = false, compiled = false;
    kdxil::Shader shader;        // 翻译的结果；编完以后源码清掉，只留资源、输入输出这些
    kdxil::Options options = shader_options(); // 按什么选项翻的（重翻的时候要一样）
    std::vector<uint8_t> dxil;   // 后台编的：着色器字节的一份拷贝（程序建完管线可以把它放了），编的时候再翻一遍拿源码
    id<MTLFunction> function = nil;
    std::string entry;   // 存盘用的名字：源码和编译选项的摘要，也是编出来的入口函数的名字
    bool keep = false;   // 系统的缓存没接住它：用它的管线值得自己存一份
    std::string problem; // 翻不成、编不成时说给程序的原因（不带「哪种着色器」的前缀）
};
struct ShaderKey {
    uint64_t a, b, size;
    bool operator<(const ShaderKey &o) const { return a != o.a ? a < o.a : b != o.b ? b < o.b : size < o.size; }
};
static const size_t COMPILED_SHADERS_KEPT = 256;
static std::shared_ptr<CompiledShader> compiled_shader(uint64_t bytes, uint64_t size, uint64_t variant = 0)
{
    static std::mutex lock;
    static std::map<ShaderKey, std::pair<std::shared_ptr<CompiledShader>, uint64_t>> kept; // 值的第二项：最近一次用是第几次
    static uint64_t uses;
    ShaderKey key = { 1469598103934665603ull, 0x9e3779b97f4a7c15ull, size };
    const uint8_t *at = (const uint8_t *)(uintptr_t)bytes;
    for (uint64_t i = 0; i < size; i++) {
        key.a = (key.a ^ at[i]) * 1099511628211ull;                           // FNV-1a
        key.b = (key.b + at[i] + 1) * 0xff51afd7ed558ccdull, key.b ^= key.b >> 29; // 另一路：乘完把高位折下来
    }
    key.b ^= variant * 0x9e3779b97f4a7c15ull; // 同一个着色器按不同选项翻的各存各的
    std::lock_guard<std::mutex> hold(lock);
    auto found = kept.find(key);
    if (found != kept.end()) {
        found->second.second = ++uses;
        return found->second.first;
    }
    if (kept.size() >= COMPILED_SHADERS_KEPT) {
        auto oldest = kept.begin();
        for (auto one = kept.begin(); one != kept.end(); ++one)
            if (one->second.second < oldest->second.second) oldest = one;
        kept.erase(oldest); // 正拿着它的线程、等着后台编的管线手里还有一份，不会用到一半没了
    }
    auto made = std::make_shared<CompiledShader>();
    made->key[0] = key.a, made->key[1] = key.b, made->key[2] = key.size;
    kept[key] = { made, ++uses };
    return made;
}

#include "store.h"

// 照翻译器说的最低版本编（见 kdxil::Shader::msl_version）。它少报了、这一版里没有的写法，编不过就按 3.1 再来一次，并且说一声：
// 不出声的话只会慢一点，谁也不知道该去补哪一处
static id<MTLLibrary> library_from(NSString *source, unsigned version, bool keeps_nan, NSError **failed)
{
    id<MTLLibrary> library = [device() newLibraryWithSource:source options:compile_options(version, keeps_nan) error:failed];
    if (library || version >= 31) return library;
    NSString *why = (*failed).localizedDescription;
    library = [device() newLibraryWithSource:source options:compile_options(31, keeps_nan) error:failed];
    static std::atomic<unsigned> told;
    if (library && told++ < 3) fprintf(stderr, "keainie-d3d12: 着色器按 Metal %u.%u 版编不过，按 3.1 版编过了（翻译器少报了版本）：%s\n", version / 10, version % 10, why.UTF8String ?: "");
    return library;
}

// 苹果那边编着色器库：翻出来的源码交给系统。调之前拿着 compiled->building，源码在 compiled->shader.msl
static void compile_library(CompiledShader &compiled, uint64_t note_bytes, uint64_t note_size)
{
    NSError *failed = nil;
    NSString *source = with_entry(compiled.shader.msl, compiled.entry);
    // 探路用（手册 v5-60）：KEAINIE_D3D12_FRESH_SHADERS 设了，就在源码末尾加一行随机注释。系统按源码把编好的着色器存在磁盘上（v5-48 量的），
    // 第二次起根本不去编；量「第一次用」的时间、看系统的编译服务怎么涨怎么退时，要让缓存帮不上。
    // 平常不设；交完记录的控制文件写 fresh 1 是从那一刻起才这样
    static const bool fresh = getenv("KEAINIE_D3D12_FRESH_SHADERS") != nullptr;
    if (fresh || control_fresh.load(std::memory_order_relaxed)) source = [source stringByAppendingFormat:@"\n// %u %u\n", arc4random(), arc4random()];
    id<MTLLibrary> library;
    const CFAbsoluteTime started = CFAbsoluteTimeGetCurrent();
    {
        CompileNote note("着色器库", note_bytes, note_size);
        library = library_from(source, compiled.shader.msl_version, compiled.shader.keeps_nan, &failed);
    }
    if (library) {
        compiled.keep = (CFAbsoluteTimeGetCurrent() - started) * 1000 >= store.slow;
        compiled.function = [library newFunctionWithName:@(compiled.entry.c_str())];
        if (!compiled.function) compiled.problem = "编出来的库里没有入口函数";
    } else compiled.problem = std::string("翻出来的 Metal 编不过：") + (failed.localizedDescription.UTF8String ?: "");
    compiled.compiled = true;
    compiled.shader.msl.clear(); // 源码一百多 KB，编完用不着了
    compiled.shader.msl.shrink_to_fit();
}

// 管线放到后台建（手册 v5-62）：建管线时只翻译（要拿资源、输入输出，翻不了当场答错），苹果那边的编译和建管线放到后台，
// 建管线马上答成功；交命令之前，这批命令要用的管线没建好就当场建（插到最前），在后台建着就等它。
// 凭什么：大游戏开头一口气建几万个管线，程序等着每一个答完。影之刃零全新编要二十多分钟、进不了主菜单；放到后台以后两分钟过了
// 这一关、进了主菜单，交命令前等管线一共 0.9 秒、最长一次 0.18 秒。
// 只在一口气建一大堆的时候才这样。平常照真 Windows，建完才答（v5-70）：引擎在别的线程上建，把「答了」当成「可以画了」，没答之前先不画
// 那样东西；先答了它就拿去画，交命令时整条停下来等。影之刃零过检查点停过 1.96 秒，里面等一条还在编的管线 1.33 秒。
// 后台几个线程：默认 CPU 核数的一半（编译真正花在系统的编译服务里，它自己再分核）；KEAINIE_D3D12_LATER_PIPELINES 可以改，
// 给了 0 以上的数就一律先答再建（0 是只在用到时建），-1 是一律当场编完（比对、查毛病用）
static const char *later_asked()
{
    static const char *const v = getenv("KEAINIE_D3D12_LATER_PIPELINES");
    return v && *v ? v : nullptr;
}
static int later_threads()
{
    static const int threads = later_asked() ? atoi(later_asked()) : (int)MAX(1L, sysconf(_SC_NPROCESSORS_ONLN) / 2);
    return threads;
}
// 这一条要不要先答再建。程序的线程等我们建管线等掉的时间记成一笔账，每过一秒消掉四秒（四个线程一直在等，还算平常）；欠到二十秒，
// 就是一口气在建一大堆（十几个线程一起等，两秒就到），改成先答；建管线的来得慢了（一秒不到五十条）再改回来
struct LaterRush {
    std::mutex lock;
    CFAbsoluteTime since = 0, second = 0;
    double owed = 0;
    unsigned asked = 0;
    std::atomic<bool> rush{ false }; // 存盘的那边不拿锁也看
    bool put_off(CFAbsoluteTime now)
    {
        if (later_asked()) return true;
        std::lock_guard<std::mutex> hold(lock);
        asked++;
        if (now - second > 1) {
            if (rush && asked < 50 * (now - second)) rush = false, owed = 0;
            second = now;
            asked = 0;
        }
        return rush;
    }
    void waited(CFAbsoluteTime from, CFAbsoluteTime to)
    {
        std::lock_guard<std::mutex> hold(lock);
        owed = MAX(0.0, owed - (to - since) * 4) + (to - from);
        since = to;
        if (owed > 20) rush = true;
    }
};
static LaterRush later_rush;
static bool store_rushing(void) { return later_rush.rush; }
struct LaterBuild {
    std::mutex lock;
    std::condition_variable finished;
    int phase = 0; // 0 排着队，1 有线程在建，2 建完（成不成都算）
    std::function<void()> work;
};
static std::mutex later_lock;
static std::condition_variable later_wake;
static std::deque<std::weak_ptr<LaterBuild>> later_queue; // 管线放掉了就不用建了
static std::atomic<uint32_t> later_failed{ 0 };
static thread_local bool later_worker; // 这条线程是后台建管线的：几条一起在建，一条里头就不再分
static void later_run(const std::shared_ptr<LaterBuild> &build) // 拿到 phase 1 的线程调
{
    @autoreleasepool {
        build->work();
    }
    std::lock_guard<std::mutex> hold(build->lock);
    build->work = nullptr; // 里面拿着着色器和描述，建完放掉
    build->phase = 2;
    build->finished.notify_all();
}
static void later_ready(const std::shared_ptr<LaterBuild> &build) // 用之前：没开始就自己建，在建就等，建完直接回
{
    std::unique_lock<std::mutex> hold(build->lock);
    if (build->phase == 2) return;
    CompileNote note(build->phase == 0 ? "等管线（自己建）" : "等管线（后台在建）");
    if (build->phase == 0) {
        build->phase = 1;
        hold.unlock();
        later_run(build);
        return;
    }
    build->finished.wait(hold, [&] { return build->phase == 2; });
}
static void later_urgent(const std::vector<std::shared_ptr<LaterBuild>> &builds)
{
    if (later_threads() > 0) {
        std::lock_guard<std::mutex> hold(later_lock);
        for (auto one = builds.rbegin(); one != builds.rend(); ++one) later_queue.push_front(*one);
        later_wake.notify_all();
    }
    for (const auto &build : builds) later_ready(build);
}
static void later_add(const std::shared_ptr<LaterBuild> &build)
{
    if (CFAbsoluteTime now = CFAbsoluteTimeGetCurrent(); !later_rush.put_off(now)) {
        build->phase = 1; // 还没有别人知道它，不用锁
        later_run(build);
        later_rush.waited(now, CFAbsoluteTimeGetCurrent());
        return;
    }
    static std::once_flag started;
    std::call_once(started, [] {
        for (int i = 0; i < later_threads(); i++) {
            std::thread([] {
                pthread_set_qos_class_self_np(QOS_CLASS_UTILITY, 0); // 比画画、程序自己的线程让一步
                later_worker = true;
                for (;;) {
                    std::shared_ptr<LaterBuild> build;
                    {
                        std::unique_lock<std::mutex> hold(later_lock);
                        later_wake.wait(hold, [] { return !later_queue.empty(); });
                        build = later_queue.front().lock();
                        later_queue.pop_front();
                    }
                    if (!build) continue;
                    {
                        std::lock_guard<std::mutex> hold(build->lock);
                        if (build->phase != 0) continue; // 已经被要用的线程拿去建了
                        build->phase = 1;
                    }
                    later_run(build);
                }
            }).detach();
        }
    });
    if (later_threads() <= 0) return;
    std::lock_guard<std::mutex> hold(later_lock);
    later_queue.push_back(build);
    later_wake.notify_one();
}

// 翻译（当场做：要拿资源、输入输出）。later 是 false 时连苹果那边一起编完；是 true 时留一份字节，编放到 shader_compile。
// 翻不成、编不成答 nullptr，原因写进 args
static std::shared_ptr<CompiledShader> shader_translate(struct kgpu_pipeline_create *args, const char *which, uint64_t bytes, uint64_t size,
                                                       kdxil::Shader &shader, bool later, const kdxil::Options &options = shader_options())
{
    const uint64_t variant = options.layer_from << 4 | options.view_from << 6 | (options.masked ? 2 | (uint64_t)options.sample_mask << 32 : 0) | (options.many ? 4 : 0) | (options.alpha_mask ? 8 : 0) | (uint64_t)(options.targets & 0xffff) << 8;
    std::shared_ptr<CompiledShader> compiled = compiled_shader(bytes, size, variant);
    std::lock_guard<std::mutex> hold(compiled->building);
    if (!compiled->translated) {
        compiled->translated = true;
        compiled->options = options;
        std::string error;
        const StoreKey key = { compiled->key[0], compiled->key[1], compiled->key[2] };
        const bool known = store_translated(key, compiled->shader, compiled->entry); // 以前翻过：译文等真要编时再翻
        bool translated = known;
        if (!known) {
            CompileNote note("翻译", bytes, size);
            translated = kdxil::translate((const void *)(uintptr_t)bytes, (size_t)size, compiled->shader, error, compiled->options);
        }
        if (!translated) {
            compiled->problem = "翻不了：" + error;
        } else if (!compiled->shader.missing.empty()) {
            compiled->problem = "翻译还不会：";
            for (const std::string &what : compiled->shader.missing) compiled->problem += what + "；";
        } else if (!known) compiled->entry = entry_name(compiled->shader.msl, compiled->shader.msl_version, compiled->shader.keeps_nan);
        for (const std::string &note : compiled->shader.notes) fprintf(stderr, "keainie-d3d12: 着色器 %016llx：%s\n", (unsigned long long)key.a, note.c_str());
        if (translated && !known) store_translation(key, compiled->shader, compiled->entry);
        if (compiled->problem.empty() && later) {
            compiled->dxil.assign((const uint8_t *)(uintptr_t)bytes, (const uint8_t *)(uintptr_t)bytes + size);
            compiled->shader.msl.clear(); // 后台编的时候再翻一遍，排队时不留一百多 KB 的源码
            compiled->shader.msl.shrink_to_fit();
        }
    }
    if (compiled->problem.empty() && !later && !compiled->compiled) {
        if (compiled->shader.msl.empty()) { // 以前按后台编翻过、源码丢了，或者翻译结果是从盘上拿的
            std::string error;
            kdxil::Shader again;
            kdxil::translate((const void *)(uintptr_t)bytes, (size_t)size, again, error, compiled->options);
            compiled->shader.msl = std::move(again.msl);
        }
        compile_library(*compiled, bytes, size);
        compiled->dxil.clear();
        compiled->dxil.shrink_to_fit();
    }
    if (!compiled->problem.empty()) {
        say(args, [NSString stringWithFormat:@"%@ %@", @(which), @(compiled->problem.c_str())]); // %s 按系统默认编码读，不是 UTF-8
        return nullptr;
    }
    shader = compiled->shader;
    return compiled;
}
// 后台编：拿着翻译结果编苹果那边的库（别的管线可能已经编过同一个）。编不成答 nil，原因在 compiled->problem
static id<MTLFunction> shader_compile(CompiledShader &compiled)
{
    std::lock_guard<std::mutex> hold(compiled.building);
    if (!compiled.compiled && compiled.problem.empty())
        if (id<MTLFunction> kept = store_function(compiled.entry)) compiled.function = kept, compiled.compiled = compiled.keep = true;
    if (!compiled.compiled && compiled.problem.empty()) {
        std::string error;
        kdxil::Shader again;
        if (!kdxil::translate(compiled.dxil.data(), compiled.dxil.size(), again, error, compiled.options)) compiled.problem = "第二遍翻不了：" + error;
        else {
            compiled.shader.msl = std::move(again.msl);
            compile_library(compiled, (uint64_t)(uintptr_t)compiled.dxil.data(), compiled.dxil.size());
        }
        compiled.dxil.clear();
        compiled.dxil.shrink_to_fit();
    }
    return compiled.function;
}
// 两个着色器一起编。都没编过的时候（一招头一次出，程序当场等着要），一个接一个就是白等短的那一个：60 毫秒接着 150 毫秒
static void shader_compile_both(CompiledShader &one, CompiledShader &other)
{
    if (later_worker) return;
    dispatch_group_t group = dispatch_group_create();
    dispatch_group_async(group, dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
        @autoreleasepool {
            shader_compile(one);
        }
    });
    shader_compile(other);
    dispatch_group_wait(group, DISPATCH_TIME_FOREVER);
}
static std::mutex mesh_lock;
static std::map<std::string, id<MTLFunction>> mesh_functions;
static id<MTLFunction> mesh_function(const std::string &source, unsigned version, bool keeps_nan, std::string &problem, bool &keep)
{
    const std::string entry = entry_name(source, version, keeps_nan);
    keep = true; // 网格着色器很少，都存
    if (id<MTLFunction> kept = store_function(entry)) return kept;
    {
        std::lock_guard<std::mutex> hold(mesh_lock);
        auto found = mesh_functions.find(source);
        if (found != mesh_functions.end()) return found->second;
    }
    NSError *failed = nil;
    id<MTLLibrary> library;
    {
        CompileNote note("网格着色器库");
        library = library_from(with_entry(source, entry), version, keeps_nan, &failed);
    }
    id<MTLFunction> function = [library newFunctionWithName:@(entry.c_str())];
    if (!function) {
        problem = std::string("网格着色器编不过：") + (failed.localizedDescription.UTF8String ?: "");
        if (getenv("KEAINIE_D3D12_COMPILE_LOG")) fprintf(stderr, "%s\n%s\n", problem.c_str(), source.c_str());
        return nil;
    }
    std::lock_guard<std::mutex> hold(mesh_lock);
    if (mesh_functions.size() > 256) mesh_functions.clear();
    mesh_functions[source] = function;
    return function;
}
// 网格管线的描述照普通渲染管线的抄：渲染目标、混合、深度模板格式、采样数
static MTLMeshRenderPipelineDescriptor *mesh_descriptor(MTLRenderPipelineDescriptor *desc, id<MTLFunction> object, unsigned payload, id<MTLFunction> mesh, id<MTLFunction> fragment)
{
    MTLMeshRenderPipelineDescriptor *m = [MTLMeshRenderPipelineDescriptor new];
    if (object) m.objectFunction = object, m.payloadMemoryLength = payload;
    m.meshFunction = mesh;
    m.fragmentFunction = fragment;
    for (NSUInteger i = 0; i < KGPU_MAX_TARGETS; i++) [m.colorAttachments setObject:desc.colorAttachments[i] atIndexedSubscript:i];
    m.depthAttachmentPixelFormat = desc.depthAttachmentPixelFormat;
    m.stencilAttachmentPixelFormat = desc.stencilAttachmentPixelFormat;
    m.rasterSampleCount = desc.rasterSampleCount;
    m.alphaToCoverageEnabled = desc.alphaToCoverageEnabled;
    return m;
}
// 走网格那条路的管线除了像素着色器还要什么：源码（object 只有曲面细分才有，payload 是它交给网格的字节数）、照哪一版编
struct MeshSource {
    std::string object, mesh;
    unsigned payload = 0, version = 0;
    bool keeps_nan = false;
};
static id<MTLRenderPipelineState> mesh_state(MTLRenderPipelineDescriptor *desc, const MeshSource &source, id<MTLFunction> fragment, std::string &problem)
{
    bool keep = true;
    id<MTLFunction> mesh = mesh_function(source.mesh, source.version, source.keeps_nan, problem, keep);
    id<MTLFunction> object = !mesh || source.object.empty() ? nil : mesh_function(source.object, source.version, source.keeps_nan, problem, keep);
    if (!mesh || (!object && !source.object.empty())) return nil;
    std::vector<std::string> names = { mesh.name.UTF8String };
    if (object) names.push_back(object.name.UTF8String);
    const std::string before = object ? names[0] + "," + names[1] : names[0];
    if (fragment) names.push_back(fragment.name.UTF8String);
    const std::string key = store_render_key(desc, before, fragment ? names.back() : "", true);
    if (id<MTLRenderPipelineState> kept = store_pipeline(key, "网格渲染管线", [&](StoreShelf &shelf) -> id<MTLRenderPipelineState> {
            id<MTLFunction> first = [shelf.library newFunctionWithName:mesh.name], second = fragment ? [shelf.library newFunctionWithName:fragment.name] : nil;
            id<MTLFunction> before = object ? [shelf.library newFunctionWithName:object.name] : nil;
            if (!first || (fragment && !second) || (object && !before)) return nil;
            MTLMeshRenderPipelineDescriptor *m = mesh_descriptor(desc, before, source.payload, first, second);
            m.binaryArchives = @[ shelf.archive ];
            return [device() newRenderPipelineStateWithMeshDescriptor:m options:MTLPipelineOptionFailOnBinaryArchiveMiss reflection:nil error:nil];
        }))
        return kept;
    CompileNote note("网格渲染管线");
    MTLMeshRenderPipelineDescriptor *m = mesh_descriptor(desc, object, source.payload, mesh, fragment);
    NSError *failed = nil;
    id<MTLRenderPipelineState> state = store_build(key, names, keep,
        [&](id<MTLBinaryArchive> from, NSError **why) {
            m.binaryArchives = from ? @[ from ] : nil;
            return [device() newRenderPipelineStateWithMeshDescriptor:m options:MTLPipelineOptionNone reflection:nil error:why];
        },
        [&](id<MTLBinaryArchive> into, NSError **why) { return [into addMeshRenderPipelineFunctionsWithDescriptor:m error:why]; }, &failed);
    if (!state) problem = std::string("Metal 建不出网格管线：") + (failed.localizedDescription.UTF8String ?: "");
    return state;
}
// 几个着色器各翻成一个普通函数，拼进一个入口（kdxil::mesh_entry、patch_entry）：资源的号一个接着一个，不重
struct Joiner {
    kdxil::Options options = shader_options();
    std::string problem;
    bool add(const char *what, uint64_t code, uint64_t bytes, const std::string &name_space, kdxil::Shader &made)
    {
        options.function = true, options.name_space = name_space;
        made = kdxil::Shader();
        std::string error;
        CompileNote note("翻译（拼成网格着色器的）", code, bytes);
        if (!kdxil::translate((const void *)(uintptr_t)code, (size_t)bytes, made, error, options)) problem = std::string(what) + "翻不了：" + error;
        for (const std::string &one : made.missing) problem += std::string(what) + "还不会：" + one + "；";
        return problem.empty();
    }
    void after(const kdxil::Shader &s) // 后面的接着数
    {
        options.first_fact += s.facts;
        for (const kdxil::Resource &r : s.resources) {
            unsigned &first = r.cls == kdxil::CLASS_SAMPLER ? options.first_sampler : r.buffer ? options.first_buffer : options.first_texture;
            first = MAX(first, r.slot + 1);
        }
    }
};
// 外壳着色器分几段翻（kdxil::Shader::parts），用的是同一套资源：同一个资源占同一个位置，一起绑一回；声明得不一样的（有的段拿它比较采样）
// 那一段另占一套
static bool join_hull(Joiner &join, uint64_t code, uint64_t bytes, std::vector<kdxil::Shader> &hull, std::vector<kdxil::Resource> &resources)
{
    const kdxil::Options start = join.options;
    unsigned facts = start.first_fact;
    std::map<std::string, std::string> taken; // [[buffer(3)]] → 整个声明
    const auto place = [](const std::string &param) { return param.substr(param.find("[[")); };
    hull.resize(1);
    for (unsigned part = 0; part < MAX(hull[0].parts, 1u); part++) {
        if (part) hull.emplace_back();
        kdxil::Shader &made = hull.back();
        const kdxil::Options all = join.options; // 前面几段都没占的
        for (bool apart : { false, true }) {
            if (!apart) join.options = start;
            else join.options = all;
            join.options.first_fact = facts, join.options.part = part;
            if (!join.add("外壳着色器", code, bytes, part ? "kc" + std::to_string(part) : "khs", made)) return false;
            if (std::none_of(made.params.begin(), made.params.end(), [&](const std::string &p) { return taken.count(place(p)) && taken[place(p)] != p; })) break;
        }
        for (const std::string &p : made.params) taken[place(p)] = p;
        facts += made.facts;
        join.options = all;
        join.after(made);
        join.options.first_fact = facts;
        for (const kdxil::Resource &r : made.resources) {
            const auto had = std::find_if(resources.begin(), resources.end(), [&](const kdxil::Resource &o) {
                return o.slot == r.slot && (o.cls == kdxil::CLASS_SAMPLER) == (r.cls == kdxil::CLASS_SAMPLER) && o.buffer == r.buffer;
            });
            if (had == resources.end()) resources.push_back(r);
            else had->facts.insert(had->facts.end(), r.facts.begin(), r.facts.end());
        }
    }
    join.options.part = 0;
    return true;
}
// 普通的渲染管线、计算管线：先看存着的，没有再编函数、建管线
static id<MTLRenderPipelineState> render_state(MTLRenderPipelineDescriptor *desc, CompiledShader &vs, CompiledShader *ps, std::string &problem)
{
    const std::string key = store_render_key(desc, vs.entry, ps ? ps->entry : "", false);
    if (id<MTLRenderPipelineState> kept = store_pipeline(key, "渲染管线", [&](StoreShelf &shelf) -> id<MTLRenderPipelineState> {
            MTLRenderPipelineDescriptor *d = [desc copy];
            d.vertexFunction = [shelf.library newFunctionWithName:@(vs.entry.c_str())];
            d.fragmentFunction = ps ? [shelf.library newFunctionWithName:@(ps->entry.c_str())] : nil;
            if (!d.vertexFunction || (ps && !d.fragmentFunction)) return nil;
            desc.vertexFunction = d.vertexFunction, desc.fragmentFunction = d.fragmentFunction; // 换着色器的诊断（swap_shader）拿它再建一条
            d.binaryArchives = @[ shelf.archive ];
            return [device() newRenderPipelineStateWithDescriptor:d options:MTLPipelineOptionFailOnBinaryArchiveMiss reflection:nil error:nil];
        }))
        return kept;
    if (ps) shader_compile_both(vs, *ps);
    id<MTLFunction> v = shader_compile(vs), f = ps ? shader_compile(*ps) : nil;
    if (!v || (ps && !f)) {
        problem = !v ? vs.problem : ps->problem;
        return nil;
    }
    desc.vertexFunction = v;
    desc.fragmentFunction = f;
    std::vector<std::string> names = { vs.entry };
    if (ps) names.push_back(ps->entry);
    NSError *failed = nil;
    CompileNote note("渲染管线");
    id<MTLRenderPipelineState> state = store_build(key, names, vs.keep || (ps && ps->keep),
        [&](id<MTLBinaryArchive> from, NSError **why) {
            desc.binaryArchives = from ? @[ from ] : nil;
            return [device() newRenderPipelineStateWithDescriptor:desc error:why];
        },
        [&](id<MTLBinaryArchive> into, NSError **why) { return [into addRenderPipelineFunctionsWithDescriptor:desc error:why]; }, &failed);
    desc.binaryArchives = nil; // 描述会留着（换着色器的诊断），别拉着那一格不放
    if (!state) problem = failed.localizedDescription.UTF8String ?: "";
    return state;
}
static id<MTLComputePipelineState> compute_state(CompiledShader &code, std::string &problem)
{
    if (id<MTLComputePipelineState> kept = store_pipeline(code.entry, "计算管线", [&](StoreShelf &shelf) -> id<MTLComputePipelineState> {
            id<MTLFunction> function = [shelf.library newFunctionWithName:@(code.entry.c_str())];
            if (!function) return nil; // 描述里填 nil，Metal 直接停掉程序
            MTLComputePipelineDescriptor *d = [MTLComputePipelineDescriptor new];
            d.computeFunction = function;
            d.binaryArchives = @[ shelf.archive ];
            return [device() newComputePipelineStateWithDescriptor:d options:MTLPipelineOptionFailOnBinaryArchiveMiss reflection:nil error:nil];
        }))
        return kept;
    id<MTLFunction> function = shader_compile(code);
    if (!function) {
        problem = code.problem;
        return nil;
    }
    MTLComputePipelineDescriptor *desc = [MTLComputePipelineDescriptor new];
    desc.computeFunction = function;
    NSError *failed = nil;
    CompileNote note("计算管线");
    id<MTLComputePipelineState> state = store_build(code.entry, { code.entry }, code.keep,
        [&](id<MTLBinaryArchive> from, NSError **why) {
            desc.binaryArchives = from ? @[ from ] : nil;
            return [device() newComputePipelineStateWithDescriptor:desc options:MTLPipelineOptionNone reflection:nil error:why];
        },
        [&](id<MTLBinaryArchive> into, NSError **why) { return [into addComputePipelineFunctionsWithDescriptor:desc error:why]; }, &failed);
    if (!state) problem = failed.localizedDescription.UTF8String ?: "";
    return state;
}
static void later_failure(const char *what, const std::string &why)
{
    if (later_failed++ < 5) fprintf(stderr, "keainie-d3d12: 后台建的%s没建成：%s\n", what, why.c_str());
}

// 混合因子（D3D12_BLEND 的数 → Metal）。对透明度那一路，*_COLOR 用的是透明度，两边一样
// 命令列表开头的混合因子（OMSetBlendFactor 之前）：真 Windows 是 {1, 1, 1, 1}（探针 stream_blend 的 nofactor）
#define BLEND_FACTOR_START 1.0f, 1.0f, 1.0f, 1.0f
static bool blend_factor(uint32_t d3d, MTLBlendFactor &out)
{
    switch (d3d) {
    case 1: out = MTLBlendFactorZero; return true;
    case 2: out = MTLBlendFactorOne; return true;
    case 3: out = MTLBlendFactorSourceColor; return true;
    case 4: out = MTLBlendFactorOneMinusSourceColor; return true;
    case 5: out = MTLBlendFactorSourceAlpha; return true;
    case 6: out = MTLBlendFactorOneMinusSourceAlpha; return true;
    case 7: out = MTLBlendFactorDestinationAlpha; return true;
    case 8: out = MTLBlendFactorOneMinusDestinationAlpha; return true;
    case 9: out = MTLBlendFactorDestinationColor; return true;
    case 10: out = MTLBlendFactorOneMinusDestinationColor; return true;
    case 11: out = MTLBlendFactorSourceAlphaSaturated; return true;
    case 14: out = MTLBlendFactorBlendColor; return true;
    case 15: out = MTLBlendFactorOneMinusBlendColor; return true;
    case 16: out = MTLBlendFactorSource1Color; return true;
    case 17: out = MTLBlendFactorOneMinusSource1Color; return true;
    case 18: out = MTLBlendFactorSource1Alpha; return true;
    case 19: out = MTLBlendFactorOneMinusSource1Alpha; return true;
    case 20: out = MTLBlendFactorBlendAlpha; return true;
    case 21: out = MTLBlendFactorOneMinusBlendAlpha; return true;
    default: return false;
    }
}
static bool blend_operation(uint32_t d3d, MTLBlendOperation &out)
{
    switch (d3d) {
    case 1: out = MTLBlendOperationAdd; return true;
    case 2: out = MTLBlendOperationSubtract; return true; // 源减目标
    case 3: out = MTLBlendOperationReverseSubtract; return true;
    case 4: out = MTLBlendOperationMin; return true;
    case 5: out = MTLBlendOperationMax; return true;
    default: return false;
    }
}

static MTLColorWriteMask write_mask(uint32_t d3d)
{
    MTLColorWriteMask mask = MTLColorWriteMaskNone;
    if (d3d & 1) mask |= MTLColorWriteMaskRed;
    if (d3d & 2) mask |= MTLColorWriteMaskGreen;
    if (d3d & 4) mask |= MTLColorWriteMaskBlue;
    if (d3d & 8) mask |= MTLColorWriteMaskAlpha;
    return mask;
}

// 没有像素着色器的管线带 SampleMask：给它一个只出掩码的，和翻出来的着色器一样编、一样存盘（名字里算上了掩码）
constexpr uint32_t NO_PIXELS = ~0u; // 什么都不出的像素着色器：走网格的管线有颜色目标的，Metal 不许不给（不给就把程序停掉）
static std::shared_ptr<CompiledShader> only_mask(uint32_t mask)
{
    static std::mutex lock;
    static std::map<uint32_t, std::shared_ptr<CompiledShader>> made;
    std::lock_guard<std::mutex> hold(lock);
    std::shared_ptr<CompiledShader> &one = made[mask];
    if (one) return one;
    one = std::make_shared<CompiledShader>();
    if (mask == NO_PIXELS) one->shader.msl = "#include <metal_stdlib>\nusing namespace metal;\nfragment void keainie_main() {}\n";
    else one->shader.msl = "#include <metal_stdlib>\nusing namespace metal;\nstruct KeainieOut { uint mask [[sample_mask]]; };\nfragment KeainieOut keainie_main() { return { " + std::to_string(mask) + "u }; }\n";
    one->entry = entry_name(one->shader.msl, one->shader.msl_version, false);
    one->translated = true;
    compile_library(*one, 0, 0);
    return one;
}
// 列断开值的表用的管线（kdxil::cut_entries）：什么都不画，可是得和这一趟的目标合得来。目标一样的管线共用一条
static id<MTLRenderPipelineState> cut_state(MTLRenderPipelineDescriptor *desc, std::string &problem)
{
    static std::mutex lock;
    static std::map<std::string, id<MTLRenderPipelineState>> made;
    const std::shared_ptr<CompiledShader> nothing = only_mask(0);
    if (!nothing->function) return problem = nothing->problem, nil;
    MTLRenderPipelineDescriptor *plain = [MTLRenderPipelineDescriptor new];
    std::string key = std::to_string(desc.rasterSampleCount) + " " + std::to_string(desc.depthAttachmentPixelFormat) + " " + std::to_string(desc.stencilAttachmentPixelFormat);
    for (NSUInteger i = 0; i < KGPU_MAX_TARGETS; i++) {
        plain.colorAttachments[i].pixelFormat = desc.colorAttachments[i].pixelFormat;
        key += " " + std::to_string(desc.colorAttachments[i].pixelFormat);
    }
    plain.rasterSampleCount = desc.rasterSampleCount;
    plain.depthAttachmentPixelFormat = desc.depthAttachmentPixelFormat, plain.stencilAttachmentPixelFormat = desc.stencilAttachmentPixelFormat;
    std::lock_guard<std::mutex> hold(lock);
    __strong id<MTLRenderPipelineState> &state = made[key];
    if (state) return state;
    MeshSource source;
    kdxil::cut_entries(source.object, source.mesh);
    source.payload = 16, source.version = 30;
    return state = mesh_state(plain, source, nothing->function, problem);
}
static_assert(kdxil::COUNTED_BUFFER == KGPU_DESCRIPTOR_COUNTED_BUFFER, "着色器照这个数认带计数器的格子");
// 像素着色器出的类型和画布的对不上的，画布要哪一种（kdxil::Options::targets）
static int number_kind(MTLPixelFormat format);
static unsigned crossed_targets(const struct kgpu_pipeline_create *args)
{
    const unsigned gives = kdxil::target_types((const void *)(uintptr_t)args->ps, (size_t)args->ps_bytes);
    unsigned crossed = 0;
    for (uint32_t i = 0; i < args->target_count && i < KGPU_MAX_TARGETS; i++) {
        const unsigned given = (gives >> (2 * i)) & 3, wants = args->target_formats[i] ? 1 + number_kind(pixel_format(args->target_formats[i])) : 0;
        if (given && wants && given != wants) crossed |= wants << (2 * i);
    }
    return crossed;
}
static unsigned pipeline_create(void *raw)
{
    struct kgpu_pipeline_create *args = (struct kgpu_pipeline_create *)raw;
    args->pipeline = 0;
    args->error[0] = 0;
    @autoreleasepool {
        if (args->cs) {
            kdxil::Shader cs;
            bool later = later_threads() >= 0;
            std::shared_ptr<CompiledShader> code = shader_translate(args, "计算着色器", args->cs, args->cs_bytes, cs, later);
            if (!code) return STATUS_NOT_SUPPORTED;
            if (later) {
                KeainiePipeline *pipeline = [KeainiePipeline new];
                pipeline->is_compute = true;
                pipeline->weight = (uint32_t)args->cs_bytes, pipeline->commutes = cs.commutes;
                pipeline->shader_keys[0] = submit_key(args->cs, args->cs_bytes);
                pipeline->compute_resources = cs.resources;
                pipeline->compute_heaps = cs.heap_views;
                pipeline->threads = MTLSizeMake(cs.threads[0], cs.threads[1], cs.threads[2]);
                __weak KeainiePipeline *weak = pipeline; // 程序放掉了管线就不建；强引用会和 later 绕成圈
                pipeline->later = std::make_shared<LaterBuild>();
                pipeline->later->work = [weak, code] {
                    std::string problem;
                    id<MTLComputePipelineState> state = compute_state(*code, problem);
                    if (!state) return later_failure("计算管线", problem);
                    weak.compute = state;
                };
                later_add(pipeline->later);
                args->pipeline = give(pipeline);
                return STATUS_SUCCESS;
            }
            id<MTLFunction> function = code->function;
            NSError *failed = nil;
            id<MTLComputePipelineState> state;
            {
                CompileNote note("计算管线", args->cs, args->cs_bytes);
                state = [device() newComputePipelineStateWithFunction:function error:&failed];
            }
            if (!state) {
                say(args, [NSString stringWithFormat:@"Metal 建不出计算管线：%@", failed.localizedDescription]);
                return STATUS_INVALID_PARAMETER;
            }
            KeainiePipeline *pipeline = [KeainiePipeline new];
            pipeline->is_compute = true;
                pipeline->weight = (uint32_t)args->cs_bytes, pipeline->commutes = cs.commutes;
            pipeline->shader_keys[0] = submit_key(args->cs, args->cs_bytes);
            pipeline.compute = state;
            pipeline->compute_resources = cs.resources;
            pipeline->compute_heaps = cs.heap_views;
            pipeline->threads = MTLSizeMake(cs.threads[0], cs.threads[1], cs.threads[2]);
            args->pipeline = give(pipeline);
            return STATUS_SUCCESS;
        }
        kdxil::Shader vs, ps;
        if (!args->vs) {
            say(args, @"没有顶点着色器");
            return STATUS_NOT_SUPPORTED;
        }
        bool later = later_threads() >= 0;
        // 带几何着色器：顶点、几何着色器翻成普通函数，拼成网格着色器；带外壳、域着色器：拼成物体、网格着色器（建法见下面 mesh_source）
        const bool patches = args->hs && args->ds, geometry = args->gs != 0 || patches;
        if (patches && args->gs) {
            say(args, @"还不会：曲面细分后面接几何着色器");
            return STATUS_NOT_SUPPORTED;
        }
        kdxil::Shader gs; // 光栅化以前最后一个：几何着色器或者域着色器
        std::vector<kdxil::Shader> hull;
        std::vector<kdxil::Resource> hull_resources;
        std::shared_ptr<CompiledShader> vs_code, ps_code;
        if (geometry) {
            Joiner join, last;
            bool done = join.add("顶点着色器", args->vs, args->vs_bytes, "kvs", vs);
            join.after(vs);
            if (done && patches) {
                done = join_hull(join, args->hs, args->hs_bytes, hull, hull_resources);
                last.options.points = done && hull[0].shape == 1;
                last.options.primitive = args->ps && kdxil::reads_primitive((const void *)(uintptr_t)args->ps, (size_t)args->ps_bytes);
                done = done && last.add("域着色器", args->ds, args->ds_bytes, "kds", gs); // 在另一个阶段，资源从头数
            } else if (done) done = join.add("几何着色器", args->gs, args->gs_bytes, "kgs", gs);
            const std::string problem = join.problem + last.problem;
            if (!problem.empty()) {
                say(args, [NSString stringWithFormat:@"带%@着色器的管线 %@", patches ? @"外壳、域" : @"几何", @(problem.c_str())]);
                return STATUS_NOT_SUPPORTED;
            }
        } else {
            vs_code = shader_translate(args, "顶点着色器", args->vs, args->vs_bytes, vs, later);
            if (!vs_code) return STATUS_NOT_SUPPORTED;
        }
        // SampleMask 盖住的采样点不画：交给像素着色器输出覆盖掩码。没有像素着色器的（只写深度），给它一个只出掩码的
        bool drawn = args->depth_format != 0; // 有没有目标：颜色、深度都没有的，SampleMask 不管用，照样跑（探针 mask_alone_none）
        for (uint32_t i = 0; i < args->target_count && i < KGPU_MAX_TARGETS; i++) drawn |= args->target_formats[i] != 0;
        // ForcedSampleCount：没有目标的，就是开一个那么多采样点的空渲染过程（探针 mask_forced）。画在一个采样点的目标上的 Metal 没有：两边的数要一样
        const bool forced = !drawn && args->forced_samples && [device() supportsTextureSampleCount:args->forced_samples];
        // 没有目标、ForcedSampleCount 又是 0 的，听 SampleDesc 的（D3D11.3 规格 3.5.6.4 说当 1 个；真 Windows 的 D3D12 按 SampleDesc 画，探针 bare_four）
        const uint32_t samples = MIN(MAX(forced ? args->forced_samples : args->sample_count, 1u), 31u);
        if (args->forced_samples && args->forced_samples != samples) {
            static std::atomic<bool> told;
            if (!told.exchange(true)) fprintf(stderr, "keainie-d3d12: 没做 ForcedSampleCount %u%s\n", args->forced_samples, drawn ? "（带着渲染目标）" : "（这块显卡没有这么多采样点）");
        }
        const uint32_t every = (1u << samples) - 1;
        const bool masked = drawn && (args->sample_mask & every) != every;
        // 全盖掉的：像素着色器一回都不跑，深度也不写（探针 mask_count_none、mask_early_none）
        const bool shut = masked && !(args->sample_mask & every);
        std::vector<kdxil::MeshInput> mesh_inputs;
        id<MTLFunction> vertex = later || geometry ? nil : vs_code->function;
        id<MTLFunction> fragment = nil;
        // 没有像素着色器、深度和模板测试又都关着：不光栅化（D3D11.3 规格 15.2），遮挡查询数到 0（探针 dark_*）
        const bool dark = !args->ps && !args->depth_enable && !args->stencil_enable;
        if (args->ps && !shut) {
            // 前面的着色器说了第几层、第几个视口时，像素着色器读的拿它原样写的那份（见 kdxil::Options）
            kdxil::Options options = shader_options();
            for (const kdxil::Element &e : (geometry ? gs : vs).outputs) {
                if (e.system_value == 4) options.layer_from = geometry ? 1 : 2;
                if (e.system_value == 5) options.view_from = geometry ? 1 : 2;
            }
            options.masked = masked, options.sample_mask = args->sample_mask & every, options.many = samples > 1;
            options.alpha_mask = masked && args->alpha_to_coverage;
            options.targets = crossed_targets(args);
            ps_code = shader_translate(args, "像素着色器", args->ps, args->ps_bytes, ps, later, options);
            if (!ps_code) return STATUS_NOT_SUPPORTED;
            fragment = later ? nil : ps_code->function;
        } else if (dark || masked || (geometry && args->target_count)) {
            ps_code = only_mask(dark ? 0 : masked ? args->sample_mask & every : NO_PIXELS); // Metal 关掉光栅化的要顶点着色器什么都不返回，不如一个采样点都不留
            if (!(fragment = ps_code->function)) {
                say(args, [NSString stringWithFormat:@"没有像素着色器的管线：%@", @(ps_code->problem.c_str())]);
                return STATUS_NOT_SUPPORTED;
            }
        }
        // 输入布局：每一项按语义名（不分大小写）和编号对到顶点着色器的输入签名，签名第几项就是 Metal 的第几号属性
        MTLVertexDescriptor *layout = [MTLVertexDescriptor vertexDescriptor];
        const struct kgpu_input_element *elements = (const struct kgpu_input_element *)(uintptr_t)args->elements;
        uint32_t next_offset[KGPU_INPUT_SLOTS] = {};
        uint8_t vertex_index[KGPU_INPUT_SLOTS];
        memset(vertex_index, 0xff, sizeof vertex_index);
        uint32_t vertex_need[KGPU_INPUT_SLOTS] = {};
        // Metal 的缓冲位置一共 31 个，顶点缓冲和着色器的资源共用：从 KGPU_VERTEX_BUFFER_BASE 往后找空着的，不够再往前（探针 usual_vertex_both）。
        // 走网格那条路的另有自己的一段（kdxil::MESH_VERTEX_SLOT）
        std::vector<uint8_t> places;
        if (geometry)
            for (uint32_t i = 0; i < kdxil::MESH_VERTEX_SLOTS; i++) places.push_back((uint8_t)i);
        else {
            uint32_t used = 1u << kdxil::FACTS_SLOT | 1u << kdxil::MORE_SAMPLERS_SLOT;
            for (const kdxil::Resource &r : vs.resources)
                if (r.buffer && r.slot < 31) used |= 1u << r.slot;
            for (const kdxil::HeapView &h : vs.heap_views)
                if (h.slot < 31) used |= 1u << h.slot;
            for (uint32_t i = 0; i < 31; i++) {
                const uint32_t at = i < 31 - KGPU_VERTEX_BUFFER_BASE ? KGPU_VERTEX_BUFFER_BASE + i : 30 - i;
                if (!(used >> at & 1)) places.push_back((uint8_t)at);
            }
        }
        uint32_t vertex_slots = 0;
        for (uint32_t i = 0; i < args->element_count; i++) {
            const struct kgpu_input_element &e = elements[i];
            const char *name = (const char *)(uintptr_t)e.semantic;
            uint32_t bytes;
            MTLVertexFormat format = vertex_format(e.dxgi_format, bytes);
            if (e.slot >= KGPU_INPUT_SLOTS || format == MTLVertexFormatInvalid) {
                say(args, [NSString stringWithFormat:@"输入布局 %@：槽 %u 或格式 %u 还不认", @(name), e.slot, e.dxgi_format]);
                return STATUS_NOT_SUPPORTED;
            }
            // 接在前一项后面（D3D12_APPEND_ALIGNED_ELEMENT）：先补齐到这一项自己的字节数，最多补到 4（真 Windows 答的，探针 layout_append 28 种）
            const uint32_t align = MIN(bytes, 4u);
            uint32_t offset = e.offset == 0xffffffffu ? (next_offset[e.slot] + align - 1) / align * align : e.offset;
            next_offset[e.slot] = offset + bytes;
            const kdxil::Element *match = nullptr;
            for (const kdxil::Element &input : vs.inputs) {
                unsigned index = input.indices.empty() ? 0 : input.indices[0];
                if (!strcasecmp(input.semantic.c_str(), name) && index == e.semantic_index) match = &input;
            }
            if (!match) continue; // 着色器不读的项：D3D12 允许布局里多给
            // D3D12 有 32 个槽，Metal 这边没有那么多位置：用到的槽按先后占，画的时候照这张表绑
            if (vertex_index[e.slot] == 0xff) {
                if (vertex_slots == places.size()) {
                    say(args, [NSString stringWithFormat:@"顶点缓冲没地方放了：着色器的资源占剩 %zu 个位置", places.size()]);
                    return STATUS_NOT_SUPPORTED;
                }
                vertex_index[e.slot] = places[vertex_slots++];
            }
            vertex_need[e.slot] = MAX(vertex_need[e.slot], offset + bytes);
            uint32_t at = vertex_index[e.slot];
            if (geometry) {
                kdxil::MeshInput in;
                in.semantic = name;
                in.index = e.semantic_index;
                in.format = e.dxgi_format;
                in.slot = vertex_index[e.slot];
                in.offset = offset;
                in.per_instance = e.per_instance != 0;
                in.step = e.step_rate;
                mesh_inputs.push_back(in);
            }
            MTLVertexAttributeDescriptor *attribute = layout.attributes[match->id];
            attribute.format = format;
            attribute.offset = offset;
            attribute.bufferIndex = at;
            MTLVertexBufferLayoutDescriptor *buffer = layout.layouts[at];
            // 步长在 IASetVertexBuffers 时才给：用 Metal 的动态步长，画的时候和缓冲一起设
            buffer.stride = MTLBufferLayoutStrideDynamic;
            if (e.per_instance) {
                buffer.stepFunction = e.step_rate ? MTLVertexStepFunctionPerInstance : MTLVertexStepFunctionConstant;
                buffer.stepRate = e.step_rate;
            }
        }
        for (const kdxil::Element &input : vs.inputs) {
            if (input.system_value != 0) continue; // 系统值（顶点号、实例号）不从缓冲来
            if (layout.attributes[input.id].format == MTLVertexFormatInvalid) {
                say(args, [NSString stringWithFormat:@"顶点着色器要的输入 %@%u 输入布局里没有", @(input.semantic.c_str()),
                                                     input.indices.empty() ? 0 : input.indices[0]]);
                return STATUS_INVALID_PARAMETER;
            }
        }
        MeshSource mesh_source;
        kdxil::PatchEntry patch;
        mesh_source.version = MAX(30u, MAX(vs.msl_version, gs.msl_version)), mesh_source.keeps_nan = vs.keeps_nan || gs.keeps_nan;
        for (const kdxil::Shader &h : hull) mesh_source.version = MAX(mesh_source.version, h.msl_version), mesh_source.keeps_nan |= h.keeps_nan;
        if (geometry) {
            std::vector<std::string> missing;
            if (patches) {
                patch = kdxil::patch_entry(vs, hull, gs, mesh_inputs, missing);
                if (!patch.fits) {
                    say(args, @"外壳着色器和域着色器对不上（域、控制点的个数，或者域着色器要的外壳着色器没有）");
                    return STATUS_INVALID_PARAMETER;
                }
                mesh_source.object = patch.object, mesh_source.mesh = patch.mesh, mesh_source.payload = patch.payload;
            } else mesh_source.mesh = kdxil::mesh_entry(vs, gs, mesh_inputs, missing);
            if (!missing.empty()) {
                std::string problem;
                for (const std::string &what : missing) problem += what + "；";
                say(args, [NSString stringWithFormat:@"带%@着色器的管线还不会：%@", patches ? @"外壳、域" : @"几何", @(problem.c_str())]);
                return STATUS_NOT_SUPPORTED;
            }
        }
        MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
        desc.vertexFunction = vertex;
        desc.fragmentFunction = fragment;
        bool any_attribute = false;
        for (const kdxil::Element &input : vs.inputs) any_attribute |= input.system_value == 0;
        desc.vertexDescriptor = any_attribute ? layout : nil; // 不读顶点缓冲（只用顶点号）的着色器没有 stage_in
        desc.rasterSampleCount = samples;
        for (uint32_t i = 0; i < args->target_count && i < KGPU_MAX_TARGETS; i++) {
            MTLPixelFormat format = pixel_format(args->target_formats[i]);
            // 115（B4G4R4A4）的摆法和 Metal 那种差一格，读的时候能换分量，写不能：画上去颜色会错，照实答不行（支持表也是这么答的）
            if (args->target_formats[i] && (format == MTLPixelFormatInvalid || args->target_formats[i] == 115)) {
                say(args, [NSString stringWithFormat:@"渲染目标格式 %u 还不认", args->target_formats[i]]);
                return STATUS_NOT_SUPPORTED;
            }
            desc.colorAttachments[i].pixelFormat = format;
            desc.colorAttachments[i].writeMask = shut || !args->ps ? MTLColorWriteMaskNone : write_mask(args->write_masks[i]);
            const struct kgpu_blend &blend = args->blends[i];
            if (blend.enable) {
                MTLRenderPipelineColorAttachmentDescriptor *color = desc.colorAttachments[i];
                MTLBlendFactor src, dst, src_alpha, dst_alpha;
                MTLBlendOperation op, op_alpha;
                if (!blend_factor(blend.src, src) || !blend_factor(blend.dst, dst) || !blend_factor(blend.src_alpha, src_alpha) ||
                    !blend_factor(blend.dst_alpha, dst_alpha) || !blend_operation(blend.op, op) || !blend_operation(blend.op_alpha, op_alpha)) {
                    say(args, [NSString stringWithFormat:@"渲染目标 %u 的混合设置不认（因子 %u %u %u %u，做法 %u %u）", i, blend.src, blend.dst, blend.src_alpha,
                                                         blend.dst_alpha, blend.op, blend.op_alpha]);
                    return STATUS_INVALID_PARAMETER;
                }
                if (args->target_formats[i] == 88 || args->target_formats[i] == 93) {
                    // B8G8R8X8 没有透明度，拿目标的透明度当因子时算 1（探针 use_alpha_）。Metal 没有这种格式，第四个字节里什么都可能有，不去读它
                    auto opaque = [](MTLBlendFactor &f, bool color) {
                        if (f == MTLBlendFactorDestinationAlpha) f = MTLBlendFactorOne;
                        else if (f == MTLBlendFactorOneMinusDestinationAlpha) f = MTLBlendFactorZero;
                        else if (f == MTLBlendFactorSourceAlphaSaturated && color) f = MTLBlendFactorZero; // min(源的透明度, 1 - 1)
                    };
                    opaque(src, true), opaque(dst, true), opaque(src_alpha, false), opaque(dst_alpha, false);
                }
                color.blendingEnabled = YES;
                color.sourceRGBBlendFactor = src;
                color.destinationRGBBlendFactor = dst;
                color.rgbBlendOperation = op;
                color.sourceAlphaBlendFactor = src_alpha;
                color.destinationAlphaBlendFactor = dst_alpha;
                color.alphaBlendOperation = op_alpha;
            }
        }
        // 着色器自己写了覆盖掩码的，透明度换掩码就不管用（D3D11.3 规格 16.9.4、17.18）；Metal 是两样与起来
        desc.alphaToCoverageEnabled = args->alpha_to_coverage && !shut && !std::any_of(ps.outputs.begin(), ps.outputs.end(), [](const kdxil::Element &e) { return e.system_value == 14; });
        MTLPixelFormat depth = args->depth_format ? depth_format(args->depth_format) : MTLPixelFormatInvalid;
        if (args->depth_format && depth == MTLPixelFormatInvalid) {
            say(args, [NSString stringWithFormat:@"深度模板格式 %u 还不认", args->depth_format]);
            return STATUS_NOT_SUPPORTED;
        }
        desc.depthAttachmentPixelFormat = depth;
        if (has_stencil(depth)) desc.stencilAttachmentPixelFormat = depth;
        switch (args->topology_type) {
        case 1: desc.inputPrimitiveTopology = MTLPrimitiveTopologyClassPoint; break;
        case 2: desc.inputPrimitiveTopology = MTLPrimitiveTopologyClassLine; break;
        case 3: desc.inputPrimitiveTopology = MTLPrimitiveTopologyClassTriangle; break;
        default: break;
        }
        KeainiePipeline *pipeline = [KeainiePipeline new];
        pipeline->shader_keys[0] = submit_key(args->vs, args->vs_bytes);
        pipeline->shader_keys[1] = submit_key(args->ps, args->ps_bytes);
        pipeline->shader_keys[2] = patches ? submit_key(args->ds, args->ds_bytes) : submit_key(args->gs, args->gs_bytes);
        const bool cutting = geometry && args->strip_cut;
        if (later) {
            __weak KeainiePipeline *weak = pipeline;
            pipeline->later = std::make_shared<LaterBuild>();
            pipeline->later->work = [weak, desc, vs_code, ps_code, mesh_source, cutting] {
                if (!mesh_source.mesh.empty()) {
                    id<MTLFunction> f = ps_code ? shader_compile(*ps_code) : nil;
                    if (ps_code && !f) return later_failure("网格渲染管线", ps_code->problem);
                    std::string problem;
                    id<MTLRenderPipelineState> state = mesh_state(desc, mesh_source, f, problem);
                    if (!state || (cutting && !(weak.cuts = cut_state(desc, problem)))) return later_failure("网格渲染管线", problem);
                    weak.state = state;
                    return;
                }
                std::string problem;
                id<MTLRenderPipelineState> state = render_state(desc, *vs_code, ps_code.get(), problem);
                if (!state) return later_failure("渲染管线", problem);
                weak.state = state;
            };
        } else if (geometry) {
            std::string problem;
            id<MTLRenderPipelineState> state = mesh_state(desc, mesh_source, fragment, problem);
            if (!state || (cutting && !(pipeline.cuts = cut_state(desc, problem)))) {
                say(args, @(problem.c_str()));
                return STATUS_INVALID_PARAMETER;
            }
            pipeline.state = state;
        } else {
            NSError *failed = nil;
            id<MTLRenderPipelineState> state;
            {
                CompileNote note("渲染管线");
                state = [device() newRenderPipelineStateWithDescriptor:desc error:&failed];
            }
            if (!state) {
                say(args, [NSString stringWithFormat:@"Metal 建不出管线：%@", failed.localizedDescription]);
                return STATUS_INVALID_PARAMETER;
            }
            pipeline.state = state;
        }
        pipeline->vertex_resources = vs.resources;
        pipeline->fragment_resources = ps.resources;
        pipeline->mesh = geometry;
        for (const kdxil::Element &e : (geometry ? gs : vs).outputs) pipeline->picks_view |= e.system_value == 5, pipeline->picks_layer |= !geometry && e.system_value == 4;
        pipeline->strip_cut = args->strip_cut;
        pipeline->geometry_resources = gs.resources;
        pipeline->gs_vertices = patches ? hull[0].points_in : gs.gs_input == 1 ? 1 : gs.gs_input == 2 ? 2 : 3;
        pipeline->gs_instances = gs.gs_instances;
        pipeline->hull_resources = hull_resources;
        if (patches) pipeline->object_threads = patch.object_threads, pipeline->mesh_threads = patch.mesh_threads;
        for (const kdxil::Shader &h : hull) pipeline->writes |= h.writes;
        pipeline->vertex_heaps = vs.heap_views;
        pipeline->fragment_heaps = ps.heap_views;
        pipeline->writes |= vs.writes || gs.writes || ps.writes;
        pipeline.cull = args->cull_mode == 2 ? MTLCullModeFront : args->cull_mode == 3 ? MTLCullModeBack : MTLCullModeNone;
        // D3D12 默认顺时针是正面（FrontCounterClockwise = FALSE）
        pipeline.front = args->front_counter_clockwise ? MTLWindingCounterClockwise : MTLWindingClockwise;
        pipeline.fill = args->wireframe ? MTLTriangleFillModeLines : MTLTriangleFillModeFill;
        pipeline.clip = args->depth_clip ? MTLDepthClipModeClip : MTLDepthClipModeClamp;
        pipeline.depth = depth_state(args, depth);
        pipeline->depth_how = args->depth_enable ? args->depth_func + (args->depth_write ? 16 : 0) : 0;
        if (submit_log()) {
            struct kgpu_pipeline_create passing = *args;
            passing.depth_func = 8;
            pipeline.depth_always = depth_state(&passing, depth);
            if (swap_folder() && !geometry) pipeline.recipe = desc;
        }
        pipeline.bias = (float)args->depth_bias;
        pipeline.bias_slope = args->slope_scaled_depth_bias;
        pipeline.bias_clamp = args->depth_bias_clamp;
        memcpy(pipeline->vertex_index, vertex_index, sizeof vertex_index);
        memcpy(pipeline->vertex_need, vertex_need, sizeof vertex_need);
        pipeline->samples = samples;
        if (pipeline->later) later_add(pipeline->later); // 别的都填好了再排队：后台线程只写 state
        args->pipeline = give(pipeline);
    }
    return STATUS_SUCCESS;
}

// ---- 根签名、采样器 ----

// 根签名读出来的样子（RTS0 的摆法见 pe/d3d12.cpp 的序列化）
struct RootRange {
    uint32_t type, count, base, space, offset; // type：0 SRV、1 UAV、2 CBV、3 采样器（和 DXIL 的资源类一样排）
};
struct RootParameter {
    uint32_t type = 0, visibility = 0;    // type：0 描述符表、1 根常量、2 CBV、3 SRV、4 UAV；visibility：0 都看、1 顶点、5 像素……
    uint32_t reg = 0, space = 0, count = 0; // 根常量、根描述符的寄存器；根常量几个 32 位数
    std::vector<RootRange> ranges;
};
struct StaticSampler {
    uint32_t reg, space, visibility;
    id<MTLSamplerState> state;
    uint32_t lod[3]; // 细节层的偏移、下限、上限（float 的位）
};

@interface KeainieRoot : NSObject {
  @public
    std::vector<RootParameter> parameters;
    std::vector<StaticSampler> samplers;
    uint64_t serial; // 不会重的号：地址放掉以后别人会拿去用
}
@end
@implementation KeainieRoot
- (instancetype)init
{
    static std::atomic<uint64_t> last;
    if ((self = [super init])) serial = ++last;
    return self;
}
@end
// 类名同 KeainiePipeline，build.sh 按 dll 改名

// D3D12_FILTER：最低两位是细节层次线性、第 2 位放大线性、第 4 位缩小线性，0x40 是各向异性，0x80 是比较（公开文档「D3D12_FILTER」）
static id<MTLSamplerState> make_sampler(uint32_t filter, uint32_t u, uint32_t v, uint32_t w, uint32_t anisotropy, uint32_t comparison, const float border[4],
                                        float min_lod, float max_lod)
{
    MTLSamplerDescriptor *d = [MTLSamplerDescriptor new];
    d.minFilter = (filter & 0x10) ? MTLSamplerMinMagFilterLinear : MTLSamplerMinMagFilterNearest;
    d.magFilter = (filter & 0x04) ? MTLSamplerMinMagFilterLinear : MTLSamplerMinMagFilterNearest;
    d.mipFilter = (filter & 0x01) ? MTLSamplerMipFilterLinear : MTLSamplerMipFilterNearest;
    if (filter & 0x40) {
        d.minFilter = d.magFilter = MTLSamplerMinMagFilterLinear;
        d.mipFilter = MTLSamplerMipFilterLinear;
        d.maxAnisotropy = MAX(MIN(anisotropy, 16u), 1u);
    }
    auto address = [](uint32_t mode) {
        switch (mode) { // 1 重复、2 镜像、3 夹边、4 边框色、5 镜像一次
        case 2: return MTLSamplerAddressModeMirrorRepeat;
        case 3: return MTLSamplerAddressModeClampToEdge;
        case 4: return MTLSamplerAddressModeClampToBorderColor;
        case 5: return MTLSamplerAddressModeMirrorClampToEdge;
        default: return MTLSamplerAddressModeRepeat;
        }
    };
    d.sAddressMode = address(u);
    d.tAddressMode = address(v);
    d.rAddressMode = address(w);
    // 第 7、8 位是怎么合（文档「D3D12_FILTER_REDUCTION_TYPE」）：0 平均、1 比较、2 取最小、3 取最大。取最小最大的，几格里只看一格时答案一样，别的还没做
    const uint32_t reduction = (filter >> 7) & 3;
    static std::atomic<bool> told{false};
    if (reduction >= 2 && (filter & 0x55) && !told.exchange(true)) fprintf(stderr, "keainie-d3d12: 没做 取最小、取最大的过滤（D3D12_FILTER 0x%x），先当平均的用，画面可能不对\n", filter);
    if (reduction == 1) {
        static const MTLCompareFunction functions[] = { MTLCompareFunctionNever, MTLCompareFunctionNever, MTLCompareFunctionLess, MTLCompareFunctionEqual,
                                                         MTLCompareFunctionLessEqual, MTLCompareFunctionGreater, MTLCompareFunctionNotEqual,
                                                         MTLCompareFunctionGreaterEqual, MTLCompareFunctionAlways };
        d.compareFunction = functions[comparison < 9 ? comparison : 0];
    }
    // Metal 只有三种边框色：按 D3D 给的颜色挑最近的
    if (border) d.borderColor = border[3] < 0.5f ? MTLSamplerBorderColorTransparentBlack : border[0] > 0.5f ? MTLSamplerBorderColorOpaqueWhite : MTLSamplerBorderColorOpaqueBlack;
    d.lodMinClamp = MAX(min_lod, 0.0f);
    d.lodMaxClamp = max_lod;
    // 细节层的偏移（MipLODBias）不在这里设：lodBias 要 Apple10（M5）起才管用，别的收下不理。着色器自己加（kdxil::FACT_BIAS），设了会算两遍
    d.supportArgumentBuffers = YES; // 第 16 个起的采样器经参数缓冲给（见 kdxil::DIRECT_SAMPLERS）
    return [device() newSamplerStateWithDescriptor:d];
}

static unsigned sampler_create(void *raw)
{
    struct kgpu_sampler_create *args = (struct kgpu_sampler_create *)raw;
    id<MTLSamplerState> state = make_sampler(args->filter, args->address_u, args->address_v, args->address_w, args->max_anisotropy, args->comparison,
                                             args->border, args->min_lod, args->max_lod);
    args->sampler = state ? give(state, Alive::SAMPLER) : 0;
    return state ? STATUS_SUCCESS : STATUS_NO_MEMORY;
}

static unsigned root_create(void *raw)
{
    struct kgpu_root_create *args = (struct kgpu_root_create *)raw;
    args->root = 0;
    const uint8_t *part = (const uint8_t *)(uintptr_t)args->bytes;
    size_t size = (size_t)args->size;
    auto u32 = [&](size_t at, bool &ok) -> uint32_t {
        uint32_t v = 0;
        if (at + 4 > size) ok = false;
        else memcpy(&v, part + at, 4);
        return v;
    };
    bool ok = true;
    uint32_t version = u32(0, ok), count = u32(4, ok), at = u32(8, ok), sampler_count = u32(12, ok), samplers_at = u32(16, ok);
    KeainieRoot *root = [KeainieRoot new];
    for (uint32_t i = 0; ok && i < count && i < 64; i++) {
        RootParameter p;
        p.type = u32(at + 12 * i, ok);
        p.visibility = u32(at + 12 * i + 4, ok);
        uint32_t payload = u32(at + 12 * i + 8, ok);
        if (p.type == 0) {
            uint32_t ranges = u32(payload, ok), ranges_at = u32(payload + 4, ok), step = version >= 2 ? 24 : 20;
            for (uint32_t k = 0; ok && k < ranges && k < 64; k++) {
                size_t r = ranges_at + (size_t)step * k;
                RootRange range = { u32(r, ok), u32(r + 4, ok), u32(r + 8, ok), u32(r + 12, ok), u32(r + step - 4, ok) };
                p.ranges.push_back(range);
            }
        } else if (p.type == 1) {
            p.reg = u32(payload, ok), p.space = u32(payload + 4, ok), p.count = u32(payload + 8, ok);
        } else {
            p.reg = u32(payload, ok), p.space = u32(payload + 4, ok);
        }
        root->parameters.push_back(p);
    }
    for (uint32_t i = 0; ok && i < sampler_count && i < 64; i++) {
        size_t base = samplers_at + 52 * (size_t)i;
        uint32_t w[13];
        for (int k = 0; k < 13; k++) w[k] = u32(base + 4 * k, ok);
        if (!ok) break;
        float min_lod, max_lod;
        memcpy(&min_lod, &w[8], 4);
        memcpy(&max_lod, &w[9], 4);
        // 静态采样器的边框色是三选一（0 透明黑、1 不透明黑、2 不透明白）
        float border[4] = { w[7] == 2 ? 1.0f : 0.0f, 0, 0, w[7] == 0 ? 0.0f : 1.0f };
        root->samplers.push_back({ w[10], w[11], w[12], make_sampler(w[0], w[1], w[2], w[3], w[5], w[6], border, min_lod, max_lod), { w[4], w[8], w[9] } });
    }
    if (!ok) return STATUS_INVALID_PARAMETER;
    args->root = give(root);
    return STATUS_SUCCESS;
}

// ---- 执行一串命令 ----

// 录下来的状态：D3D12 的状态跟着命令列表走，Metal 的跟着编码器走；换编码器时把记下的再设一遍
// 着色器要的一个资源从根签名的哪一项来。只看根签名和着色器，和程序现在设了什么无关：对一遍记在管线身上，画、算的时候直接去拿
struct Source {
    enum From : uint8_t { NOWHERE, CONSTANTS, VIEW, TABLE, STATIC } from = NOWHERE; // 没有、根常量、根描述符、描述符表里的一格、静态采样器
    uint8_t parameter = 0;                                                         // 第几个根参数
    uint32_t cell = 0;                                                             // 表里第几格
    id<MTLSamplerState> sampler;
    uint32_t lod[3] = {}; // 静态采样器的细节层偏移、下限、上限（float 的位）
};
struct Plan {
    uint64_t root;                                  // 哪个根签名（KeainieRoot 的 serial），0 是没设
    std::vector<Source> first, fragment, geometry, hull; // 顶点（或计算）、像素、几何（或域）、外壳着色器，和各自的资源一一对应
};
// stage：1 顶点、2 外壳、3 域、4 几何、5 像素（D3D12_SHADER_VISIBILITY 的数）、0 计算
static Source locate(KeainieRoot *sig, const kdxil::Resource &r, uint32_t stage)
{
    Source s;
    if (!sig) return s;
    auto visible = [&](uint32_t v) { return stage == 0 || v == 0 || v == stage; };
    for (size_t i = 0; i < sig->parameters.size(); i++) {
        const RootParameter &p = sig->parameters[i];
        if (!visible(p.visibility)) continue;
        s.parameter = (uint8_t)i;
        if (p.type == 1 && r.cls == kdxil::CLASS_CBV && p.reg == r.lower && p.space == r.space) {
            s.from = Source::CONSTANTS;
            return s;
        }
        if (p.type >= 2 && p.type <= 4 && (p.type == 2 ? kdxil::CLASS_CBV : p.type == 3 ? kdxil::CLASS_SRV : kdxil::CLASS_UAV) == r.cls &&
            p.reg == r.lower && p.space == r.space) {
            s.from = Source::VIEW;
            return s;
        }
        if (p.type != 0) continue;
        uint32_t running = 0;
        for (const RootRange &range : p.ranges) {
            uint32_t start = range.offset == 0xffffffffu ? running : range.offset;
            running = start + range.count;
            if (range.type != (uint32_t)r.cls || range.space != r.space || r.lower < range.base ||
                (range.count != 0xffffffffu && r.lower - range.base >= range.count))
                continue;
            s.from = Source::TABLE;
            s.cell = start + (r.lower - range.base);
            return s;
        }
    }
    if (r.cls == kdxil::CLASS_SAMPLER)
        for (const StaticSampler &smp : sig->samplers)
            if (smp.reg == r.lower && smp.space == r.space && visible(smp.visibility)) {
                s.from = Source::STATIC;
                s.sampler = smp.state, memcpy(s.lod, smp.lod, sizeof s.lod);
                return s;
            }
    return s;
}
static std::shared_ptr<const Plan> plan_for(KeainiePipeline *pipeline, KeainieRoot *sig)
{
    const uint64_t root = sig ? sig->serial : 0;
    std::shared_ptr<const Plan> found;
    os_unfair_lock_lock(&pipeline->plan_lock);
    for (const auto &one : pipeline->plans)
        if (one->root == root) found = one;
    os_unfair_lock_unlock(&pipeline->plan_lock);
    if (found) return found;
    auto made = std::make_shared<Plan>();
    made->root = root;
    auto each = [&](const std::vector<kdxil::Resource> &resources, uint32_t stage, std::vector<Source> &to) {
        for (const kdxil::Resource &r : resources) to.push_back(locate(sig, r, stage));
    };
    if (pipeline->is_compute) each(pipeline->compute_resources, 0, made->first);
    else {
        each(pipeline->vertex_resources, 1, made->first);
        each(pipeline->fragment_resources, 5, made->fragment);
        each(pipeline->geometry_resources, pipeline->object_threads ? 3 : 4, made->geometry);
        each(pipeline->hull_resources, 2, made->hull);
    }
    os_unfair_lock_lock(&pipeline->plan_lock);
    if (pipeline->plans.size() >= 8) pipeline->plans.clear(); // 程序每次都新建一个根签名的：别越攒越多
    pipeline->plans.push_back(made);
    os_unfair_lock_unlock(&pipeline->plan_lock);
    return made;
}

// 遮挡查询能不能隔着渲染过程接着数：macOS 26 起有这个公开属性
static bool counts_across()
{
    static const bool can = [[MTLRenderPassDescriptor renderPassDescriptor] respondsToSelector:@selector(setVisibilityResultType:)];
    return can;
}

// 这条命令只改状态、不往 GPU 上放活？一串全是这种就不交命令缓冲：影之刃零一帧一百来个里有六七十个是空的，每个三十来微秒（v5-70）
static bool only_state(uint32_t op)
{
    switch (op) {
    case KGPU_OP_SET_TARGETS:
    case KGPU_OP_SET_PIPELINE:
    case KGPU_OP_SET_ROOT:
    case KGPU_OP_ROOT_CONSTANTS:
    case KGPU_OP_ROOT_VIEW:
    case KGPU_OP_ROOT_TABLE:
    case KGPU_OP_DESCRIPTOR_HEAPS:
    case KGPU_OP_BARRIER:
    case KGPU_OP_VIEWPORT:
    case KGPU_OP_SCISSOR:
    case KGPU_OP_STENCIL_REF:
    case KGPU_OP_BLEND_FACTOR:
    case KGPU_OP_VERTEX_BUFFER:
    case KGPU_OP_INDEX_BUFFER: return true;
    default: return false;
    }
}
template <class F> struct AtEnd { // 出这个大括号的时候做
    const F &work;
    ~AtEnd() { work(); }
};
// 间接画、间接算，要先知道参数是什么才编得了的：前面还要换根地址、顶点或索引缓冲（得照地址找到是哪个缓冲来绑），带几何着色器的（几个线程组要自己算）。
// 参数是显卡写的就得等它写完、抄回来（见 execute）。只换根常量的不用等：在显卡上给每条拼一份（spread_constants）
static const struct kgpu_indirect_extra *extras(const struct kgpu_op_indirect *ind)
{
    return ind->head.bytes >= sizeof *ind + (uint64_t)ind->extra * sizeof(struct kgpu_indirect_extra) ? (const struct kgpu_indirect_extra *)(ind + 1) : nullptr;
}
static bool spelled(const struct kgpu_op_indirect *ind, bool mesh)
{
    if (mesh && ind->kind != KGPU_INDIRECT_DISPATCH) return true;
    const struct kgpu_indirect_extra *extra = extras(ind);
    for (uint32_t i = 0; extra && i < ind->extra; i++)
        if (extra[i].type != KGPU_EXTRA_CONSTANTS) return true;
    return ind->extra && ind->cpu_wrote; // 当场读得到的，摊开比断开渲染过程去拼便宜
}
static uint32_t indirect_words(uint32_t kind) { return kind == KGPU_INDIRECT_DRAW ? 4 : kind == KGPU_INDIRECT_DRAW_INDEXED ? 5 : 3; } // 一条画、算的参数几个 32 位数
static uint32_t extra_words(const struct kgpu_indirect_extra &one) { return one.type == KGPU_EXTRA_CONSTANTS ? one.count : one.type == KGPU_EXTRA_VIEW ? 2 : 4; }
// 从 offset 起最多 max_count 条，缓冲里真有的是几个字节
static uint64_t indirect_bytes(const struct kgpu_op_indirect *ind, uint64_t length)
{
    return ind->arguments_offset < length ? MIN((uint64_t)ind->max_count * ind->stride, length - ind->arguments_offset) & ~3ull : 0;
}
// 摊成平常的命令：一条条「换这个、换那个、画」，做完把换过的清掉（真 Windows：根常量全是 0，地址、缓冲都是空的；一条也没做的也清。探针 args_）
static std::vector<uint8_t> spell_out(const struct kgpu_op_indirect *ind, const uint32_t *words, uint64_t have, uint32_t count)
{
    std::vector<uint8_t> out;
    const uint32_t compute = ind->kind == KGPU_INDIRECT_DISPATCH, step = ind->stride / 4;
    const auto put = [&](uint32_t kind, auto one, const uint32_t *tail = nullptr, uint32_t tail_words = 0) {
        one.head = { kind, (uint32_t)((sizeof one + tail_words * 4 + 7) & ~7u) };
        const size_t at = out.size();
        out.resize(at + one.head.bytes);
        memcpy(out.data() + at, &one, sizeof one);
        if (tail) memcpy(out.data() + at + sizeof one, tail, tail_words * 4);
    };
    const auto set = [&](const struct kgpu_indirect_extra &one, const uint32_t *w) { // w 是空的：清掉
        static const uint32_t none[64] = {};
        if (!w) w = none;
        const uint64_t address = w[0] | (uint64_t)w[1] << 32;
        switch (one.type) {
        case KGPU_EXTRA_CONSTANTS:
            if (one.count <= 64) put(KGPU_OP_ROOT_CONSTANTS, kgpu_op_root_constants { {}, compute, one.index, one.offset, one.count }, w, one.count);
            break;
        case KGPU_EXTRA_VIEW: put(KGPU_OP_ROOT_VIEW, kgpu_op_root_value { {}, compute, one.index, address }); break;
        case KGPU_EXTRA_VERTEX_BUFFER: put(KGPU_OP_VERTEX_BUFFER, kgpu_op_vertex_buffer { {}, address, one.index, w[3], w[2], 0 }); break; // 地址、几个字节、步长
        case KGPU_EXTRA_INDEX_BUFFER: put(KGPU_OP_INDEX_BUFFER, kgpu_op_index_buffer { {}, address, w[2], w[3] == 42 ? 4u : 2u }); break; // 42：DXGI_FORMAT_R32_UINT
        }
    };
    const struct kgpu_indirect_extra *extra = extras(ind);
    uint32_t size = indirect_words(ind->kind);
    for (uint32_t i = 0; extra && i < ind->extra; i++) size += extra_words(extra[i]);
    for (uint32_t n = 0; n < MIN(count, ind->max_count) && ((uint64_t)n * step + size) * 4 <= have; n++) {
        const uint32_t *w = words + (size_t)n * step;
        for (uint32_t i = 0; extra && i < ind->extra; w += extra_words(extra[i++])) set(extra[i], w);
        if (ind->kind == KGPU_INDIRECT_DRAW) {
            if (w[0] && w[1]) put(KGPU_OP_DRAW, kgpu_op_draw { {}, w[0], w[1], w[2], w[3], ind->topology, 0 });
        } else if (ind->kind == KGPU_INDIRECT_DRAW_INDEXED) {
            if (w[0] && w[1]) put(KGPU_OP_DRAW_INDEXED, kgpu_op_draw_indexed { {}, w[0], w[1], w[2], (int32_t)w[3], w[4], ind->topology });
        } else if (w[0] && w[1] && w[2] && MAX(w[0], MAX(w[1], w[2])) <= 65535) { // 65535：D3D 一次 Dispatch 的上限
            put(KGPU_OP_DISPATCH, kgpu_op_dispatch { {}, w[0], w[1], w[2], 0 });
        }
    }
    for (uint32_t i = 0; extra && i < ind->extra; i++) set(extra[i], nullptr);
    return out;
}
// 听条件的（文档「ID3D12GraphicsCommandList::SetPredication」列的那些：画、算、间接、拷、清、解析）
static bool predicated(uint32_t op)
{
    switch (op) {
    case KGPU_OP_DRAW:
    case KGPU_OP_DRAW_INDEXED:
    case KGPU_OP_INDIRECT:
    case KGPU_OP_DISPATCH:
    case KGPU_OP_COPY_BUFFER:
    case KGPU_OP_COPY_TEXTURE:
    case KGPU_OP_COPY_TEXTURE_TO_BUFFER:
    case KGPU_OP_COPY_BUFFER_TO_TEXTURE:
    case KGPU_OP_CLEAR_COLOR:
    case KGPU_OP_CLEAR_DEPTH:
    case KGPU_OP_CLEAR_VIEW:
    case KGPU_OP_RESOLVE: return true;
    default: return false;
    }
}
// 参数不用我们先整理的一次计算
static bool plain_dispatch(const struct kgpu_op *op)
{
    if (op->op == KGPU_OP_DISPATCH) return true;
    const struct kgpu_op_indirect *ind = (const struct kgpu_op_indirect *)op;
    return op->op == KGPU_OP_INDIRECT && ind->kind == KGPU_INDIRECT_DISPATCH && !ind->count && ind->max_count && !ind->extra;
}
// 深度带模板的一次只能拷一面；没说哪一面的当深度
static MTLBlitOption one_face(id<MTLTexture> texture, uint32_t plane)
{
    if (!has_stencil(texture.pixelFormat)) return MTLBlitOptionNone;
    return plane == KGPU_PLANE_STENCIL ? MTLBlitOptionStencilFromDepthStencil : MTLBlitOptionDepthFromDepthStencil;
}
// 盖住整张的一个三角形，拿一个写死的颜色（或深度）填：只清几块矩形用。整数格式的着色器要出整数
static int number_kind(MTLPixelFormat format) // 0 小数、1 无符号整数、2 带符号整数
{
    switch (format) {
    case MTLPixelFormatR8Uint: case MTLPixelFormatR16Uint: case MTLPixelFormatRG8Uint: case MTLPixelFormatR32Uint: case MTLPixelFormatRG16Uint: case MTLPixelFormatRGBA8Uint:
    case MTLPixelFormatRGB10A2Uint: case MTLPixelFormatRG32Uint: case MTLPixelFormatRGBA16Uint: case MTLPixelFormatRGBA32Uint: return 1;
    case MTLPixelFormatR8Sint: case MTLPixelFormatR16Sint: case MTLPixelFormatRG8Sint: case MTLPixelFormatR32Sint: case MTLPixelFormatRG16Sint: case MTLPixelFormatRGBA8Sint:
    case MTLPixelFormatRG32Sint: case MTLPixelFormatRGBA16Sint: case MTLPixelFormatRGBA32Sint: return 2;
    default: return 0;
    }
}
// 24 位深度和 32 位小数互换：文档「Data Conversion Rules」UNORM 那两条，n 位的 1.0 是 2^n - 1，乘完四舍五入。
// 小数只有 24 位尾数，直接乘 16777215 会先舍一回，拆成 f * 2^24 - f 算（f * 2^24 是准的）；反过来 u / (2^24 - 1) 就是 x + x / 2^24（x = u / 2^24）。
// 1677 万个数来回一遍一个不差（native.mm 的 deep24）
static id<MTLComputePipelineState> deep24_pipeline(bool to_buffer)
{
    static id<MTLComputePipelineState> made[2];
    static std::once_flag once;
    std::call_once(once, [] {
        const char *source = R"(#include <metal_stdlib>
#pragma METAL fp math_mode(safe)
using namespace metal;
struct Place { uint from, from_row, to, to_row; }; // 都按 4 字节数
kernel void keainie_deep_out(device const float *from [[buffer(0)]], device uint *to [[buffer(1)]], constant Place &p [[buffer(2)]], uint2 at [[thread_position_in_grid]])
{
    const float f = from[p.from + at.y * p.from_row + at.x], v = f > 0 ? min(f, 1.0f) : 0.0f; // NaN 当 0
    const float n = v * 16777216.0f, low = floor(n), rest = (n - low) - v;
    to[p.to + at.y * p.to_row + at.x] = uint(low) + (rest >= 0.5f ? 1u : 0u) - (rest < -0.5f ? 1u : 0u);
}
kernel void keainie_deep_in(device const uint *from [[buffer(0)]], device float *to [[buffer(1)]], constant Place &p [[buffer(2)]], uint2 at [[thread_position_in_grid]])
{
    const float x = float(from[p.from + at.y * p.from_row + at.x] & 0xffffffu) * 0x1p-24f;
    to[p.to + at.y * p.to_row + at.x] = x + x * 0x1p-24f;
}
)";
        made[0] = small_pipeline(source, "keainie_deep_in");
        made[1] = small_pipeline(source, "keainie_deep_out");
    });
    return made[to_buffer];
}
static id<MTLRenderPipelineState> flat_pipeline(MTLPixelFormat format, NSUInteger samples, bool deep)
{
    static std::mutex lock;
    static std::map<std::pair<NSUInteger, NSUInteger>, id<MTLRenderPipelineState>> made; // 建不成的也记着，不反复试
    std::lock_guard<std::mutex> hold(lock);
    auto found = made.find({ (NSUInteger)format, samples });
    if (found != made.end()) return found->second;
    static const char *types[3] = { "float4", "uint4", "int4" };
    NSString *source = [NSString stringWithFormat:@"#include <metal_stdlib>\nusing namespace metal;\n"
                                                   "vertex float4 keainie_flat(uint id [[vertex_id]]) { return float4(id == 1 ? 3 : -1, id == 2 ? 3 : -1, 0, 1); }\n"
                                                   "fragment %s keainie_color(constant float4 &value [[buffer(0)]]) { return %s(value); }\n"
                                                   "struct Deep { float value [[depth(any)]]; };\n"
                                                   "fragment Deep keainie_depth(constant float &value [[buffer(0)]]) { return { value }; }\n",
                                                  types[number_kind(format)], types[number_kind(format)]];
    NSError *failed = nil;
    id<MTLLibrary> library = [device() newLibraryWithSource:source options:compile_options(31) error:&failed];
    MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
    desc.vertexFunction = [library newFunctionWithName:@"keainie_flat"];
    desc.fragmentFunction = [library newFunctionWithName:deep ? @"keainie_depth" : @"keainie_color"];
    desc.rasterSampleCount = samples;
    if (deep) desc.depthAttachmentPixelFormat = format;
    else desc.colorAttachments[0].pixelFormat = format;
    if (deep && has_stencil(format)) desc.stencilAttachmentPixelFormat = format;
    id<MTLRenderPipelineState> state = desc.vertexFunction && desc.fragmentFunction ? [device() newRenderPipelineStateWithDescriptor:desc error:&failed] : nil;
    if (!state) fprintf(stderr, "keainie-d3d12: 只清几块矩形的管线建不成（格式 %lu）：%s\n", (unsigned long)format, failed.localizedDescription.UTF8String);
    return made[{ (NSUInteger)format, samples }] = state;
}
static id<MTLDepthStencilState> flat_depth(bool depth, bool stencil)
{
    static std::mutex lock;
    static id<MTLDepthStencilState> made[2][2];
    std::lock_guard<std::mutex> hold(lock);
    if (made[depth][stencil]) return made[depth][stencil];
    MTLDepthStencilDescriptor *desc = [MTLDepthStencilDescriptor new];
    desc.depthCompareFunction = MTLCompareFunctionAlways;
    desc.depthWriteEnabled = depth;
    if (stencil) {
        MTLStencilDescriptor *face = [MTLStencilDescriptor new];
        face.depthStencilPassOperation = MTLStencilOperationReplace;
        desc.frontFaceStencil = desc.backFaceStencil = face;
    }
    return made[depth][stencil] = [device() newDepthStencilStateWithDescriptor:desc];
}

// 解析里 Metal 自己不会的那几种（文档「D3D12_RESOLVE_MODE」）：盖住整块画一个三角形，像素着色器一个采样点一个采样点地读。
// mode：1 最小、2 最大、3 平均。from、to 是两边的哪一面，没有两面的是 KGPU_PLANE_ALL（颜色）
static id<MTLRenderPipelineState> gather_pipeline(MTLPixelFormat source, uint32_t from, MTLPixelFormat format, uint32_t to, uint32_t mode, NSUInteger samples)
{
    static std::mutex lock;
    static std::map<std::array<NSUInteger, 5>, id<MTLRenderPipelineState>> made; // 建不成的也记着，不反复试
    const int kind = from == KGPU_PLANE_STENCIL ? 1 : from == KGPU_PLANE_DEPTH ? 0 : number_kind(source);
    const std::array<NSUInteger, 5> key = { from * 4 + (NSUInteger)kind, (NSUInteger)format, to, mode, samples };
    std::lock_guard<std::mutex> hold(lock);
    auto found = made.find(key);
    if (found != made.end()) return found->second;
    static const char *types[3] = { "float", "uint", "int" };
    const std::string type = types[kind], four = type + "4", count = std::to_string(samples);
    const std::string read = from == KGPU_PLANE_DEPTH ? "float4(from.read(at, i), 0, 0, 1)" : from == KGPU_PLANE_STENCIL ? "uint4(from.read(at, i).r, 0, 0, 1)" : "from.read(at, i)";
    std::string source_text = "#include <metal_stdlib>\nusing namespace metal;\n"
                              "vertex float4 keainie_flat(uint id [[vertex_id]]) { return float4(id == 1 ? 3 : -1, id == 2 ? 3 : -1, 0, 1); }\n"
                              "struct Out { " + std::string(to == KGPU_PLANE_DEPTH ? "float value [[depth(any)]]" : to == KGPU_PLANE_STENCIL ? "uint value [[stencil]]" : four + " value [[color(0)]]") + "; };\n"
                              "fragment Out keainie_gather(float4 p [[position]], constant int2 &shift [[buffer(0)]], " +
                              (from == KGPU_PLANE_DEPTH ? std::string("depth2d_ms<float, access::read>") : "texture2d_ms<" + type + ", access::read>") + " from [[texture(0)]]" +
                              ")\n{\n    const uint2 at = uint2(int2(p.xy) + shift);\n    uint i = 0;\n    " + four + " v = " + read + ";\n";
    source_text += "    for (i = 1; i < " + count + "; i++) v = " + (mode == 1 ? "min(v, " + read + ")" : mode == 2 ? "max(v, " + read + ")" : "v + " + read) + ";\n";
    if (mode == 3) source_text += "    v = v / " + four + "(" + count + ");\n";
    source_text += "    return { v" + std::string(to == KGPU_PLANE_ALL ? "" : ".r") + " };\n}\n";
    NSError *failed = nil;
    id<MTLLibrary> library = [device() newLibraryWithSource:@(source_text.c_str()) options:compile_options(31) error:&failed];
    MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
    desc.vertexFunction = [library newFunctionWithName:@"keainie_flat"];
    desc.fragmentFunction = [library newFunctionWithName:@"keainie_gather"];
    if (to == KGPU_PLANE_ALL) desc.colorAttachments[0].pixelFormat = format;
    else desc.depthAttachmentPixelFormat = format;
    if (to != KGPU_PLANE_ALL && has_stencil(format)) desc.stencilAttachmentPixelFormat = format;
    id<MTLRenderPipelineState> state = desc.vertexFunction && desc.fragmentFunction ? [device() newRenderPipelineStateWithDescriptor:desc error:&failed] : nil;
    if (!state) fprintf(stderr, "keainie-d3d12: 读采样点的管线建不成（格式 %lu 到 %lu、面 %u 到 %u、做法 %u）：%s\n", (unsigned long)source, (unsigned long)format, from, to, mode,
                        failed.localizedDescription.UTF8String);
    return made[key] = state;
}
static bool is_deep(MTLPixelFormat format) { return format >= MTLPixelFormatDepth16Unorm && format <= MTLPixelFormatX24_Stencil8; }
// 这种颜色格式 Metal 会不会自己解析成平均（苹果的格式表「Resolve」一列）：整数的不会，三十二位小数的从 Apple9 起
static bool averages(MTLPixelFormat format)
{
    if (number_kind(format)) return false;
    if (format != MTLPixelFormatR32Float && format != MTLPixelFormatRG32Float && format != MTLPixelFormatRGBA32Float) return true;
    static const bool can = [device() supportsFamily:MTLGPUFamilyApple9];
    return can;
}

// 排队等前面、放后面的时候算上哪几个阶段：全部（几何着色器、曲面细分走的是物体、网格阶段）
static constexpr MTLRenderStages EVERY_RENDER_STAGE = MTLRenderStageVertex | MTLRenderStageFragment | MTLRenderStageObject | MTLRenderStageMesh;

struct Recorder {
    std::string why; // 最近一次画、算没做成的原因（交命令时答给 Windows 那一半记进调用记录）
    uint64_t unbuilt_compute_key = 0, unbuilt_graphics_key[2] = {}; // 设了但没建成的管线是哪个着色器（交完记录开着时才有名字），报没做成时带上
    bool no(const char *what, const kdxil::Resource *r = nullptr, const char *detail = nullptr)
    {
        char text[160];
        if (r) snprintf(text, sizeof text, "%s：%s（类 %u、寄存器 %u、空间 %u、形状 %u）", what, detail ? detail : "", (unsigned)r->cls, r->lower, r->space, (unsigned)r->shape);
        else snprintf(text, sizeof text, "%s", what);
        why = text;
        return false;
    }
    void fail(struct kgpu_execute *args, uint32_t op, const char *what = nullptr)
    {
        if (what) why = what;
        args->error = op;
        args->errors++;
        snprintf(args->error_why, sizeof args->error_why, "%s", why.c_str());
    }
    // 正数着遮挡查询、系统又不会隔着渲染过程接着数（macOS 26 以前）：能不断开就不断开，断开了只数得到后一段
    bool one_pass_count() const { return counting && !counts_across(); }
    // 画之前：拓扑认得、有管线、有索引缓冲（带索引的）、开得了渲染过程、着色器要的资源都找得到
    bool ready_to_draw(bool known, bool need_index)
    {
        if (!known) return no("画：图元拓扑不认");
        if (!pipeline) {
            if (!unbuilt_graphics_key[0] && !unbuilt_graphics_key[1]) return no("画：没有图形管线（没建成或没设）");
            char what[96];
            snprintf(what, sizeof what, "画：图形管线没建成 vs=%016llx ps=%016llx", (unsigned long long)unbuilt_graphics_key[0], (unsigned long long)unbuilt_graphics_key[1]);
            return no(what);
        }
        if (need_index && !index.buffer) return no("画：没有索引缓冲");
        why.clear();
        // 隔着屏障，前面的画读、这一条写：显卡一个图块一个图块地画，不断开的话，后做的图块里前一条画读到的是这一条写的（探针 wash_read_write）
        if (parted && pipeline->writes && !one_pass_count()) end_render();
        if (!renderer()) return why.empty() ? no("画：开不了渲染过程") : false;
        drew_writes |= pipeline->writes;
        return bind_graphics();
    }
    // 走网格那条路的两个阶段：物体（只有曲面细分有）、网格
    void mesh_bytes(bool object, const void *bytes, size_t length, uint32_t slot)
    {
        if (object) [render setObjectBytes:bytes length:length atIndex:slot];
        else [render setMeshBytes:bytes length:length atIndex:slot];
    }
    void mesh_buffer(bool object, id<MTLBuffer> buffer, uint64_t offset, uint32_t slot)
    {
        if (object) [render setObjectBuffer:buffer offset:offset atIndex:slot];
        else [render setMeshBuffer:buffer offset:offset atIndex:slot];
    }
    bool bind_mesh_stage(bool object, const std::vector<kdxil::Resource> &resources, const std::vector<Source> &sources, std::vector<uint32_t> &facts)
    {
        std::vector<uint32_t> scratch;
        for (size_t i = 0; i < resources.size(); i++) {
            const kdxil::Resource &r = resources[i];
            Found f;
            fetch(roots[0], r, sources[i], f);
            if (f.kind == Found::NOTHING && !stand_in(r, f)) return no("光栅化以前的着色器的资源找不到、替身也建不出", &r, f.missing);
            tell(facts, r, f);
            switch (f.kind) {
            case Found::BYTES:
                padded(f, scratch);
                mesh_bytes(object, scratch.data(), scratch.size() * 4, r.slot);
                break;
            case Found::BUFFER: mesh_buffer(object, f.buffer, f.offset, r.slot); break;
            case Found::TEXTURE:
                if (object) [render setObjectTexture:f.texture atIndex:r.slot];
                else [render setMeshTexture:f.texture atIndex:r.slot];
                break;
            case Found::SAMPLER:
                if (object) [render setObjectSamplerState:f.sampler atIndex:r.slot];
                else [render setMeshSamplerState:f.sampler atIndex:r.slot];
                break;
            default: return no("光栅化以前的着色器的资源找不到", &r, f.missing);
            }
        }
        return true;
    }
    // 带几何着色器的管线：顶点、几何着色器的资源都绑在网格阶段（几何着色器的号接在顶点着色器后面，见 pipeline_create）。
    // 曲面细分的：顶点、外壳着色器在物体阶段，域着色器在网格阶段
    bool bind_mesh()
    {
        const bool patches = pipeline->object_threads != 0;
        std::vector<uint32_t> first, second;
        std::vector<uint32_t> &last = patches ? second : first; // 几个着色器共用一份 kfacts
        if (!bind_mesh_stage(patches, pipeline->vertex_resources, plans[0]->first, first) || !bind_mesh_stage(true, pipeline->hull_resources, plans[0]->hull, first) ||
            !bind_mesh_stage(false, pipeline->geometry_resources, plans[0]->geometry, last))
            return false;
        if (!first.empty()) mesh_bytes(patches, first.data(), first.size() * 4, kdxil::FACTS_SLOT);
        if (!second.empty()) mesh_bytes(false, second.data(), second.size() * 4, kdxil::FACTS_SLOT);
        return true;
    }
    // Metal 的条带总在索引格式的最大值断开，成列表的图元从不断开；D3D12 照管线的断开值（探针 cut_*）。平常的程序两样正好一样，
    // 断开值和索引宽对不上的说一声（列在 answers/gaps.tsv）
    void note_cut(uint32_t topology)
    {
        static bool said;
        if (said || !pipeline->strip_cut || (topology != 3 && topology != 5) || (pipeline->strip_cut == 2) == (index.bytes == 4)) return;
        said = true;
        fprintf(stderr, "keainie-d3d12: 没做 索引条带断开值（%s）和索引宽（%u 位）对不上的条带，照索引宽断开\n", pipeline->strip_cut == 2 ? "0xffffffff" : "0xffff", index.bytes * 8);
    }
    // 索引里断开的都在哪，画以前在显卡上列成表（kdxil::cut_entries）。都在同一趟渲染里做，只用物体着色器：先一块一块数，再顺着加，中间隔两道屏障
    bool list_cuts(kdxil::MeshDraw &d, uint32_t n)
    {
        d.blocks = (d.count + kdxil::CUT_BLOCK - 1) / kdxil::CUT_BLOCK;
        id<MTLBuffer> table = [device() newBufferWithLength:(NSUInteger)d.blocks * 24 + 8 options:MTLResourceStorageModePrivate];
        if (!table) return no("画：索引断开值的表建不出来");
        d.cuts = table.gpuAddress + (uint64_t)d.blocks * 16;
        [render setRenderPipelineState:pipeline.cuts];
        [render setObjectBuffer:table offset:0 atIndex:kdxil::CUT_TABLE_SLOT];
        [render setObjectBuffer:index.buffer offset:index.offset & ~255ull atIndex:kdxil::MESH_INDEX_SLOT];
        [render setObjectBytes:&d length:sizeof d atIndex:kdxil::MESH_DRAW_SLOT];
        for (uint32_t pass = 0; pass < 2; pass++) {
            const uint32_t what[4] = { pass, n };
            [render setObjectBytes:what length:sizeof what atIndex:kdxil::CUT_PASS_SLOT];
            [render drawMeshThreadgroups:MTLSizeMake(pass ? 1 : d.blocks, 1, 1) threadsPerObjectThreadgroup:MTLSizeMake(1, 1, 1) threadsPerMeshThreadgroup:MTLSizeMake(1, 1, 1)];
            [render memoryBarrierWithScope:MTLBarrierScopeBuffers afterStages:MTLRenderStageObject beforeStages:MTLRenderStageObject | MTLRenderStageMesh];
        }
        [render useResource:table usage:MTLResourceUsageRead stages:MTLRenderStageObject | MTLRenderStageMesh]; // 画的时候按地址读它
        [render setRenderPipelineState:(__bridge id<MTLRenderPipelineState>)raster.state];
        return true;
    }
    // 带几何着色器的画：一个线程组管一个输入图元的一个几何实例，组里自己读顶点、索引（mesh_entry 写的）。曲面细分的：一个物体线程组管一块面（patch_entry）。
    // 顶点缓冲、索引缓冲按 256 字节对齐绑上，零头和步长经 MESH_DRAW_SLOT 告诉着色器
    bool draw_mesh(uint32_t topology, uint32_t count, uint32_t instances, uint32_t first, int32_t base_vertex, uint32_t first_instance, bool indexed)
    {
        uint32_t n = pipeline->gs_vertices;
        bool strip = topology == 3 || topology == 5;
        const bool patches = pipeline->object_threads != 0; // 拓扑 33 到 64：一块面 1 到 32 个控制点
        uint32_t wants = patches ? (topology > 32 && topology <= 64 ? topology - 32 : 0) : topology == 1 ? 1 : topology == 2 || topology == 3 ? 2 : topology == 4 || topology == 5 ? 3 : 0;
        if (wants != n || !n) return no(patches ? "画：图元拓扑的控制点数和外壳着色器要的对不上" : "画：图元拓扑和几何着色器的输入图元对不上");
        kdxil::MeshDraw d = {};
        d.prims = strip ? (count >= n ? count - n + 1 : 0) : count / n;
        if (!d.prims || !instances) return true;
        d.instances = instances;
        d.first_instance = first_instance;
        d.first = first;
        d.indexed = indexed;
        d.strip = strip;
        d.base_vertex = base_vertex;
        d.layers = pass_layers;
        d.viewports = KGPU_MAX_VIEWPORTS;
        if (indexed) {
            d.index_offset = (uint32_t)(index.offset & 255);
            d.index32 = index.bytes == 4;
            d.index_size = index.size;
            d.count = count;
            d.cut = pipeline->strip_cut == 1 ? 0xffff : pipeline->strip_cut == 2 ? 0xffffffff : 0;
            if (d.cut && count > 2 * kdxil::CUT_BLOCK && !list_cuts(d, n)) return false; // 少的当场从头数，不值得多跑两条
        }
        for (uint32_t slot = 0; slot < KGPU_INPUT_SLOTS; slot++) {
            uint8_t at = pipeline->vertex_index[slot];
            if (at == 0xff) continue;
            if (at >= kdxil::MESH_VERTEX_SLOTS) return no("画：走网格着色器的管线用了超过 12 个顶点缓冲");
            uint64_t offset = vertices[slot].buffer ? vertices[slot].offset : 0;
            mesh_buffer(patches, vertices[slot].buffer ?: blank_buffer(), offset & ~255ull, kdxil::MESH_VERTEX_SLOT + at);
            d.offsets[at] = (uint32_t)(offset & 255);
            d.strides[at] = vertices[slot].buffer ? vertices[slot].stride : 0;
            d.sizes[at] = vertices[slot].buffer ? vertices[slot].size : 0;
        }
        mesh_buffer(patches, indexed ? index.buffer : blank_buffer(), indexed ? index.offset & ~255ull : 0, kdxil::MESH_INDEX_SLOT);
        mesh_bytes(false, &d, sizeof d, kdxil::MESH_DRAW_SLOT);
        if (patches) mesh_bytes(true, &d, sizeof d, kdxil::MESH_DRAW_SLOT);
        uint64_t groups = (uint64_t)d.prims * pipeline->gs_instances * instances;
        if (groups > 0xffffffffull) return no("画：走网格着色器的画一次太多图元");
        if (submit_log() && mesh_note.size() < 600)
            mesh_note += " [" + std::to_string(groups) + " 组 拓扑 " + std::to_string(topology) + " 实例 " + std::to_string(instances) + " 共 " + std::to_string(pass_layers) + " 层]";
        [render drawMeshThreadgroups:MTLSizeMake((NSUInteger)groups, 1, 1) threadsPerObjectThreadgroup:MTLSizeMake(patches ? pipeline->object_threads : 1, 1, 1)
              threadsPerMeshThreadgroup:MTLSizeMake(patches ? pipeline->mesh_threads : 1, 1, 1)];
        return true;
    }
    id<MTLCommandBuffer> commands;
    id<MTLRenderCommandEncoder> render;
    id<MTLBlitCommandEncoder> blit;
    kgpu_op_set_targets targets = {};
    KeainiePipeline *pipeline = nil;
    uint32_t viewport_count = 0, scissor_count = 0;
    struct kgpu_viewport viewports[KGPU_MAX_VIEWPORTS] = {};
    struct kgpu_scissor scissors[KGPU_MAX_VIEWPORTS] = {};
    uint32_t views_set = 0; // 渲染编码器上现在设着几个视口、裁剪框
    // 着色器自己挑第几个的管线十六个都设，别的只用得到头一个
    uint32_t views_wanted() const { return pipeline && pipeline->picks_view ? KGPU_MAX_VIEWPORTS : 1; }
    struct Vertex {
        id<MTLBuffer> buffer;
        uint64_t offset;
        uint32_t stride, size;
    } vertices[KGPU_INPUT_SLOTS] = {};
    uint32_t width = 0, height = 0; // 当前渲染目标的大小（裁剪要夹在里面）
    // 这一趟一个附件都没有时，开的是几个采样点的（有附件的是 0）。采样点数、宽高是照头一条画定的，后面的不合适就断开重开（探针 bare_*）
    uint32_t bare = 0;
    void view_edges(float &right, float &bottom) const // 设着的视口最远到哪
    {
        right = bottom = 1;
        for (uint32_t i = 0; i < viewport_count; i++) right = MAX(right, viewports[i].x + viewports[i].width), bottom = MAX(bottom, viewports[i].y + viewports[i].height);
    }
    void leave_bare(uint32_t samples)
    {
        float right, bottom;
        view_edges(right, bottom);
        if (render && bare && (samples != bare || right > width || bottom > height)) end_render();
    }
    uint32_t pass_layers = 1;       // 当前渲染过程一共几层
    uint32_t kinds[64] = {};        // KEAINIE_D3D12_SUBMIT_LOG 开着时：每种命令几条、网格画的大小
    uint64_t big_draw = 0, big_compute = 0; // 同上：这个命令缓冲里最大的一条画（顶点数乘实例数）、最大的一条算（几组），连同是哪个着色器
    char big_draw_what[160] = "", big_compute_what[96] = "";
    std::string mesh_note;
    uint32_t stencil_ref = 0;
    float blend_color[4] = { BLEND_FACTOR_START };
    id<MTLBuffer> visibility;    // 渲染过程的可见性结果缓冲（开着的遮挡查询那个堆的）
    bool counting = false;       // 有遮挡查询开着
    bool timing = false; // 这一串编的时候量每个编码器（只在一串接一串编的时候，见 encode）
    std::string timed; // 正在计时：这个编码器里有些什么
    unsigned timed_items = 0;
    void timed_note(const char *what, uint64_t a, uint64_t b, uint64_t x, uint64_t y)
    {
        if (!timing) return;
        char text[160];
        if (timed_items++ < 400) {
            snprintf(text, sizeof text, " %s,%016llx,%016llx,%llu,%llu", what, (unsigned long long)a, (unsigned long long)b, (unsigned long long)x, (unsigned long long)y);
            timed += text;
        }
    }
    void timed_cut(const char *kind) // 编码器刚收尾：到这里交一个命令缓冲，做完了记下它在 GPU 上的起止
    {
        if (!timing) return;
        char head[80];
        snprintf(head, sizeof head, "%s%s %ux%u %u", kind, chain ? "链" : "", kind[0] == 'R' ? width : 0, kind[0] == 'R' ? height : 0, timed_items);
        NSString *line = @((std::string(head) + timed).c_str());
        timed.clear();
        timed_items = 0;
        [commands addCompletedHandler:^(id<MTLCommandBuffer> ran) {
            std::lock_guard<std::mutex> hold(control_lock);
            fprintf(control_times, "%.1f %.1f %s\n", ran.GPUStartTime * 1e6, ran.GPUEndTime * 1e6, line.UTF8String);
        }];
        [commands commit];
        commands = [queue() commandBuffer];
    }
    // 时间戳：命令缓冲跑完以后在 CPU 上解析，直接写进程序给的缓冲（见 KGPU_OP_RESOLVE_QUERY）
    struct LateResolve {
        std::vector<Tick> from; // 每一号的数在哪
        id<MTLBuffer> to;
        uint64_t offset;
    };
    std::vector<LateResolve> late;
    std::vector<LateResolve> floors; // 在显卡上解析的：to 是对照表，每一项（16 字节）的下限等到交出去的时候填，offset 是下限在一项里的位置
    uint64_t counting_offset = 0;
    struct Index {
        id<MTLBuffer> buffer;
        uint64_t offset;
        MTLIndexType type;
        uint32_t bytes, size;
    } index = {};
    bool parted = false;      // 开着的这一趟里放过屏障：后面的画要写可读写资源的话，得等前面的读完
    bool drew_writes = false; // 开着的这一趟里，有画往可读写资源里写过
    bool copied = false; // 开过拷贝过程，后面还没开过画或计算
    id<MTLComputeCommandEncoder> computer_encoder;
    KeainiePipeline *compute_pipeline = nil;
    id<MTLBuffer> heaps[2]; // SetDescriptorHeaps：资源堆、采样器堆的内存（KGPU_HEAP_MEMORY）
    // 着色器从堆里取的资源没绑在编码器上，Metal 排不出先后（它只看绑上的）。这一次交的命令里用到这种管线，
    // 就让编码器一个接一个：每个开头等这道栅栏、结尾放行（D3D12 的 ResourceBarrier 我们不翻译，这里一律当有）
    id<MTLFence> chain;
    void wait_chain(id<MTLCommandEncoder> e)
    {
        if (!chain || !e) return;
        if ([e conformsToProtocol:@protocol(MTLRenderCommandEncoder)])
            [(id<MTLRenderCommandEncoder>)e waitForFence:chain beforeStages:EVERY_RENDER_STAGE];
        else if ([e conformsToProtocol:@protocol(MTLComputeCommandEncoder)]) [(id<MTLComputeCommandEncoder>)e waitForFence:chain];
        else [(id<MTLBlitCommandEncoder>)e waitForFence:chain];
    }
    void pass_chain(id<MTLCommandEncoder> e)
    {
        if (!chain || !e) return;
        if ([e conformsToProtocol:@protocol(MTLRenderCommandEncoder)])
            [(id<MTLRenderCommandEncoder>)e updateFence:chain afterStages:EVERY_RENDER_STAGE];
        else if ([e conformsToProtocol:@protocol(MTLComputeCommandEncoder)]) [(id<MTLComputeCommandEncoder>)e updateFence:chain];
        else [(id<MTLBlitCommandEncoder>)e updateFence:chain];
    }
    // 建一个就地用完的编码器（清屏、采时间戳、交到窗口）：前后也排进这一串
    void one_shot(id<MTLCommandEncoder> e, void (^work)(void))
    {
        wait_chain(e);
        if (work) work();
        pass_chain(e);
        [e endEncoding];
        timed_cut("O");
    }
    // 图形、计算各一套根签名和根参数：根常量的值、根描述符的地址、描述符表头那一格的地址
    struct Root {
        KeainieRoot *signature = nil;
        std::vector<std::vector<uint32_t>> constants;
        std::vector<uint64_t> values;
        // 间接画、间接算带着根常量：每条各有一份，在这个缓冲里（spread_constants 拼的）
        id<MTLBuffer> spread;
        uint64_t spread_for = 0, spread_span = 0, spread_offset = 0; // 哪几个根参数换成它（一位一个，一个占 span 字节，挨着排）；现在这一条的在里头从哪个字节起
        uint64_t changed = 0; // 上一次绑完以后改过哪几个（一位一个；根签名最多 64 项）
        void reset(KeainieRoot *r)
        {
            signature = r;
            size_t n = r ? r->parameters.size() : 0;
            constants.assign(n, {});
            values.assign(n, 0);
            changed = ~0ull;
            for (size_t i = 0; i < n; i++) constants[i].assign(r->parameters[i].count, 0);
        }
    } roots[2];

    unsigned moved = 0; // 换过次序的计算有几次（交完记录里写）
    // 一条列表分几段交的（见 execute），这两样和别的状态一起带到下一段
    bool skipping = false;    // SetPredication 的条件合了：画、算、清、拷、解析都不做
    id<MTLBuffer> seen;       // 上一段末尾抄出来的条件
    bool from_heap = false;   // 前面几段设过从描述符堆里取资源的管线，后面可能接着用
    void next_part(id<MTLCommandBuffer> to) // 换一个命令缓冲接着录：记录用的那些数从头来
    {
        commands = to;
        late.clear(), floors.clear();
        memset(kinds, 0, sizeof kinds);
        big_draw = big_compute = 0, moved = 0;
        mesh_note.clear();
    }
    struct Later { // 挪过位置的一次计算：那时候的管线、根参数
        const struct kgpu_op *op;
        KeainiePipeline *pipeline;
        Root root;
    };
    void adopt(Later &l)
    {
        if (l.pipeline != compute_pipeline || l.root.signature != roots[1].signature) plans[1] = nullptr;
        compute_pipeline = l.pipeline;
        roots[1] = std::move(l.root); // 收着的时候 changed 只增不清，所以同一条管线的几次（次序不会变）照着它改就够；换了管线的本来就全绑
    }
    // 从 at（一次计算）起，到隔开的地方为止有几次计算；stop 是最后一次后面。重的排在轻的后面才值得挪
    bool line_up(const uint8_t *at, const uint8_t *end, const uint8_t *&stop) const
    {
        const uint32_t kind = compute_pipeline->commutes;
        uint32_t weight = compute_pipeline->weight, least = ~0u, now = kind;
        bool worth = false;
        const uint8_t *const start = stop;
        while (at + sizeof(struct kgpu_op) <= end) {
            const struct kgpu_op *op = (const struct kgpu_op *)at;
            if (op->bytes < sizeof *op || at + op->bytes > end) break;
            at += op->bytes;
            if (plain_dispatch(op)) {
                if (stop != start && now != kind) break;
                worth |= kind && weight > least;
                least = MIN(least, weight);
                stop = at;
            } else if (op->op == KGPU_OP_SET_PIPELINE) {
                KeainiePipeline *next = borrow(((const struct kgpu_op_set_pipeline *)op)->pipeline);
                if (next && next->is_compute) weight = next->weight, now = next->commutes;
            } else if (op->op == KGPU_OP_DESCRIPTOR_HEAPS || op->op == KGPU_OP_BARRIER || !only_state(op->op)) break;
        }
        return worth;
    }

    // 清屏先记着，不马上开过程（文档「ClearRenderTargetView」「ClearDepthStencilView」只说清完是什么样）：后面紧接着往这上面画的，
    // 就把那一趟的「载入」换成「清掉」；别的活（算、拷、画到别处、采时间戳、上屏）或者列表完了，之前先单独清。记着的时候没有开着的编码器
    struct Wash {
        id<MTLTexture> texture;
        uint32_t mip, layer, layers;
        uint32_t flags = 0; // 0 清颜色；深度 1、模板 2
        double value[4] = {};
        double depth = 0;
        uint32_t stencil = 0;
    };
    std::vector<Wash> washes;
    // 视图换算到原来那张纹理的第几级、第几层
    static id<MTLTexture> whole(id<MTLTexture> texture, NSUInteger &mip, NSUInteger &layer)
    {
        while (id<MTLTexture> parent = texture.parentTexture) {
            mip += texture.parentRelativeLevel;
            layer += texture.parentRelativeSlice;
            texture = parent;
        }
        return texture;
    }
    static bool same_place(const Wash &w, id<MTLTexture> texture, uint32_t mip, uint32_t layer)
    {
        if (w.texture == texture) return w.mip == mip && w.layer == layer;
        NSUInteger a_mip = w.mip, a_layer = w.layer, b_mip = mip, b_layer = layer;
        return whole(w.texture, a_mip, a_layer) == whole(texture, b_mip, b_layer) && a_mip == b_mip && a_layer == b_layer &&
               w.texture.pixelFormat == texture.pixelFormat; // 格式不同，清的颜色写成的位就不同
    }
    void wash(const Wash &w)
    {
        end_render();
        end_blit();
        end_compute();
        for (Wash &old : washes) {
            NSUInteger mip = 0, layer = 0;
            if (whole(old.texture, mip, layer) != whole(w.texture, mip, layer)) continue;
            if (same_place(old, w.texture, w.mip, w.layer) && old.layers == w.layers && !old.flags == !w.flags) { // 又清一遍：后一次的算数
                if (!w.flags) memcpy(old.value, w.value, sizeof old.value);
                if (w.flags & 1) old.depth = w.depth;
                if (w.flags & 2) old.stencil = w.stencil;
                old.flags |= w.flags;
                return;
            }
            rinse(); // 同一张纹理的别处，可能盖着一块：先做掉，次序不乱
            break;
        }
        washes.push_back(w);
        if (!(tidy() & 2)) rinse();
    }
    // 只清几块（文档「ClearRenderTargetView」「ClearDepthStencilView」的 pRects；出界的夹到边上，空的、反着的不算，探针 rects_）：
    // Metal 只会整张清，开一趟原样留着的画，一块画一个方块，不管程序设的裁剪、混合、写哪几个分量
    bool wash_rects(const Wash &w, const int32_t *rects, uint32_t count)
    {
        if (!count) return wash(w), true;
        if (!w.texture) return true;
        const int32_t wide = (int32_t)MAX(w.texture.width >> w.mip, (NSUInteger)1), high = (int32_t)MAX(w.texture.height >> w.mip, (NSUInteger)1);
        std::vector<MTLScissorRect> parts;
        for (uint32_t i = 0; i < count; i++) {
            const int32_t left = MAX(rects[i * 4], 0), top = MAX(rects[i * 4 + 1], 0), right = MIN(rects[i * 4 + 2], wide), bottom = MIN(rects[i * 4 + 3], high);
            if (left >= right || top >= bottom) continue;
            if (!left && !top && right == wide && bottom == high) return wash(w), true; // 盖住整张：就是整张清
            parts.push_back({ (NSUInteger)left, (NSUInteger)top, (NSUInteger)(right - left), (NSUInteger)(bottom - top) });
        }
        if (parts.empty()) return true;
        id<MTLRenderPipelineState> pipeline = flat_pipeline(w.texture.pixelFormat, w.texture.sampleCount, w.flags != 0);
        if (!pipeline) return no("只清几块：这种格式的管线建不成");
        const bool stencil = has_stencil(w.texture.pixelFormat);
        id<MTLDepthStencilState> depth = w.flags ? flat_depth(w.flags & 1, stencil && (w.flags & 2)) : nil;
        end_render();
        end_blit();
        end_compute();
        rinse();
        const struct { float rgba[4]; } color = { { (float)w.value[0], (float)w.value[1], (float)w.value[2], (float)w.value[3] } }; // 块里带不进数组
        const float deep = (float)w.depth;
        for (uint32_t l = 0; l < w.layers; l++) {
            MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
            auto keep = [&](MTLRenderPassAttachmentDescriptor *a) {
                a.texture = w.texture;
                a.level = w.mip;
                if (w.texture.textureType == MTLTextureType3D) a.depthPlane = w.layer + l;
                else a.slice = w.layer + l;
                a.loadAction = MTLLoadActionLoad;
                a.storeAction = MTLStoreActionStore;
            };
            if (!w.flags) keep(pass.colorAttachments[0]);
            else keep(pass.depthAttachment);
            if (w.flags && stencil) keep(pass.stencilAttachment);
            id<MTLRenderCommandEncoder> e = [commands renderCommandEncoderWithDescriptor:pass];
            one_shot(e, ^{
                [e setRenderPipelineState:pipeline];
                if (depth) [e setDepthStencilState:depth], [e setStencilReferenceValue:w.stencil];
                if (w.flags) [e setFragmentBytes:&deep length:sizeof deep atIndex:0];
                else [e setFragmentBytes:&color length:sizeof color atIndex:0];
                for (const MTLScissorRect &part : parts) {
                    [e setScissorRect:part];
                    [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
                }
            });
        }
        return true;
    }
    static void wash_color(MTLRenderPassDescriptor *pass, NSUInteger i, const Wash &w)
    {
        pass.colorAttachments[i].loadAction = MTLLoadActionClear;
        pass.colorAttachments[i].clearColor = MTLClearColorMake(w.value[0], w.value[1], w.value[2], w.value[3]);
    }
    static void wash_depth(MTLRenderPassDescriptor *pass, const Wash &w)
    {
        if (w.flags & 1) {
            pass.depthAttachment.loadAction = MTLLoadActionClear;
            pass.depthAttachment.clearDepth = w.depth;
            // 16 位的：D3D 四舍五入（探针 many_deep_to_color_16），Metal 画的时候也是，只有清的时候直接截断，先凑到那一级上面一点
            if (pass.depthAttachment.texture.pixelFormat == MTLPixelFormatDepth16Unorm) pass.depthAttachment.clearDepth = MIN((floor(MIN(MAX((double)w.depth, 0.0), 1.0) * 65535.0 + 0.5) + 0.25) / 65535.0, 1.0);
        }
        if ((w.flags & 2) && has_stencil(w.texture.pixelFormat)) {
            pass.stencilAttachment.loadAction = MTLLoadActionClear;
            pass.stencilAttachment.clearStencil = w.stencil;
        }
    }
    void rinse() // 记着的清屏单独做掉：只有「载入时清掉」、什么都不画的渲染过程，视图看几层就几个
    {
        std::vector<Wash> all;
        all.swap(washes);
        for (const Wash &w : all)
            for (uint32_t l = 0; l < w.layers; l++) {
                MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
                if (w.flags) {
                    pass.depthAttachment.texture = w.texture;
                    pass.depthAttachment.level = w.mip;
                    pass.depthAttachment.slice = w.layer + l;
                    pass.depthAttachment.loadAction = MTLLoadActionLoad;
                    pass.depthAttachment.storeAction = MTLStoreActionStore;
                    if (has_stencil(w.texture.pixelFormat)) {
                        pass.stencilAttachment.texture = w.texture;
                        pass.stencilAttachment.level = w.mip;
                        pass.stencilAttachment.slice = w.layer + l;
                        pass.stencilAttachment.loadAction = MTLLoadActionLoad;
                        pass.stencilAttachment.storeAction = MTLStoreActionStore;
                    }
                    wash_depth(pass, w);
                } else {
                    pass.colorAttachments[0].texture = w.texture;
                    pass.colorAttachments[0].level = w.mip;
                    if (w.texture.textureType == MTLTextureType3D) pass.colorAttachments[0].depthPlane = w.layer + l;
                    else pass.colorAttachments[0].slice = w.layer + l;
                    pass.colorAttachments[0].storeAction = MTLStoreActionStore;
                    wash_color(pass, 0, w);
                }
                one_shot([commands renderCommandEncoderWithDescriptor:pass], nil);
            }
    }

    // 两块缓冲之间，24 位深度的 32 位小数换成 24 位整数（out）或者反过来。place 是两边从第几个数起、一行几个数
    bool change_deep24(bool out, id<MTLBuffer> from, NSUInteger from_at, id<MTLBuffer> to, NSUInteger to_at, const uint32_t place[4], NSUInteger width, NSUInteger height)
    {
        id<MTLComputePipelineState> change = deep24_pipeline(out);
        if (!change) return false;
        id<MTLComputeCommandEncoder> e = computer();
        [e setComputePipelineState:change];
        [e setBuffer:from offset:from_at atIndex:0];
        [e setBuffer:to offset:to_at atIndex:1];
        [e setBytes:place length:16 atIndex:2];
        before_dispatch(true); // 程序不知道有这一步，不会为它放屏障
        [e dispatchThreads:MTLSizeMake(width, height, 1) threadsPerThreadgroup:MTLSizeMake(change.threadExecutionWidth, 8, 1)];
        after_dispatch(true, true);
        return true;
    }
    // 只拷深度或模板那一面，另一面不碰（探针 planar_copy）：Metal 的纹理互拷是两面一起，所以经过一块缓冲
    bool copy_face(id<MTLTexture> from, uint32_t from_layer, uint32_t from_mip, MTLOrigin at, MTLSize size, uint32_t from_plane, id<MTLTexture> to, uint32_t to_layer, uint32_t to_mip,
                   MTLOrigin to_at, MTLSize to_size, uint32_t to_plane)
    {
        const NSUInteger bytes = from_plane == KGPU_PLANE_STENCIL || to_plane == KGPU_PLANE_STENCIL ? 1 : 4, pitch = size.width * bytes * from.sampleCount;
        id<MTLBuffer> between = [device() newBufferWithLength:pitch * size.height options:MTLResourceStorageModePrivate];
        if (!between) return false;
        const bool out = from_plane == KGPU_PLANE_DEPTH24, in = to_plane == KGPU_PLANE_DEPTH24; // 只有一边是（两边都是 24 位深度的，位照搬就对）
        if (out) from_plane = KGPU_PLANE_DEPTH;
        if (in) to_plane = KGPU_PLANE_DEPTH;
        [blitter() copyFromTexture:from sourceSlice:from_layer sourceLevel:from_mip sourceOrigin:at sourceSize:size toBuffer:between destinationOffset:0 destinationBytesPerRow:pitch
               destinationBytesPerImage:0 options:one_face(from, from_plane)];
        if (out || in) {
            id<MTLBuffer> changed = [device() newBufferWithLength:pitch * size.height options:MTLResourceStorageModePrivate];
            const uint32_t place[4] = { 0, (uint32_t)pitch / 4, 0, (uint32_t)pitch / 4 };
            if (!changed || !change_deep24(out, between, 0, changed, 0, place, pitch / 4, size.height)) return false;
            between = changed;
        }
        [blitter() copyFromBuffer:between sourceOffset:0 sourceBytesPerRow:pitch sourceBytesPerImage:0 sourceSize:to_size toTexture:to destinationSlice:to_layer destinationLevel:to_mip
                destinationOrigin:to_at options:one_face(to, to_plane)];
        return true;
    }
    // 24 位深度和缓冲互拷（KGPU_PLANE_DEPTH24）：纹理那边只能照 32 位小数进出，经过一块中转、一次计算换成 24 位整数
    bool copy_deep24(const struct kgpu_op_copy_texture_to_buffer *copy, id<MTLTexture> texture, MTLSize size, bool to_buffer)
    {
        const NSUInteger pitch = size.width * 4;
        id<MTLBuffer> between = [device() newBufferWithLength:pitch * size.height options:MTLResourceStorageModePrivate], outside = borrow(copy->buffer);
        if (!between || !outside || copy->buffer_offset % 4 || copy->row_pitch % 4) return false;
        const MTLOrigin at = MTLOriginMake(copy->x, copy->y, 0);
        const uint32_t there = (uint32_t)(copy->buffer_offset % 256 / 4), row = copy->row_pitch / 4, wide = (uint32_t)size.width;
        const uint32_t place[4] = { to_buffer ? 0 : there, to_buffer ? wide : row, to_buffer ? there : 0, to_buffer ? row : wide };
        if (to_buffer)
            [blitter() copyFromTexture:texture sourceSlice:copy->layer sourceLevel:copy->mip sourceOrigin:at sourceSize:size toBuffer:between destinationOffset:0
                    destinationBytesPerRow:pitch destinationBytesPerImage:0 options:one_face(texture, KGPU_PLANE_DEPTH)];
        const NSUInteger start = copy->buffer_offset / 256 * 256;
        if (!change_deep24(to_buffer, to_buffer ? between : outside, to_buffer ? 0 : start, to_buffer ? outside : between, to_buffer ? start : 0, place, size.width, size.height)) return false;
        if (!to_buffer)
            [blitter() copyFromBuffer:between sourceOffset:0 sourceBytesPerRow:pitch sourceBytesPerImage:0 sourceSize:size toTexture:texture destinationSlice:copy->layer
                     destinationLevel:copy->mip destinationOrigin:at options:one_face(texture, KGPU_PLANE_DEPTH)];
        return true;
    }

    // 读每个采样点、写到另一张的一块里（见 gather_pipeline）。只写那一面，另一面原样留着
    bool gather(id<MTLTexture> from, uint32_t from_layer, uint32_t from_plane, id<MTLTexture> to, uint32_t to_mip, uint32_t to_layer, uint32_t to_plane, uint32_t mode, MTLRegion part, NSUInteger to_x,
                NSUInteger to_y)
    {
        id<MTLRenderPipelineState> pipeline = gather_pipeline(from.pixelFormat, from_plane, to.pixelFormat, to_plane, mode, from.sampleCount);
        if (!pipeline) return no("读采样点的管线建不成");
        const bool face = from_plane == KGPU_PLANE_STENCIL && has_stencil(from.pixelFormat);
        id<MTLTexture> seen = from;
        if (face || from.textureType != MTLTextureType2DMultisample)
            seen = [from newTextureViewWithPixelFormat:face ? MTLPixelFormatX32_Stencil8 : from.pixelFormat textureType:MTLTextureType2DMultisample levels:NSMakeRange(0, 1) slices:NSMakeRange(from_layer, 1)];
        if (!seen) return no("读采样点：源的视图建不出来");
        end_render();
        end_blit();
        end_compute();
        rinse();
        MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
        auto keep = [&](MTLRenderPassAttachmentDescriptor *a) {
            a.texture = to;
            a.level = to_mip;
            a.slice = to_layer;
            a.loadAction = MTLLoadActionLoad;
            a.storeAction = MTLStoreActionStore;
        };
        if (to_plane == KGPU_PLANE_ALL) keep(pass.colorAttachments[0]);
        else keep(pass.depthAttachment);
        if (to_plane != KGPU_PLANE_ALL && has_stencil(to.pixelFormat)) keep(pass.stencilAttachment);
        const struct { int32_t x, y; } shift = { (int32_t)part.origin.x - (int32_t)to_x, (int32_t)part.origin.y - (int32_t)to_y };
        id<MTLRenderCommandEncoder> e = [commands renderCommandEncoderWithDescriptor:pass];
        one_shot(e, ^{
            [e setRenderPipelineState:pipeline];
            if (to_plane != KGPU_PLANE_ALL) [e setDepthStencilState:flat_depth(to_plane == KGPU_PLANE_DEPTH, to_plane == KGPU_PLANE_STENCIL)];
            [e setFragmentTexture:seen atIndex:0];
            [e setFragmentBytes:&shift length:sizeof shift atIndex:0];
            [e setScissorRect:{ to_x, to_y, part.size.width, part.size.height }];
            [e drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
        });
        return true;
    }

    // 解析多重采样。颜色取平均、整张深度取最小最大，Metal 会在渲染过程结束时顺便做：开一趟什么都不画的，把源原样留着、解析出去。
    // 别的（模板那一面、深度取平均、颜色取最小最大、深度只要一块）自己读采样点。目标当不了渲染目标的，先做到中转再拷
    bool resolve(const struct kgpu_op_resolve *one)
    {
        id<MTLTexture> from = borrow(one->from), to = borrow(one->to);
        if (!from || !to || from.sampleCount < 2) return no("解析：源不是多重采样的");
        if (to.sampleCount > 1) return no("解析：目标也是多重采样的");
        const uint32_t from_plane = !is_deep(from.pixelFormat) ? KGPU_PLANE_ALL : one->from_plane == KGPU_PLANE_STENCIL ? KGPU_PLANE_STENCIL : KGPU_PLANE_DEPTH;
        const uint32_t to_plane = !is_deep(to.pixelFormat) ? KGPU_PLANE_ALL : one->to_plane == KGPU_PLANE_STENCIL ? KGPU_PLANE_STENCIL : KGPU_PLANE_DEPTH;
        const int kind = from_plane == KGPU_PLANE_STENCIL ? 1 : from_plane == KGPU_PLANE_DEPTH ? 0 : number_kind(from.pixelFormat);
        if (one->mode == 3 && kind) return no("解析：整数的不能取平均");
        if (kind != (to_plane == KGPU_PLANE_STENCIL ? 1 : to_plane == KGPU_PLANE_DEPTH ? 0 : number_kind(to.pixelFormat))) return no("解析：两边一边是整数、一边是小数");
        const MTLSize there = MTLSizeMake(MAX(to.width >> one->to_mip, (NSUInteger)1), MAX(to.height >> one->to_mip, (NSUInteger)1), 1);
        const NSUInteger x = one->from_x, y = one->from_y, width = one->width ? one->width : from.width, height = one->height ? one->height : from.height;
        if (x >= from.width || y >= from.height || one->to_x >= there.width || one->to_y >= there.height) return true;
        const MTLRegion part = MTLRegionMake2D(x, y, MIN(MIN(width, from.width - x), there.width - one->to_x), MIN(MIN(height, from.height - y), there.height - one->to_y));
        const bool whole = there.width == from.width && there.height == from.height && part.size.width == from.width && part.size.height == from.height;
        const bool target = to.usage & MTLTextureUsageRenderTarget;
        const bool native = from.pixelFormat == to.pixelFormat && (from_plane == KGPU_PLANE_ALL ? one->mode == 3 && averages(from.pixelFormat)
                                                                                                : from_plane == KGPU_PLANE_DEPTH && to_plane == KGPU_PLANE_DEPTH && one->mode != 3 && whole);
        if (!native && target) return gather(from, one->from_layer, from_plane, to, one->to_mip, one->to_layer, to_plane, one->mode, part, one->to_x, one->to_y);
        const bool straight = whole && target;
        id<MTLTexture> into = to;
        if (!straight) {
            MTLTextureDescriptor *desc = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:to.pixelFormat width:from.width height:from.height mipmapped:NO];
            desc.storageMode = MTLStorageModePrivate;
            desc.usage = MTLTextureUsageRenderTarget;
            into = [device() newTextureWithDescriptor:desc];
            if (!into) return no("解析：中转建不出来");
        }
        if (native) {
            end_render();
            end_blit();
            end_compute();
            rinse();
            MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
            MTLRenderPassAttachmentDescriptor *a = from_plane ? (MTLRenderPassAttachmentDescriptor *)pass.depthAttachment : pass.colorAttachments[0];
            a.texture = from;
            a.slice = one->from_layer;
            a.loadAction = MTLLoadActionLoad;
            a.storeAction = MTLStoreActionStoreAndMultisampleResolve;
            a.resolveTexture = into;
            a.resolveLevel = straight ? one->to_mip : 0;
            a.resolveSlice = straight ? one->to_layer : 0;
            if (from_plane) pass.depthAttachment.depthResolveFilter = one->mode == 1 ? MTLMultisampleDepthResolveFilterMin : MTLMultisampleDepthResolveFilterMax;
            if (from_plane && has_stencil(from.pixelFormat)) { // 深度带模板的两样得一起挂；模板原样留着
                pass.stencilAttachment.texture = from;
                pass.stencilAttachment.slice = one->from_layer;
                pass.stencilAttachment.loadAction = MTLLoadActionLoad;
                pass.stencilAttachment.storeAction = MTLStoreActionStore;
            }
            one_shot([commands renderCommandEncoderWithDescriptor:pass], nil);
        } else if (!gather(from, one->from_layer, from_plane, into, 0, 0, to_plane, one->mode, MTLRegionMake2D(0, 0, from.width, from.height), 0, 0)) return false;
        if (straight) return true;
        if (!has_stencil(to.pixelFormat))
            [blitter() copyFromTexture:into sourceSlice:0 sourceLevel:0 sourceOrigin:part.origin sourceSize:part.size toTexture:to destinationSlice:one->to_layer destinationLevel:one->to_mip
                     destinationOrigin:MTLOriginMake(one->to_x, one->to_y, 0)];
        else if (!copy_face(into, 0, 0, part.origin, part.size, to_plane, to, one->to_layer, one->to_mip, MTLOriginMake(one->to_x, one->to_y, 0), part.size, to_plane))
            return no("解析：中间那一块开不出来");
        return true;
    }

    void end_render()
    {
        Cost cost(render ? "收渲染编码器" : nullptr);
        pass_chain(render);
        if (render) {
            [render endEncoding];
            timed_cut("R");
        }
        render = nil;
        drew_writes = parted = false;
        bare = 0;
    }
    // 两个并排的计算编码器挨着，后一个照前一个算出来的间接参数算：Metal 不等前一个（量到的，v5-70：着色器没用到组号、组内号、组数时
    // 必错，用到了就等；排队的编码器、隔着渲染或拷贝的、分在两个命令缓冲里的都等）。所以自己带一道栅栏，前一个做完后一个才开始。
    // 单独一串一个等一个的小活里推一次栅栏要 15 微秒，游戏里只在非放不可的地方放却一点没省（v5-72 第 64 局来回切：18.42、18.45 毫秒），照旧每次都放
    id<MTLFence> steps;
    void end_compute()
    {
        Cost cost(computer_encoder ? "收计算编码器" : nullptr);
        pass_chain(computer_encoder);
        if (computer_encoder) {
            if (order && !chain) { // chain 已经让每个编码器都等前一个
                if (!steps) steps = [device() newFence];
                [computer_encoder updateFence:steps];
            }
            [computer_encoder endEncoding];
            timed_cut("C");
        }
        computer_encoder = nil;
    }
    id<MTLComputeCommandEncoder> computer()
    {
        end_render();
        end_blit();
        if (!computer_encoder) {
            Cost cost("开计算编码器");
            rinse();
            order = compute_order();
            forget_compute();
            copied = false;
            computer_encoder = order ? [commands computeCommandEncoderWithDispatchType:MTLDispatchTypeConcurrent] : [commands computeCommandEncoder];
            loose = want_order = fresh_arguments = last_direct = false;
            last_pipeline = nil;
            wait_chain(computer_encoder);
            if (steps) [computer_encoder waitForFence:steps];
        }
        return computer_encoder;
    }
    // 并排的编码器里先后全归我们管（Metal 只排编码器之间的）
    int order = 0;                          // 这个编码器开的时候 compute_order() 答的
    bool loose = false;                     // 上一道屏障以后放过计算
    bool want_order = false;                // 下一次计算要等前面的都做完（程序放了屏障，或者前面是我们自己加的小计算）
    bool fresh_arguments = false;           // 这个编码器里算出来的东西要当间接参数读
    bool last_direct = false;               // 上一次是直接算
    KeainiePipeline *last_pipeline = nil;   // 上一次直接算用的管线
    // 间接画、间接算带着根常量：显卡上给每条拼一份，编的时候逐条换着绑（Root::spread）。count 是空的就照 most 条
    bool spread_constants(Root &root, const struct kgpu_op_indirect *ind, const struct kgpu_indirect_extra *extra, id<MTLBuffer> source, uint32_t most);
    // 每次往计算编码器里放活之前调；always：程序放没放屏障都等。两种范围都要：类型缓冲在 Metal 里是纹理，写的却是缓冲的内存
    void before_dispatch(bool always)
    {
        if (order && loose && (want_order || always || order == 9)) {
            [computer_encoder memoryBarrierWithScope:MTLBarrierScopeBuffers | MTLBarrierScopeTextures];
            loose = false;
        }
        want_order = false;
    }
    void after_dispatch(bool always, bool direct)
    {
        loose = true;
        last_direct = direct;
        if (!direct) last_pipeline = nil;
        if (always) want_order = true, forget_compute(); // 我们自己加的计算直接往编码器上绑：记着的不算数了
    }

    // 着色器要的一个资源，现在是哪个：从哪来早对好了（locate），这里照根参数现在的值去拿
    struct Found {
        enum { NOTHING, BYTES, BUFFER, TEXTURE, SAMPLER } kind = NOTHING;
        const uint32_t *bytes = nullptr;
        size_t length = 0;
        // 这三个不数引用：绑一回加加减减四五趟，比绑本身还贵（v5-78 量的，编命令的线程一半时间花在这）。谁替它活着：
        // 按地址找到的有 near 拿着，静态采样器有根签名拿着，替身一直在；从描述符里取的程序随时可能放掉，另拿一份在 held 里
        __unsafe_unretained id<MTLBuffer> buffer = nil;
        uint64_t offset = 0;
        __unsafe_unretained id<MTLTexture> texture = nil;
        __unsafe_unretained id<MTLSamplerState> sampler = nil;
        id held;
        uint32_t first = 0; // 类型缓冲：从视图的第几个元素起
        uint32_t size = 0;  // 缓冲视图几个字节（根描述符没有大小，答缓冲余下的）；类型缓冲是几个元素；计数器：有是 1
        uint32_t lod[3] = {}; // 采样器的细节层偏移、下限、上限（float 的位）
        uint32_t start = 0;   // 资源数组从描述符堆里第几格起
        bool unorm = false;   // 纹理的视图是定点的深度
        const char *missing = "根签名里没有它"; // kind 是 NOTHING 时为什么
    };
    // 按地址找缓冲，先看最近用过的几段：程序挨着用的多半在同一个堆里，不用每次都去抢全局的锁
    struct {
        uint64_t first = 0, bytes = 0;
        id<MTLBuffer> buffer;
    } near[4];
    unsigned near_next = 0;
    // 找到的由 near 拿着：再找四段别的之前都在
    bool find_near(uint64_t address, __unsafe_unretained id<MTLBuffer> &buffer, uint64_t &offset)
    {
        if (!address) return false;
        for (const auto &one : near)
            if (address - one.first < one.bytes) {
                offset = address - one.first;
                buffer = one.buffer;
                return true;
            }
        uint64_t first = 0, bytes = 0;
        id<MTLBuffer> found = find_range(address, first, bytes);
        if (!found) return false;
        auto &one = near[near_next++ % 4];
        one.first = first, one.bytes = bytes, one.buffer = found;
        offset = address - first;
        buffer = one.buffer;
        return true;
    }
    id<MTLBuffer> find_buffer(uint64_t address, uint64_t &offset)
    {
        __unsafe_unretained id<MTLBuffer> buffer = nil;
        find_near(address, buffer, offset);
        return buffer;
    }
    void fetch(const Root &root, const kdxil::Resource &r, const Source &at, Found &f)
    {
        switch (at.from) {
        case Source::NOWHERE:
            if (!root.signature) f.missing = "没设根签名";
            return;
        case Source::CONSTANTS:
            if (root.spread_for >> (at.parameter & 63) & 1) {
                f.kind = Found::BUFFER, f.buffer = root.spread;
                f.offset = root.spread_offset + root.spread_span * (uint64_t)__builtin_popcountll(root.spread_for & ((1ull << (at.parameter & 63)) - 1));
                f.size = 256;
                return;
            }
            f.kind = Found::BYTES;
            f.bytes = root.constants[at.parameter].data();
            f.length = root.constants[at.parameter].size() * 4;
            return;
        case Source::VIEW:
            if (!r.counter) find_near(root.values[at.parameter], f.buffer, f.offset); // 根描述符带不了计数器
            f.kind = f.buffer ? Found::BUFFER : Found::NOTHING;
            f.missing = root.values[at.parameter] ? "根描述符的地址不在哪个缓冲里" : "根描述符没设";
            if (f.buffer && !r.facts.empty()) f.size = (uint32_t)MIN(f.buffer.length - MIN(f.offset, (uint64_t)f.buffer.length), (uint64_t)UINT32_MAX);
            return;
        case Source::STATIC:
            f.kind = Found::SAMPLER;
            f.sampler = at.sampler, memcpy(f.lod, at.lod, sizeof f.lod);
            return;
        case Source::TABLE: break;
        }
        if (!root.values[at.parameter]) {
            f.missing = "描述符表没设";
            return;
        }
        const struct kgpu_descriptor *d = (const struct kgpu_descriptor *)(uintptr_t)root.values[at.parameter] + at.cell;
        switch (d->kind) {
        case KGPU_DESCRIPTOR_TEXTURE:
        case KGPU_DESCRIPTOR_RW_TEXTURE: f.texture = f.held = from_descriptor(d->object, Alive::TEXTURE);
            if (f.texture && d->shift != shape_declared(r.shape)) f.texture = f.held = reshaped(f.texture, shape_declared(r.shape));
            f.kind = f.texture ? Found::TEXTURE : Found::NOTHING;
            f.unorm = d->format == 46 || d->format == 56; // R24_UNORM_X8、R16_UNORM
            f.missing = "描述符指的纹理已经放掉了，或者和着色器声明的形状对不上";
            break;
        case KGPU_DESCRIPTOR_BUFFER:
        case KGPU_DESCRIPTOR_RW_BUFFER:
            if (r.shape == 10) { // 类型缓冲：格式在描述符里
                void *views = nullptr;
                const id<MTLBuffer> under = from_descriptor(d->object, Alive::BUFFER, &views);
                f.texture = f.held = typed_view(under, d->format, d->offset, d->size, d->kind == KGPU_DESCRIPTOR_RW_BUFFER, f.first, f.size, views);
                f.kind = f.texture ? Found::TEXTURE : Found::NOTHING;
                f.missing = "类型缓冲的视图建不出，或者缓冲已经放掉了";
                break;
            }
            f.buffer = f.held = from_descriptor(d->object, Alive::BUFFER), f.offset = d->offset, f.size = d->size;
            f.kind = f.buffer ? Found::BUFFER : Found::NOTHING;
            f.missing = r.counter ? "带计数器的缓冲，视图没给计数器" : "描述符指的缓冲已经放掉了";
            if (r.counter) f.kind = Found::NOTHING;
            break;
        case KGPU_DESCRIPTOR_COUNTED_BUFFER:
            if (r.counter) find_near(d->offset, f.buffer, f.offset), f.size = 1;
            else if ((f.buffer = f.held = from_descriptor(d->object, Alive::BUFFER))) f.offset = d->gpu - f.buffer.gpuAddress, f.size = d->size;
            f.kind = f.buffer ? Found::BUFFER : Found::NOTHING;
            f.missing = "描述符指的缓冲或者计数器已经放掉了";
            break;
        case KGPU_DESCRIPTOR_CONSTANTS:
            find_near(d->offset, f.buffer, f.offset);
            f.kind = f.buffer ? Found::BUFFER : Found::NOTHING;
            f.missing = "常量缓冲视图的地址不在哪个缓冲里";
            break;
        case KGPU_DESCRIPTOR_SAMPLER:
            f.sampler = f.held = from_descriptor(d->object, Alive::SAMPLER), f.lod[0] = d->size, memcpy(&f.lod[1], &d->offset, 8);
            f.kind = f.sampler ? Found::SAMPLER : Found::NOTHING;
            f.missing = "描述符指的采样器已经放掉了";
            break;
        case KGPU_DESCRIPTOR_NONE: f.missing = "表里这一格没写过描述符"; break;
        default: f.missing = "表里这一格的描述符种类不对"; break;
        }
        // 声明的是缓冲、格子里放着纹理这类：不去读就合法（探针 share_buffer、share_texture）。位置是照声明的种类排的，照格子里的种类绑会顶掉别的资源
        const auto wants = r.cls == kdxil::CLASS_SAMPLER ? Found::SAMPLER : r.buffer ? Found::BUFFER : Found::TEXTURE;
        if (f.kind != Found::NOTHING && f.kind != wants) f.kind = Found::NOTHING, f.missing = "表里这一格的描述符和着色器声明的不是一种";
        return;
    }
    // 着色器声明了、程序没给的资源（根描述符设成 0、表里那一格没写过、表没设……）：D3D12 只要这一回不去碰就照样画、照样算
    // （探针 unset 那几行，真 Windows 答的；影之刃零每一帧都有）。拿全 0 的替身顶上：碰了也只读到 0。以前整个画、算都不做
    static bool stand_in(const kdxil::Resource &r, Found &f)
    {
        f.size = 0, f.unorm = false, memset(f.lod, 0, sizeof f.lod); // 格子里放的是别种东西时，前面填过
        if (r.cls == kdxil::CLASS_SAMPLER) {
            static id<MTLSamplerState> plain = [] {
                MTLSamplerDescriptor *desc = [MTLSamplerDescriptor new];
                desc.supportArgumentBuffers = YES; // 第 16 个以后的采样器要拿 gpuResourceID
                return [device() newSamplerStateWithDescriptor:desc];
            }();
            f.kind = Found::SAMPLER, f.sampler = plain;
            return plain != nil;
        }
        if (r.buffer) {
            f.kind = Found::BUFFER, f.buffer = f.held = r.cls == kdxil::CLASS_UAV ? scrap_buffer() : blank_buffer(), f.offset = 0, f.size = 0;
            return true;
        }
        // 分量类型（DXIL 的 ComponentType）：有符号整数、无符号整数，别的都按浮点
        uint32_t dxgi = (r.element == 2 || r.element == 4 || r.element == 6) ? 43 /* R32_SINT */
                        : (r.element == 1 || r.element == 3 || r.element == 5 || r.element == 7) ? 42 /* R32_UINT */ : 41 /* R32_FLOAT */;
        bool write = r.cls == kdxil::CLASS_UAV;
        if (r.shape == 10) {
            f.texture = f.held = typed_view(blank_buffer(), dxgi, 0, 0, write, f.first, f.size);
        } else {
            static const uint32_t shapes[] = { KGPU_SHAPE_2D, KGPU_SHAPE_1D, KGPU_SHAPE_2D, KGPU_SHAPE_2D_MS, KGPU_SHAPE_3D, KGPU_SHAPE_CUBE,
                                               KGPU_SHAPE_1D_ARRAY, KGPU_SHAPE_2D_ARRAY, KGPU_SHAPE_2D_MS_ARRAY, KGPU_SHAPE_CUBE_ARRAY };
            f.texture = f.held = blank_texture(r.shape < 10 ? shapes[r.shape] : KGPU_SHAPE_2D, dxgi, write);
        }
        f.kind = f.texture ? Found::TEXTURE : Found::NOTHING;
        return f.texture != nil;
    }
    // 着色器要知道、绑定上又没有的那几个数（kdxil::FactKind）
    static void tell(std::vector<uint32_t> &facts, const kdxil::Resource &r, const Found &f)
    {
        for (const kdxil::Fact &one : r.facts) {
            if (facts.size() <= one.place) facts.resize(one.place + 1);
            uint32_t &to = facts[one.place];
            switch (one.kind) {
            case kdxil::FACT_FIRST: to = f.first; break;
            case kdxil::FACT_COUNT: to = f.size; break;
            case kdxil::FACT_BYTES: to = f.size; break;
            case kdxil::FACT_BIAS: to = f.lod[0]; break;
            case kdxil::FACT_LOD_MIN: to = f.lod[1]; break;
            case kdxil::FACT_LOD_MAX: to = f.lod[2]; break;
            case kdxil::FACT_START: to = f.start; break;
            case kdxil::FACT_UNORM: to = f.unorm; break;
            }
        }
    }
    // 常量缓冲按 16 字节一行读：根常量不满一行的补 0
    static void padded(const Found &f, std::vector<uint32_t> &out)
    {
        out.assign(f.bytes, f.bytes + f.length / 4);
        out.resize(MAX((out.size() + 3) / 4 * 4, (size_t)4), 0);
    }
    // 直接绑不下的（第 16 个起的采样器、第 9 张起的可读写纹理）：参数缓冲里按 Resource::more 一个接一个放 gpuResourceID（Metal 3，macOS 13 起）。
    // 纹理靠常驻集合常驻（resident），和从描述符堆里取的一样
    static bool more_resource(std::vector<uint64_t> &more, const kdxil::Resource &r, const Found &f)
    {
        if (r.more < 0) return false;
        if (@available(macOS 13.0, *)) {
            size_t at = (size_t)r.more;
            more.resize(MAX(more.size(), at + 1));
            if (f.kind == Found::SAMPLER) more[at] = f.sampler.gpuResourceID._impl;
            else if (f.kind == Found::TEXTURE) more[at] = f.texture.gpuResourceID._impl;
            else return false;
            return true;
        }
        return false;
    }
    // 编码器的一个阶段上现在绑着什么。绑上的一直在，换了管线也在，到编码器结束为止：一样的就不再绑。凭什么：每绑一次都要经 Rosetta
    // 进 Metal 一趟，影之刃零一帧两千多条画、两百多条算，大半绑的和上一条一样（v5-70 量的）
    enum Stage { VERTEX, FRAGMENT, COMPUTE };
    struct Bound {
        struct { const void *object; uint64_t offset; } buffers[31];
        const void *textures[128], *samplers[16];
        uint8_t words[31];      // 这一槽上是直接给的字节：几个 32 位数（0 是没有），内容在 bytes 里
        uint32_t bytes[31][64]; // 只有 words 不是 0 的那几槽有意义
        std::vector<uint32_t> facts, sent_facts;
        std::vector<uint64_t> more, sent_more;
        void clear()
        {
            memset(buffers, 0, sizeof buffers);
            memset(textures, 0, sizeof textures);
            memset(samplers, 0, sizeof samplers);
            memset(words, 0, sizeof words);
            facts.clear(), sent_facts.clear(), more.clear(), sent_more.clear();
        }
    } bound[3];
    std::shared_ptr<const Plan> plans[2]; // 图形、计算：现在的管线和根签名对好的来处；空的是还没对
    bool afresh[2] = { true, true };      // 图形、计算：下一次从头绑一遍（新的编码器、换了管线或根签名、换了描述符堆、上一次没绑成）
    const void *bound_compute = nullptr;  // 计算编码器上现在设着的管线
    void forget_compute()
    {
        bound[COMPUTE].clear();
        afresh[1] = true;
        bound_compute = nullptr;
    }
    // 往一个缓冲的位置上放新东西之前：别家记在这个位置上的都不算数了，原主下次用到时重新给。位置会撞，因为缓冲排得特别多的着色器
    // 会占到别的管线放顶点缓冲的、放零头的、放参数缓冲的那几槽（探针 share_vertex；影之刃零有 97 个这样的顶点着色器）
    void claim(Stage stage, unsigned slot)
    {
        if (slot >= 31) return;
        Bound &b = bound[stage];
        b.buffers[slot].object = nullptr, b.words[slot] = 0;
        if (slot == kdxil::FACTS_SLOT) b.sent_facts.clear();
        if (slot == kdxil::MORE_SAMPLERS_SLOT) b.sent_more.clear();
        if (stage == VERTEX) attributes[slot] = {};
    }
    void set_buffer(Stage stage, __unsafe_unretained id<MTLBuffer> buffer, uint64_t offset, unsigned slot)
    {
        if (slot < 31) {
            Bound &b = bound[stage];
            const void *object = (__bridge const void *)buffer;
            const bool same = b.buffers[slot].object == object;
            if (same && b.buffers[slot].offset == offset) return;
            if (!same) claim(stage, slot);
            b.buffers[slot].object = object, b.buffers[slot].offset = offset;
            if (same) { // 只挪偏移的便宜些
                switch (stage) {
                case VERTEX: [render setVertexBufferOffset:offset atIndex:slot]; break;
                case FRAGMENT: [render setFragmentBufferOffset:offset atIndex:slot]; break;
                case COMPUTE: [computer_encoder setBufferOffset:offset atIndex:slot]; break;
                }
                return;
            }
        }
        switch (stage) {
        case VERTEX: [render setVertexBuffer:buffer offset:offset atIndex:slot]; break;
        case FRAGMENT: [render setFragmentBuffer:buffer offset:offset atIndex:slot]; break;
        case COMPUTE: [computer_encoder setBuffer:buffer offset:offset atIndex:slot]; break;
        }
    }
    void send_bytes(Stage stage, const void *data, size_t length, unsigned slot)
    {
        switch (stage) {
        case VERTEX: [render setVertexBytes:data length:length atIndex:slot]; break;
        case FRAGMENT: [render setFragmentBytes:data length:length atIndex:slot]; break;
        case COMPUTE: [computer_encoder setBytes:data length:length atIndex:slot]; break;
        }
    }
    void set_words(Stage stage, const uint32_t *data, size_t count, unsigned slot)
    {
        if (slot < 31 && count <= 64) {
            Bound &b = bound[stage];
            if (b.words[slot] == count && !memcmp(b.bytes[slot], data, count * 4)) return;
            claim(stage, slot);
            memcpy(b.bytes[slot], data, count * 4);
            b.words[slot] = (uint8_t)count;
        }
        send_bytes(stage, data, count * 4, slot);
    }
    // Metal 自己给编码器排先后时，纹理上的原子操作不算写：后面的拷贝、画、一个接一个的计算都不等它，前面的拷贝它也不等（量到的，v5-88：
    // 32 位、64 位、类型缓冲都一样，探针 atomics_wait）。明说一声要写就等了。64 纳秒一声，绑着没换的不用再说
    void will_write(Stage stage, __unsafe_unretained id<MTLTexture> texture)
    {
        if (chain || !texture) return; // 有这道栅栏的，每个编码器本来就等前一个
        if (stage == COMPUTE) [computer_encoder useResource:texture usage:MTLResourceUsageRead | MTLResourceUsageWrite];
        else [render useResource:texture usage:MTLResourceUsageRead | MTLResourceUsageWrite stages:EVERY_RENDER_STAGE];
    }
    void set_texture(Stage stage, __unsafe_unretained id<MTLTexture> texture, unsigned slot, bool writes = false)
    {
        if (slot < 128) {
            const void *object = (__bridge const void *)texture;
            if (bound[stage].textures[slot] == object) return;
            bound[stage].textures[slot] = object;
        }
        if (writes) will_write(stage, texture);
        switch (stage) {
        case VERTEX: [render setVertexTexture:texture atIndex:slot]; break;
        case FRAGMENT: [render setFragmentTexture:texture atIndex:slot]; break;
        case COMPUTE: [computer_encoder setTexture:texture atIndex:slot]; break;
        }
    }
    void set_sampler(Stage stage, __unsafe_unretained id<MTLSamplerState> sampler, unsigned slot)
    {
        if (slot < 16) {
            const void *object = (__bridge const void *)sampler;
            if (bound[stage].samplers[slot] == object) return;
            bound[stage].samplers[slot] = object;
        }
        switch (stage) {
        case VERTEX: [render setVertexSamplerState:sampler atIndex:slot]; break;
        case FRAGMENT: [render setFragmentSamplerState:sampler atIndex:slot]; break;
        case COMPUTE: [computer_encoder setSamplerState:sampler atIndex:slot]; break;
        }
    }
    // 画、算之前把一个阶段要的资源绑上。all 是从头绑一遍，不然只看改过的根参数。找不到来处、替身也建不出答 false
    bool bind(Stage stage, const Root &root, const std::vector<kdxil::Resource> &resources, const std::vector<Source> &sources,
              const std::vector<kdxil::HeapView> *views, bool all)
    {
        static const char *const lost[] = { "顶点着色器的资源找不到、替身也建不出", "像素着色器的资源找不到、替身也建不出", "计算着色器的资源找不到、替身也建不出" };
        Bound &b = bound[stage];
        if (all) b.facts.clear(), b.more.clear();
        for (size_t i = 0; i < resources.size(); i++) {
            const kdxil::Resource &r = resources[i];
            const Source &at = sources[i];
            if (!all && (at.from == Source::NOWHERE || at.from == Source::STATIC || !(root.changed >> at.parameter & 1))) continue;
            if (r.picked) { // 一整排按下标挑：着色器自己从堆里读，只告诉它这一排从堆里第几格起。表没设的（不去读就合法）从第 0 格起
                if (at.from == Source::STATIC) return no("按下标挑静态采样器", &r);
                const uint64_t heap = (uint64_t)(uintptr_t)heaps[r.cls == kdxil::CLASS_SAMPLER].contents, table = at.from == Source::TABLE ? root.values[at.parameter] : 0;
                Found row;
                row.start = heap && table >= heap ? (uint32_t)((table - heap) / sizeof(struct kgpu_descriptor)) + at.cell : 0;
                tell(b.facts, r, row);
                continue;
            }
            Found f;
            fetch(root, r, at, f);
            if (f.kind == Found::NOTHING && !stand_in(r, f)) return no(lost[stage], &r, f.missing);
            tell(b.facts, r, f);
            if (r.more >= 0) {
                if (stage == VERTEX || !more_resource(b.more, r, f)) return no("第 16 个以后的采样器、第 9 张以后的可读写纹理放不进参数缓冲", &r);
                // 参数缓冲里的纹理 Metal 看不见，说一声才替它排先后（文档「useResource(_:usage:stages:)」）
                if (f.kind == Found::TEXTURE) {
                    if (stage == COMPUTE) [computer_encoder useResource:f.texture usage:MTLResourceUsageRead | MTLResourceUsageWrite];
                    else [render useResource:f.texture usage:MTLResourceUsageRead | MTLResourceUsageWrite stages:MTLRenderStageFragment];
                }
                continue;
            }
            switch (f.kind) {
            case Found::BYTES: {
                uint32_t row[64]; // 常量缓冲按 16 字节一行读：根常量不满一行的补 0
                const size_t count = MIN(f.length / 4, (size_t)64), rows = MAX((count + 3) / 4 * 4, (size_t)4);
                memset(row, 0, rows * 4);
                memcpy(row, f.bytes, count * 4);
                set_words(stage, row, rows, r.slot);
                break;
            }
            case Found::BUFFER: set_buffer(stage, f.buffer, f.offset, r.slot); break;
            case Found::TEXTURE: set_texture(stage, f.texture, r.slot, r.cls == kdxil::CLASS_UAV); break;
            case Found::SAMPLER: set_sampler(stage, f.sampler, r.slot); break;
            case Found::NOTHING: break;
            }
        }
        if (!b.facts.empty() && b.facts != b.sent_facts) {
            claim(stage, kdxil::FACTS_SLOT);
            send_bytes(stage, b.facts.data(), b.facts.size() * 4, kdxil::FACTS_SLOT);
            b.sent_facts = b.facts;
        }
        if (!b.more.empty() && b.more != b.sent_more) {
            claim(stage, kdxil::MORE_SAMPLERS_SLOT);
            send_bytes(stage, b.more.data(), b.more.size() * 8, kdxil::MORE_SAMPLERS_SLOT);
            b.sent_more = b.more;
        }
        if (views && all)
            for (const kdxil::HeapView &h : *views) {
                // 没设的堆：不去取就照样画、照样算（探针 usual_unset_array），和 stand_in 一样拿全 0 的顶上
                if (!heaps[h.samplers]) {
                    static std::atomic<bool> told;
                    if (!told.exchange(true)) fprintf(stderr, "keainie-d3d12: 着色器会从%s堆取，程序没设那个堆：当作取不到（每次运行只说一回）\n", h.samplers ? "采样器" : "描述符");
                }
                set_buffer(stage, heaps[h.samplers] ?: blank_buffer(), 0, h.slot);
            }
        return true;
    }
    bool bind_graphics()
    {
        Root &root = roots[0];
        if (!plans[0]) plans[0] = plan_for(pipeline, root.signature), afresh[0] = true;
        if (!afresh[0] && !root.changed) return true; // 从上一次画到现在什么都没换
        Cost cost(afresh[0] ? "从头绑画" : "接着绑画");
        const bool all = afresh[0];
        afresh[0] = true; // 中途没绑成，或者是网格那条路（它绑到网格阶段，不记）：下一次从头来
        if (pipeline->mesh) return bind_mesh() && bind(FRAGMENT, root, pipeline->fragment_resources, plans[0]->fragment, &pipeline->fragment_heaps, true);
        if (!bind(VERTEX, root, pipeline->vertex_resources, plans[0]->first, &pipeline->vertex_heaps, all) ||
            !bind(FRAGMENT, root, pipeline->fragment_resources, plans[0]->fragment, &pipeline->fragment_heaps, all))
            return false;
        afresh[0] = false;
        root.changed = 0;
        return true;
    }
    bool bind_compute()
    {
        Root &root = roots[1];
        if (!plans[1]) plans[1] = plan_for(compute_pipeline, root.signature), afresh[1] = true;
        if (!afresh[1] && !root.changed) return true;
        Cost cost(afresh[1] ? "从头绑计算" : "接着绑计算");
        const bool all = afresh[1];
        afresh[1] = true;
        if (!bind(COMPUTE, root, compute_pipeline->compute_resources, plans[1]->first, &compute_pipeline->compute_heaps, all)) return false;
        afresh[1] = false;
        root.changed = 0;
        return true;
    }
    void apply_compute() // 计算管线设到编码器上
    {
        Cost cost("换算的管线");
        if (swap_folder()) swap_shader(compute_pipeline);
        id<MTLComputePipelineState> state = compute_pipeline.compute;
        if (bound_compute == (__bridge const void *)state) return;
        bound_compute = (__bridge const void *)state;
        [computer_encoder setComputePipelineState:state];
    }
    void end_blit()
    {
        Cost cost(blit ? "收拷贝编码器" : nullptr);
        pass_chain(blit);
        if (blit) {
            [blit endEncoding];
            timed_cut("B");
        }
        blit = nil;
    }
    id<MTLBlitCommandEncoder> blitter()
    {
        end_render();
        end_compute();
        if (!blit) {
            Cost cost("开拷贝编码器");
            rinse();
            blit = [commands blitCommandEncoder];
            copied = true;
            wait_chain(blit);
        }
        return blit;
    }
    // 没设的视口、裁剪框，画到它们的什么也不画（探针 views_*_four、views_*_unset）：裁剪框给空的，视口给一个占位子的
    void apply_viewports()
    {
        if (!render) return;
        MTLViewport to[KGPU_MAX_VIEWPORTS];
        const uint32_t count = views_wanted();
        for (uint32_t i = 0; i < count; i++) {
            const struct kgpu_viewport &v = viewports[i];
            to[i] = i < viewport_count ? MTLViewport { v.x, v.y, v.width, v.height, v.min_depth, v.max_depth } : MTLViewport { 0, 0, 1, 1, 0, 1 };
        }
        if (count == 1) [render setViewport:to[0]];
        else [render setViewports:to count:count];
    }
    void apply_scissors()
    {
        if (!render) return;
        MTLScissorRect to[KGPU_MAX_VIEWPORTS] = {};
        const uint32_t count = views_set = views_wanted();
        for (uint32_t i = 0; i < count && i < viewport_count && i < scissor_count; i++) {
            const struct kgpu_scissor &s = scissors[i];
            const int32_t left = MAX(s.left, 0), top = MAX(s.top, 0), right = MIN(s.right, (int32_t)width), bottom = MIN(s.bottom, (int32_t)height);
            to[i].x = (NSUInteger)MIN(left, (int32_t)width);
            to[i].y = (NSUInteger)MIN(top, (int32_t)height);
            to[i].width = right > left ? (NSUInteger)(right - left) : 0;
            to[i].height = bottom > top ? (NSUInteger)(bottom - top) : 0;
        }
        if (count == 1) [render setScissorRect:to[0]];
        else [render setScissorRects:to count:count];
    }
    // 渲染编码器上现在设着的管线、光栅状态、顶点缓冲（和 bound 一样：一样的不重设）
    KeainiePipeline *applied = nil;
    struct {
        const void *state, *depth;
        MTLCullMode cull;
        MTLWinding front;
        MTLTriangleFillMode fill;
        MTLDepthClipMode clip;
        float bias, slope, clamp;
    } raster = {};
    struct { const void *buffer; uint64_t offset; uint32_t stride; } attributes[31] = {}; // 按 Metal 的缓冲位置记
    void forget_render()
    {
        bound[VERTEX].clear();
        bound[FRAGMENT].clear();
        afresh[0] = true;
        applied = nil;
        raster = {};
        memset(attributes, 0, sizeof attributes);
    }
    void apply_pipeline()
    {
        Cost cost(render ? "换画的管线" : nullptr);
        if (!pipeline) applied = nil; // 设了一条没建成的：这期间换的顶点缓冲绑不了，换回来时要从头绑
        if (!render || !pipeline) return;
        if (swap_folder()) swap_shader(pipeline);
        else if (applied == pipeline) return;
        applied = pipeline;
        if (views_set != views_wanted()) apply_viewports(), apply_scissors();
        if (pipeline->picks_layer) {
            claim(VERTEX, kdxil::LAYERS_SLOT);
            [render setVertexBytes:&pass_layers length:sizeof pass_layers atIndex:kdxil::LAYERS_SLOT];
        }
        id<MTLRenderPipelineState> state = pipeline.state;
        id<MTLDepthStencilState> depth = control_passes(pipeline->shader_keys[1]) && pipeline.depth_always ? pipeline.depth_always : pipeline.depth;
        const bool first = !raster.state;
        if (raster.state != (__bridge const void *)state) [render setRenderPipelineState:state];
        if (first || raster.cull != pipeline.cull) [render setCullMode:pipeline.cull];
        if (first || raster.front != pipeline.front) [render setFrontFacingWinding:pipeline.front];
        if (first || raster.fill != pipeline.fill) [render setTriangleFillMode:pipeline.fill];
        if (first || raster.clip != pipeline.clip) [render setDepthClipMode:pipeline.clip];
        if (first || raster.depth != (__bridge const void *)depth) [render setDepthStencilState:depth];
        if (first || raster.bias != pipeline.bias || raster.slope != pipeline.bias_slope || raster.clamp != pipeline.bias_clamp)
            [render setDepthBias:pipeline.bias slopeScale:pipeline.bias_slope clamp:pipeline.bias_clamp];
        raster = { (__bridge const void *)state, (__bridge const void *)depth, pipeline.cull, pipeline.front, pipeline.fill, pipeline.clip,
                   pipeline.bias, pipeline.bias_slope, pipeline.bias_clamp };
        for (uint32_t slot = 0; slot < KGPU_INPUT_SLOTS; slot++) apply_vertex(slot);
    }
    // 顶点缓冲绑到当前管线给这个槽排的位置上；换管线时全部重绑
    void apply_vertex(uint32_t slot)
    {
        if (!render || !pipeline || pipeline->mesh || pipeline->vertex_index[slot] == 0xff) return;
        // 真 Windows（探针 vbedge_*）：槽没设、地址不在哪个缓冲里、视图装不下一个顶点要读的那几项，读出来都是 0。
        // Metal 按顶点描述读缓冲不管界：这几种绑一块全 0 的小缓冲、步长 0，每个顶点都读它开头那几个字节。
        // 还没管的：步长不是 0、视图装得下前几个顶点、后面的顶点读过界（要按顶点号比界，得把读顶点挪进着色器里，像网格那条路）
        const Vertex &v = vertices[slot];
        bool zero = !v.buffer || v.size < pipeline->vertex_need[slot];
        id<MTLBuffer> buffer = zero ? zero_vertices() : v.buffer;
        const uint64_t offset = zero ? 0 : v.offset;
        const uint32_t stride = zero ? 0 : v.stride, index = pipeline->vertex_index[slot];
        auto &now = attributes[index];
        if (now.buffer == (__bridge const void *)buffer && now.offset == offset && now.stride == stride) return;
        claim(VERTEX, index);
        now.buffer = (__bridge const void *)buffer, now.offset = offset, now.stride = stride;
        [render setVertexBuffer:buffer offset:offset attributeStride:stride atIndex:index];
    }
    // 画之前要有渲染编码器：按记下的渲染目标开一个（内容保留着画上去）
    bool renderer()
    {
        if (render) return true;
        end_blit();
        end_compute();
        Cost cost("开渲染编码器");
        MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
        NSUInteger pass_length = 0;
        bool flat = false, even = true;
        bool any = targets.depth;
        for (uint32_t i = 0; i < targets.count && i < KGPU_MAX_TARGETS; i++) any |= targets.textures[i] != 0;
        if (!any) {
            // 没有渲染目标，或者绑的全是空视图（像素着色器只往可读写资源里写、只数遮挡）：D3D12 照样光栅化，大小看视口（探针 unset_no_target、bare_null）。
            // Metal 开一个不带附件的渲染过程，宽高和多重采样数要自己给
            if (!viewport_count || !pipeline) return no("画：没有渲染目标，也没设视口");
            float right, bottom;
            view_edges(right, bottom);
            width = (uint32_t)ceilf(right), height = (uint32_t)ceilf(bottom);
            pass.renderTargetWidth = width;
            pass.renderTargetHeight = height;
            pass.defaultRasterSampleCount = bare = pipeline->samples;
        }
        for (uint32_t i = 0; i < targets.count && i < KGPU_MAX_TARGETS; i++) {
            if (!targets.textures[i]) continue;
            id<MTLTexture> texture = borrow(targets.textures[i]);
            pass.colorAttachments[i].texture = texture;
            pass.colorAttachments[i].level = targets.mips[i];
            // 三维纹理的视图从第几片起，别的从第几层起
            if (texture.textureType == MTLTextureType3D) pass.colorAttachments[i].depthPlane = targets.layers[i];
            else pass.colorAttachments[i].slice = targets.layers[i];
            NSUInteger layers = view_layers(texture, targets.mips[i], targets.layers[i], targets.layer_counts[i]);
            if (!layers) flat = true;
            else pass_length = pass_length ? MIN(pass_length, layers) : layers;
            pass.colorAttachments[i].loadAction = MTLLoadActionLoad;
            pass.colorAttachments[i].storeAction = MTLStoreActionStore;
            const uint32_t w = (uint32_t)MAX(texture.width >> targets.mips[i], (NSUInteger)1), h = (uint32_t)MAX(texture.height >> targets.mips[i], (NSUInteger)1);
            if (!width) width = w, height = h;
            even = even && width == w && height == h;
        }
        if (targets.depth) {
            id<MTLTexture> texture = borrow(targets.depth);
            pass.depthAttachment.texture = texture;
            pass.depthAttachment.level = targets.depth_mip;
            pass.depthAttachment.slice = targets.depth_layer;
            NSUInteger layers = view_layers(texture, targets.depth_mip, targets.depth_layer, targets.depth_layer_count);
            if (!layers) flat = true;
            else pass_length = pass_length ? MIN(pass_length, layers) : layers;
            pass.depthAttachment.loadAction = MTLLoadActionLoad;
            pass.depthAttachment.storeAction = MTLStoreActionStore;
            if (has_stencil(texture.pixelFormat)) {
                pass.stencilAttachment.texture = texture;
                pass.stencilAttachment.level = targets.depth_mip;
                pass.stencilAttachment.slice = targets.depth_layer;
                pass.stencilAttachment.loadAction = MTLLoadActionLoad;
                pass.stencilAttachment.storeAction = MTLStoreActionStore;
            }
            const uint32_t w = (uint32_t)MAX(texture.width >> targets.depth_mip, (NSUInteger)1), h = (uint32_t)MAX(texture.height >> targets.depth_mip, (NSUInteger)1);
            if (!width) width = w, height = h;
            even = even && width == w && height == h;
        }
        // 视图看几层：几何着色器按层号画。Metal 要在渲染过程上说一共几层（多个附件取最少的），而且每个附件都得是能分层的；
        // 有一个不能分层就整个不分层，都画到头一层。pass_layers 交给网格着色器：层号过了它当 0
        pass_layers = flat || !pass_length ? 1 : (uint32_t)pass_length;
        if (!flat && pass_length) pass.renderTargetArrayLength = pass_length;
        if (visibility) {
            pass.visibilityResultBuffer = visibility;
            // 一个查询跨好几个渲染过程时接着数。这个开关 macOS 26 才有：更老的系统上跨过程的查询只数到最后一段（还没补）。
            // CI 用的 SDK（Xcode 16.4）还没有它，按名字调；MTLVisibilityResultTypeAccumulate 是 1（SDK 头文件 MTLRenderPass.h）
            if (counts_across()) ((void (*)(id, SEL, NSInteger))objc_msgSend)(pass, @selector(setVisibilityResultType:), 1);
        }
        // 记着的清屏里正好是这一趟画的地方：载入时清掉。几个附件大小不一样时，画的范围是最小的那个，清不全，就还是单独清
        const uint32_t cover = pass_layers;
        for (size_t k = 0; k < washes.size();) {
            const Wash &w = washes[k];
            bool in = false;
            const uint32_t wide = (uint32_t)MAX(w.texture.width >> w.mip, (NSUInteger)1), high = (uint32_t)MAX(w.texture.height >> w.mip, (NSUInteger)1);
            if (w.layers == cover && even) {
                for (uint32_t i = 0; !w.flags && !in && i < targets.count && i < KGPU_MAX_TARGETS; i++) {
                    if (!targets.textures[i] || pass.colorAttachments[i].loadAction == MTLLoadActionClear) continue;
                    if (!same_place(w, borrow(targets.textures[i]), targets.mips[i], targets.layers[i])) continue;
                    wash_color(pass, i, w);
                    in = true;
                }
                if (w.flags && targets.depth && same_place(w, borrow(targets.depth), targets.depth_mip, targets.depth_layer)) wash_depth(pass, w), in = true;
            }
            control_note(in ? "清并进" : "清单独", 0, 0, wide, high, w.layers, w.flags);
            if (in) washes.erase(washes.begin() + (ptrdiff_t)k);
            else k++;
        }
        rinse();
        forget_render();
        render = [commands renderCommandEncoderWithDescriptor:pass];
        copied = false;
        wait_chain(render);
        if (!render) return false;
        if (counting) [render setVisibilityResultMode:MTLVisibilityResultModeCounting offset:counting_offset];
        [render setStencilReferenceValue:stencil_ref];
        [render setBlendColorRed:blend_color[0] green:blend_color[1] blue:blend_color[2] alpha:blend_color[3]];
        apply_viewports(), apply_scissors();
        apply_pipeline();
        return true;
    }
};

// 带计数缓冲的间接执行：一条一个线程，把前 min(计数, 最多) 条参数照抄进挨着摆的临时缓冲，后面的清零（画 0 个、算 0 组，Metal 什么都不做）
static id<MTLComputePipelineState> clamp_pipeline()
{
    static id<MTLComputePipelineState> made;
    static std::once_flag once;
    std::call_once(once, [] {
        static const char *source = R"(#include <metal_stdlib>
using namespace metal;
kernel void keainie_clamp(device const uint *arguments [[buffer(0)]], device const uint *count [[buffer(1)]], device uint *out [[buffer(2)]],
                          constant uint4 &p [[buffer(3)]], uint i [[thread_position_in_grid]])
{
    // p.x 步长（4 字节一格）、p.y 一条参数几格、p.z 最多几条、p.w 是间接算。
    // 间接算有一维超过 65535（D3D 一次 Dispatch 的上限）就当 0 组，算错的组数不往 GPU 交。只管带条数的这条路：不带条数的直接读程序的缓冲，还没挡
    if (i >= p.z) return;
    bool keep = i < min(count[0], p.z);
    for (uint k = 0; keep && p.w && k < 3; k++) keep = arguments[i * p.x + k] <= 65535u;
    for (uint k = 0; k < p.y; k++) out[i * p.y + k] = keep ? arguments[i * p.x + k] : 0u;
}
)";
        NSError *failed = nil;
        id<MTLLibrary> library = [device() newLibraryWithSource:[NSString stringWithUTF8String:source] options:compile_options(31) error:&failed];
        id<MTLFunction> function = [library newFunctionWithName:@"keainie_clamp"];
        if (function) made = [device() newComputePipelineStateWithFunction:function error:&failed];
    });
    return made;
}

// 间接画带着根常量：给每一条拼一份完整的（原来设着的，再盖上参数里带的），一份 256 字节（根签名最多 64 个数）
struct SpreadPart { uint32_t from, to, count; }; // 参数里第几个数起、盖到第几个起、几个
struct SpreadPlan { uint32_t stride, most, parts, counted; uint32_t base[64]; SpreadPart part[64]; };
static id<MTLComputePipelineState> spread_pipeline()
{
    static id<MTLComputePipelineState> made;
    static std::once_flag once;
    std::call_once(once, [] {
        static const char *source = R"(#include <metal_stdlib>
using namespace metal;
struct Part { uint from, to, count; };
struct Plan { uint stride, most, parts, counted; uint base[64]; Part part[64]; };
kernel void keainie_spread(device const uint *arguments [[buffer(0)]], device const uint *count [[buffer(1)]], device uint *out [[buffer(2)]],
                           constant Plan &p [[buffer(3)]], uint i [[thread_position_in_grid]])
{
    if (i >= p.most || (p.counted && i >= count[0])) return;
    uint one[64];
    for (uint k = 0; k < 64; k++) one[k] = p.base[k];
    for (uint n = 0; n < p.parts; n++)
        for (uint k = 0; k < p.part[n].count && p.part[n].to + k < 64; k++) one[p.part[n].to + k] = arguments[i * p.stride + p.part[n].from + k];
    for (uint k = 0; k < 64; k++) out[i * 64 + k] = one[k];
}
)";
        NSError *failed = nil;
        id<MTLLibrary> library = [device() newLibraryWithSource:[NSString stringWithUTF8String:source] options:compile_options(31) error:&failed];
        id<MTLFunction> function = [library newFunctionWithName:@"keainie_spread"];
        if (function) made = [device() newComputePipelineStateWithFunction:function error:&failed];
    });
    return made;
}

bool Recorder::spread_constants(Root &root, const struct kgpu_op_indirect *ind, const struct kgpu_indirect_extra *extra, id<MTLBuffer> source, uint32_t most)
{
    id<MTLComputePipelineState> state = spread_pipeline();
    std::vector<SpreadPlan> plans; // 一个根参数一份
    uint64_t which = 0;
    uint32_t from = 0;
    for (uint32_t i = 0; i < ind->extra; from += extra[i++].count) { // 根参数是从小到大排的（建命令签名时查过）
        const struct kgpu_indirect_extra &one = extra[i];
        if (one.index >= MIN(root.constants.size(), (size_t)64) || (uint64_t)one.offset + one.count > MIN(root.constants[one.index].size(), (size_t)64)) return false;
        if (!(which >> one.index & 1)) {
            plans.push_back({ ind->stride / 4, most, 0, ind->count != 0, {}, {} });
            memcpy(plans.back().base, root.constants[one.index].data(), 4 * MIN(root.constants[one.index].size(), (size_t)64));
        }
        which |= 1ull << one.index;
        if (plans.back().parts == 64) return false;
        plans.back().part[plans.back().parts++] = { from, one.offset, one.count };
    }
    const uint64_t span = 256 * (uint64_t)most;
    id<MTLBuffer> made = [device() newBufferWithLength:span * plans.size() options:MTLResourceStorageModePrivate];
    if (!state || !made) return false;
    for (size_t i = 0; i < plans.size(); i++) {
        id<MTLComputeCommandEncoder> encoder = computer();
        [encoder setComputePipelineState:state];
        [encoder setBuffer:source offset:ind->arguments_offset atIndex:0];
        [encoder setBuffer:ind->count ? borrow(ind->count) : source offset:ind->count ? ind->count_offset : 0 atIndex:1];
        [encoder setBuffer:made offset:span * i atIndex:2];
        [encoder setBytes:&plans[i] length:sizeof plans[i] atIndex:3];
        before_dispatch(true); // 参数可能是前面的计算刚写的
        [encoder dispatchThreadgroups:MTLSizeMake((most + 63) / 64, 1, 1) threadsPerThreadgroup:MTLSizeMake(64, 1, 1)];
        after_dispatch(true, true);
    }
    fresh_arguments = true; // 后面的间接算换一个编码器再读
    root.spread = made, root.spread_for = which, root.spread_span = span;
    return true;
}

// ---- 清可读写视图（KGPU_OP_CLEAR_VIEW）----
// 格式里有哪几个分量、各几位、哪一种数：从 DXGI 的名字读出来（R16G16_UINT 这样；名字里先写的分量在低位）。读不出来的（无类型、块压缩、深度）答 false
struct FormatChannels {
    uint8_t count, which[4], bits[4]; // which：0 R、1 G、2 B、3 A、4 X（占位）
    enum { FLOAT, UNORM, SNORM, UINT, SINT } type;
    bool srgb;
};
static bool format_channels(uint32_t dxgi, FormatChannels &c)
{
    const char *name = nullptr;
    switch (dxgi) {
#define F(number, dxgi_name, bytes, block, metal, kind) \
    case number: name = #dxgi_name; break;
#include "../formats.h"
#undef F
    default: return false;
    }
    c = {};
    const char *p = name;
    while (*p && *p != '_') {
        int which = *p == 'R' ? 0 : *p == 'G' ? 1 : *p == 'B' ? 2 : *p == 'A' ? 3 : *p == 'X' ? 4 : -1;
        if (which < 0 || c.count == 4 || p[1] < '0' || p[1] > '9') return false;
        unsigned bits = 0;
        for (p++; *p >= '0' && *p <= '9'; p++) bits = bits * 10 + (unsigned)(*p - '0');
        if (!bits || bits > 32) return false;
        c.which[c.count] = (uint8_t)which, c.bits[c.count] = (uint8_t)bits, c.count++;
    }
    if (!c.count || *p != '_') return false;
    p++;
    if (!strcmp(p, "FLOAT")) c.type = FormatChannels::FLOAT;
    else if (!strcmp(p, "UNORM")) c.type = FormatChannels::UNORM;
    else if (!strcmp(p, "UNORM_SRGB")) c.type = FormatChannels::UNORM, c.srgb = true;
    else if (!strcmp(p, "SNORM")) c.type = FormatChannels::SNORM;
    else if (!strcmp(p, "UINT")) c.type = FormatChannels::UINT;
    else if (!strcmp(p, "SINT")) c.type = FormatChannels::SINT;
    else return false;
    return true;
}
// 32 位浮点 ↔ 位数少的浮点：exponent 5 位，mantissa 几位，带不带符号位（16 位的带，11、10 位的不带）。凑到最近、一样近取偶
static uint32_t small_float(float value, unsigned mantissa, bool has_sign)
{
    uint32_t raw;
    memcpy(&raw, &value, 4);
    uint32_t sign = has_sign ? (raw >> 31) << (5 + mantissa) : 0;
    if (!has_sign && (raw >> 31)) return (raw & 0x7fffffff) > 0x7f800000 ? (31u << mantissa) | 1 : 0; // 没有符号位的：负数是 0，不是数的还是不是数
    int exponent = (int)((raw >> 23) & 0xff) - 127;
    uint32_t fraction = raw & 0x7fffff;
    if (exponent == 128) return sign | (31u << mantissa) | (fraction ? 1u << (mantissa - 1) : 0); // 无穷、不是数
    if (exponent > 15) return sign | (31u << mantissa);                                              // 放不下：无穷
    if (exponent < -15 - (int)mantissa) return sign;                                                  // 太小：0
    uint64_t full = (uint64_t)fraction | 0x800000; // 1.fraction，24 位
    unsigned drop = 23 - mantissa;
    uint32_t biased = (uint32_t)(exponent + 15);
    if (exponent < -14) drop += (unsigned)(-14 - exponent), biased = 0; // 不规范的数
    uint64_t kept = full >> drop, rest = full & ((1ull << drop) - 1), half = 1ull << (drop - 1);
    if (rest > half || (rest == half && (kept & 1))) kept++;
    if (biased) kept -= 1ull << mantissa; // 去掉开头的 1；进位进到 2.0 时正好落到下一个 exponent
    return sign | (uint32_t)(((uint64_t)biased << mantissa) + kept);
}
static float from_small_float(uint32_t bits, unsigned mantissa, bool has_sign)
{
    uint32_t exponent = (bits >> mantissa) & 31, fraction = bits & ((1u << mantissa) - 1);
    float sign = has_sign && ((bits >> (5 + mantissa)) & 1) ? -1.0f : 1.0f;
    if (exponent == 31) return fraction ? NAN : sign * INFINITY;
    if (!exponent) return sign * ldexpf((float)fraction, -14 - (int)mantissa);
    return sign * ldexpf((float)(fraction | (1u << mantissa)), (int)exponent - 15 - (int)mantissa);
}
// 一个分量写进格式里是哪些位。整数的清法照位数取低位；浮点的清法照格式换（归一化的夹到范围里再凑整，文档「Data Conversion Rules」）
static uint32_t channel_bits(const FormatChannels &c, unsigned k, bool is_float, uint32_t raw)
{
    unsigned n = c.bits[k];
    uint32_t mask = n >= 32 ? ~0u : (1u << n) - 1;
    if (!is_float) return raw & mask;
    float f;
    memcpy(&f, &raw, 4);
    switch (c.type) {
    case FormatChannels::FLOAT: return n == 32 ? raw : n == 16 ? small_float(f, 10, true) : small_float(f, n - 5, false);
    case FormatChannels::UNORM:
        f = !(f > 0) ? 0 : f > 1 ? 1 : f;
        if (c.srgb && c.which[k] < 3) f = f <= 0.0031308f ? 12.92f * f : 1.055f * powf(f, 1 / 2.4f) - 0.055f;
        return (uint32_t)(f * (float)mask + 0.5f);
    case FormatChannels::SNORM: {
        f = f != f ? 0 : f < -1 ? -1 : f > 1 ? 1 : f;
        float scaled = f * (float)(mask >> 1);
        return (uint32_t)(int32_t)(scaled >= 0 ? scaled + 0.5f : scaled - 0.5f) & mask;
    }
    case FormatChannels::UINT: return !(f > 0) ? 0 : f >= (float)mask ? mask : (uint32_t)f;
    default: {
        float top = (float)(mask >> 1);
        return (uint32_t)(int32_t)(f != f ? 0 : f < -top - 1 ? -top - 1 : f > top ? top : f) & mask;
    }
    }
}
// 缓冲里一格填什么字节：答一格几字节（最多 16）。结构缓冲、无类型的只用头一个数
static uint32_t clear_pattern(uint32_t dxgi, bool is_float, const uint32_t values[4], uint8_t out[16])
{
    FormatChannels c;
    memset(out, 0, 16);
    if (!format_channels(dxgi, c)) {
        memcpy(out, &values[0], 4);
        return 4;
    }
    unsigned at = 0;
    for (unsigned k = 0; k < c.count; at += c.bits[k], k++) {
        uint32_t v = c.which[k] < 4 ? channel_bits(c, k, is_float, values[c.which[k]]) : 0;
        for (unsigned b = 0; b < c.bits[k]; b++)
            if ((v >> b) & 1) out[(at + b) / 8] |= (uint8_t)(1u << ((at + b) % 8));
    }
    return (at + 7) / 8;
}
// 纹理：交给一个小计算着色器写，格式怎么存由 Metal 换。给着色器的四个数：浮点类的格式给 float，整数的给整数（位照搬）。
// kind 答 0 浮点类、1 无符号整数、2 有符号整数；这种格式清不了答 false
static bool clear_texture_values(uint32_t dxgi, bool is_float, const uint32_t values[4], uint32_t out[4], int &kind)
{
    FormatChannels c;
    if (!format_channels(dxgi, c)) return false;
    kind = c.type == FormatChannels::UINT ? 1 : c.type == FormatChannels::SINT ? 2 : 0;
    for (unsigned i = 0; i < 4; i++) out[i] = 0;
    for (unsigned k = 0; k < c.count; k++) {
        if (c.which[k] > 3) continue;
        unsigned n = c.bits[k];
        uint32_t mask = n >= 32 ? ~0u : (1u << n) - 1, raw = values[c.which[k]], &to = out[c.which[k]];
        if (kind) { // 整数格式：浮点的清法先换成整数；有符号的把符号位铺开
            uint32_t v = channel_bits(c, k, is_float, raw);
            to = kind == 2 && n < 32 && ((v >> (n - 1)) & 1) ? v | ~mask : v;
            continue;
        }
        float f;
        if (is_float) {
            to = raw;
            continue;
        }
        // 整数的清法用在浮点类的格式上：这些位照搬进去，所以先算出这些位是哪个数，着色器写的时候 Metal 再换回这些位
        uint32_t v = raw & mask;
        switch (c.type) {
        case FormatChannels::FLOAT: f = n == 32 ? 0 : n == 16 ? from_small_float(v, 10, true) : from_small_float(v, n - 5, false); break;
        case FormatChannels::UNORM:
            f = (float)v / (float)mask;
            if (c.srgb && c.which[k] < 3) f = f <= 0.04045f ? f / 12.92f : powf((f + 0.055f) / 1.055f, 2.4f);
            break;
        default: {
            int32_t whole = (int32_t)(n < 32 && ((v >> (n - 1)) & 1) ? v | ~mask : v);
            f = MAX((float)whole / (float)(mask >> 1), -1.0f);
            break;
        }
        }
        if (c.type == FormatChannels::FLOAT && n == 32) to = v;
        else memcpy(&to, &f, 4);
    }
    return true;
}
static id<MTLComputePipelineState> clear_pipeline(MTLTextureType type, int kind)
{
    static std::mutex lock;
    static id<MTLComputePipelineState> made[3][3];
    static bool tried[3][3];
    static const struct {
        MTLTextureType type;
        const char *texture, *where;
    } shapes[3] = { { MTLTextureType2D, "texture2d", "at.xy" },
                    { MTLTextureType2DArray, "texture2d_array", "at.xy, at.z" },
                    { MTLTextureType3D, "texture3d", "at" } };
    int shape = -1;
    for (int i = 0; i < 3; i++)
        if (shapes[i].type == type) shape = i;
    if (shape < 0 || kind < 0 || kind > 2) return nil;
    std::lock_guard<std::mutex> hold(lock);
    if (tried[shape][kind]) return made[shape][kind];
    tried[shape][kind] = true;
    static const char *types[3] = { "float", "uint", "int" }, *casts[3] = { "as_type<float4>(p.value)", "p.value", "as_type<int4>(p.value)" };
    // p.value 四个数的位、p.origin 从哪里起、p.size 清多大一块（数组的层、三维的片在 z）
    NSString *source = [NSString stringWithFormat:@"#include <metal_stdlib>\nusing namespace metal;\n"
                                                   "struct P { uint4 value; uint4 origin; uint4 size; };\n"
                                                   "kernel void keainie_clear(%s<%s, access::write> t [[texture(0)]], constant P &p [[buffer(0)]], uint3 id [[thread_position_in_grid]])\n"
                                                   "{\n    if (any(id >= p.size.xyz)) return;\n    uint3 at = id + p.origin.xyz;\n    t.write(%s, %s);\n}\n",
                                                  shapes[shape].texture, types[kind], casts[kind], shapes[shape].where];
    NSError *failed = nil;
    id<MTLLibrary> library = [device() newLibraryWithSource:source options:compile_options(31) error:&failed];
    id<MTLFunction> function = [library newFunctionWithName:@"keainie_clear"];
    if (function) made[shape][kind] = [device() newComputePipelineStateWithFunction:function error:&failed];
    if (!made[shape][kind]) fprintf(stderr, "keainie-d3d12: 清可读写纹理的着色器建不成：%s\n", failed.localizedDescription.UTF8String);
    return made[shape][kind];
}

// 33 到 64 是一块面 1 到 32 个控制点：只有曲面细分的管线画得了（draw_mesh）
static MTLPrimitiveType primitive(uint32_t topology, KeainiePipeline *pipeline, bool &known)
{
    known = true;
    switch (topology) {
    case 1: return MTLPrimitiveTypePoint;
    case 2: return MTLPrimitiveTypeLine;
    case 3: return MTLPrimitiveTypeLineStrip;
    case 4: return MTLPrimitiveTypeTriangle;
    case 5: return MTLPrimitiveTypeTriangleStrip;
    default: known = topology > 32 && topology <= 64 && (!pipeline || pipeline->object_threads); return MTLPrimitiveTypeTriangle;
    }
}

// ---- 窗口：交换链把画面交到 Wine 的窗口上 ----
// Wine 的 Mac 驱动（winemac.drv）里有这几个函数（看的是 Wine 源码里的接口：get_win_data 给出窗口的 Cocoa 视图，
// macdrv_view_create_metal_view 在视图上挂一个 Metal 视图，macdrv_view_get_metal_layer 拿它的层）。
// 有的版本把它们放进一张导出的表 macdrv_functions，有的单个导出，两种都找。都找不到就不在 Wine 的 Mac 驱动上，交换链只在屏幕外转
struct macdrv_win_data_head { // Wine 的 struct macdrv_win_data 开头四项
    void *hwnd, *cocoa_window, *cocoa_view, *client_cocoa_view;
};
struct macdrv_function_table { // CrossOver 的 macdrv_functions 开头几项
    void (*init_display_devices)(int);
    macdrv_win_data_head *(*get_win_data)(void *hwnd);
    void (*release_win_data)(macdrv_win_data_head *data);
    void *(*get_cocoa_window)(void *hwnd, int require_on_screen);
    void *(*create_metal_device)(void);
    void (*release_metal_device)(void *device);
    void *(*view_create_metal_view)(void *view, void *device);
    void *(*view_get_metal_layer)(void *metal_view);
    void (*view_release_metal_view)(void *metal_view);
};

@interface KeainieWindow : NSObject {
  @public
    CAMetalLayer *layer;
    void *metal_view;
    void (*release_view)(void *);
}
@end
@implementation KeainieWindow
- (void)dealloc
{
    if (metal_view && release_view) release_view(metal_view);
}
@end

static unsigned window_attach(void *raw)
{
    struct kgpu_window_attach *args = (struct kgpu_window_attach *)raw;
    args->window = 0;
    macdrv_win_data_head *(*get_win_data)(void *) = NULL;
    void (*release_win_data)(macdrv_win_data_head *) = NULL;
    void *(*create_view)(void *, void *) = NULL;
    void *(*get_layer)(void *) = NULL;
    void (*release_view)(void *) = NULL;
    if (const macdrv_function_table *table = (const macdrv_function_table *)dlsym(RTLD_DEFAULT, "macdrv_functions")) {
        get_win_data = table->get_win_data;
        release_win_data = table->release_win_data;
        create_view = table->view_create_metal_view;
        get_layer = table->view_get_metal_layer;
        release_view = table->view_release_metal_view;
    } else {
        get_win_data = (macdrv_win_data_head * (*)(void *)) dlsym(RTLD_DEFAULT, "get_win_data");
        release_win_data = (void (*)(macdrv_win_data_head *))dlsym(RTLD_DEFAULT, "release_win_data");
        create_view = (void *(*)(void *, void *))dlsym(RTLD_DEFAULT, "macdrv_view_create_metal_view");
        get_layer = (void *(*)(void *))dlsym(RTLD_DEFAULT, "macdrv_view_get_metal_layer");
        release_view = (void (*)(void *))dlsym(RTLD_DEFAULT, "macdrv_view_release_metal_view");
    }
    if (!get_win_data || !release_win_data || !create_view || !get_layer || !release_view) return STATUS_NOT_SUPPORTED;
    macdrv_win_data_head *data = get_win_data((void *)(uintptr_t)args->hwnd);
    if (!data) return STATUS_NOT_SUPPORTED;
    void *metal_view = data->client_cocoa_view ? create_view(data->client_cocoa_view, (__bridge void *)device()) : NULL;
    release_win_data(data);
    if (!metal_view) return STATUS_NOT_SUPPORTED;
    @autoreleasepool {
        KeainieWindow *window = [KeainieWindow new];
        window->metal_view = metal_view;
        window->release_view = release_view;
        window->layer = (__bridge CAMetalLayer *)get_layer(metal_view);
        if (!window->layer) return STATUS_NOT_SUPPORTED; // 放掉 window 时连 Metal 视图一起放
        window->layer.device = device();
        window->layer.pixelFormat = MTLPixelFormatBGRA8Unorm;
        window->layer.framebufferOnly = YES;
        window->layer.opaque = YES; // 交换链的透明度不透到桌面上
        args->window = give(window);
    }
    return STATUS_SUCCESS;
}

// 把后备缓冲画进窗口的 drawable：drawable 和后备缓冲一样大（层自己再缩放到窗口），一个像素对一个像素采样；
// 层只认 BGRA8 这几种格式，后备缓冲是 RGBA8、10 位、半浮点都行，在着色器里换
static id<MTLRenderPipelineState> present_pipeline(MTLPixelFormat format)
{
    static std::mutex lock;
    static std::map<NSUInteger, id<MTLRenderPipelineState>> made;
    std::lock_guard<std::mutex> hold(lock);
    auto at = made.find(format);
    if (at != made.end()) return at->second;
    static const char *source = R"(
#include <metal_stdlib>
using namespace metal;
struct Corner { float4 position [[position]]; };
vertex Corner keainie_present_vertex(uint id [[vertex_id]])
{
    float2 uv = float2((id << 1) & 2, id & 2);
    Corner c;
    c.position = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return c;
}
fragment float4 keainie_present_fragment(Corner in [[stage_in]], texture2d<float> source [[texture(0)]])
{
    return source.read(uint2(in.position.xy));
}
)";
    NSError *error = nil;
    id<MTLLibrary> library = [device() newLibraryWithSource:@(source) options:compile_options(31) error:&error];
    MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
    desc.vertexFunction = [library newFunctionWithName:@"keainie_present_vertex"];
    desc.fragmentFunction = [library newFunctionWithName:@"keainie_present_fragment"];
    desc.colorAttachments[0].pixelFormat = format;
    id<MTLRenderPipelineState> pipeline = desc.vertexFunction ? [device() newRenderPipelineStateWithDescriptor:desc error:&error] : nil;
    if (!pipeline) fprintf(stderr, "keainie-d3d12: 交到窗口的管线建不成：%s\n", error.localizedDescription.UTF8String);
    made[format] = pipeline;
    return pipeline;
}

// GPU 没做成的命令缓冲：个数、最近一次的原因
static std::atomic<uint32_t> failed_count{ 0 };
static std::mutex failed_lock;
static char failed_why[96];

// ---- GPU 卡住的保险 ----
// 交出去的命令缓冲有的永远做不完（程序的着色器转不出来、间接算的个数是个乱数）。Metal 没有办法撤回交出去的命令；
// 程序接着一帧帧往后排，GPU 一直占着，系统的窗口服务跟着卡死，整台机器要重启（v5-64 碰上两回）。
// Windows 上这种事由系统管：GPU 几秒没反应就重置它，程序拿到「设备挂起」（文档「Timeout Detection and Recovery」、DXGI_ERROR_DEVICE_HUNG）。
// 我们照这个办：排在最前面的命令缓冲 KEAINIE_D3D12_HANG_SECONDS 秒（默认 20，0 是不管）没做完，就不再往 GPU 交，
// 等着的都放行，Windows 那一半报设备挂起，让程序自己收场；再过 KEAINIE_D3D12_HANG_EXIT_SECONDS 秒（默认 10，0 是不管）
// 进程还在，就把自己停掉：进程没了系统才把它占着的 GPU 收回来（实测停掉进程以后 GPU 是好的）
static std::atomic<bool> gpu_hung{ false };
static std::atomic<uint64_t> progress_at{ 0 }; // 最前面那个命令缓冲从什么时候起排在最前面（纳秒）
static uint64_t now_ns()
{
    return (uint64_t)std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
}
static double seconds_from(const char *name, double usual)
{
    const char *text = getenv(name);
    if (!text || !*text) return usual;
    double value = atof(text);
    return value >= 0 ? value : usual;
}
static void hang_watch(double limit, double exit_after)
{
    const uint64_t limit_ns = (uint64_t)(limit * 1e9), step_us = (uint64_t)MAX(MIN(limit * 1e6 / 8, 500000.0), 1000.0);
    uint64_t last = now_ns();
    for (;;) {
        // 微软 Timeout Detection and Recovery：只看已经交给 GPU 的活。
        // ticket_sent 和 ticket_done 都在同一把锁里推进队头、通知。没轮到的不计时。
        {
            std::unique_lock<std::mutex> hold(done_lock);
            if (sent_to <= done && !gone.count(done + 1)) {
                done_changed.wait(hold, [] { return sent_to > done || gone.count(done + 1); });
                last = now_ns();
            }
        }
        usleep((useconds_t)step_us);
        uint64_t now = now_ns();
        // 自己隔了很久才醒（进程被停住、机器忙不过来）：这段时间不能算在 GPU 头上，重新起算
        if (now - last > step_us * 1000 * 4 + 1000000000ull) progress_at.store(now);
        last = now;
        uint64_t finished_to;
        bool on_gpu; // 最前面没做完的那个交出去了没有（还在编的不能算在 GPU 头上）
        {
            std::lock_guard<std::mutex> hold(done_lock);
            finished_to = done;
            on_gpu = sent_to > done || gone.count(done + 1);
        }
        // 先读「从什么时候起排在最前面」再读钟：反过来读的话，中间正好有一个做完，记下的时刻比手里的钟还新，一减成了天文数字
        // （v5-65 头一版就这样在游戏启动时误报了一次，第 11396 个命令缓冲「18446744073.7 秒没做完」）
        uint64_t since = progress_at.load();
        now = now_ns();
        if (!on_gpu || now <= since || now - since < limit_ns) continue;
        {
            std::lock_guard<std::mutex> hold(done_lock);
            if (done != finished_to) continue; // 读完以后又做完了一个：不算
        }
        gpu_hung.store(true);
        {
            std::lock_guard<std::mutex> hold(done_lock);
            done_changed.notify_all();
        }
        fprintf(stderr, "keainie-d3d12: GPU 卡住了：第 %llu 个命令缓冲 %.1f 秒没做完（一共交了 %llu 个）。不再往 GPU 交，报设备挂起\n", (unsigned long long)finished_to + 1,
                (double)(now - since) / 1e9, (unsigned long long)committed);
        if (FILE *log = submit_log()) {
            fprintf(log, "卡住 %llu\n", (unsigned long long)finished_to + 1);
            fflush(log);
        }
        break;
    }
    if (exit_after <= 0) return;
    usleep((useconds_t)(exit_after * 1e6));
    fprintf(stderr, "keainie-d3d12: GPU 卡住以后程序 %.0f 秒还没退：停掉这个进程，好让系统把 GPU 收回来\n", exit_after);
    fflush(stderr);
    kill(getpid(), SIGKILL);
}
static void hang_watch_start()
{
    static std::once_flag once;
    std::call_once(once, [] {
        double limit = seconds_from("KEAINIE_D3D12_HANG_SECONDS", 20), exit_after = seconds_from("KEAINIE_D3D12_HANG_EXIT_SECONDS", 10);
        if (limit > 0) std::thread(hang_watch, limit, exit_after).detach();
    });
}

// 一段命令串（一条列表，或者一次 Present）编成一个 Metal 命令缓冲
struct Encoding {
    struct kgpu_execute args = {}; // 编的时候往 error、errors、error_why 里记
    std::vector<uint8_t> copy;     // 换线程编的：Windows 那一半马上要用回它那块内存
    const uint8_t *at = nullptr, *end = nullptr;
    uint64_t ticket = 0; // 占的号；Present 编好了才占，先是 0
    id<MTLCommandBuffer> commands;
    bool alone = false;     // 诊断开着（一条一交、计时、列清单、换着色器）：等前面的都交了再编，中间还会另起命令缓冲
    bool from_heap = false; // 用到从描述符堆里直接取资源的管线
    std::vector<std::shared_ptr<LaterBuild>> waiting; // 要等哪些后台建的管线
    std::vector<uint8_t> clear_first;                 // 每次开始遮挡查询：那一格要不要先清（照列表的先后定，所以在占位置的时候就定好）
    size_t next_clear = 0;
    std::vector<uint32_t> stamps; // 每次采时间戳：采进第几格；NOWHERE 是不用采，和上一次合用一格。也在占位置的时候定好
    std::vector<Tick> places;     // 每次解析时间戳：那几号的数各在哪，一个接一个摆着
    size_t next_stamp = 0, next_place = 0;
    std::shared_ptr<std::atomic<uint64_t>> sent; // 这一条开头采的时间戳合用了前一条的：不早于这一条交给显卡的时候，交的时候填
    CFTimeInterval came = 0;
    Recorder *recorder = nullptr;                    // 一条列表分几段交的：几段用同一个，设好的状态接着用
    const struct kgpu_op *peek = nullptr; // 这一段末尾把哪一条要读的抄出来（条件、间接的参数），给下一段用
};
static void wait_sent(uint64_t ticket) // 等到这一号和以前的都交出去了
{
    std::unique_lock<std::mutex> hold(done_lock);
    done_changed.wait(hold, [&] { return sent_to >= ticket || gpu_hung.load(); });
}
static bool wait_done(uint64_t ticket) // 等到这一号和以前的都做完了；答假是显卡卡住了
{
    std::unique_lock<std::mutex> hold(done_lock);
    done_changed.wait(hold, [&] { return done >= ticket || gpu_hung.load(); });
    return done >= ticket;
}
static void ticket_done(uint64_t ticket) // 显卡做完了一号
{
    std::lock_guard<std::mutex> hold(done_lock);
    finished.insert(ticket);
    const uint64_t before = done;
    while (!finished.empty() && *finished.begin() == done + 1) {
        finished.erase(finished.begin());
        done++;
    }
    if (done != before) progress_at.store(now_ns());
    done_changed.notify_all();
}
static void ticket_sent(uint64_t ticket) // 一号正要交出去
{
    std::lock_guard<std::mutex> hold(done_lock);
    if (done + 1 == ticket) progress_at.store(now_ns()); // 前面的都做完了：这一个一交出去就排在最前面
    gone.insert(ticket);
    while (!gone.empty() && *gone.begin() == sent_to + 1) {
        gone.erase(gone.begin());
        sent_to++;
    }
    done_changed.notify_all();
}
// 着色器从描述符堆里直接取的资源，Metal 看不见、不替我们排先后（v5-70 审查员量的：前一条列表写、后一条经堆读，8 次 8 次读到旧的）。
// 所以用到这种管线的列表，等该排在它前面的（自己队列的上一条、等过的围栏）真做完才交；排在它后面的也等它做完。
// 在拿编的名额、占 Metal 队列的位置之前等：占着等会把别的队列堵住（量过：另一条队列停 9 到 28 毫秒）
static std::set<uint64_t> heap_tickets; // 用到这种管线、可能还没做完的列表的号；done_lock 管着
static void wait_after(uint64_t after, bool from_heap)
{
    if (!after) return;
    std::unique_lock<std::mutex> hold(done_lock);
    if (!from_heap) { // 自己不是：只等排在前面的里最后一条是的
        heap_tickets.erase(heap_tickets.begin(), heap_tickets.upper_bound(done));
        auto next = heap_tickets.upper_bound(after);
        if (next == heap_tickets.begin()) return;
        after = *std::prev(next);
    }
    done_changed.wait(hold, [&] { return done >= after || gpu_hung.load(); });
}
// 没做的命令（缺管线、资源找不到这些）：换了线程编的，下一次交的时候带回 Windows 那一半
static std::mutex skipped_lock;
static struct kgpu_execute skipped;
static void note_skipped(const struct kgpu_execute &one)
{
    if (!one.errors) return;
    std::lock_guard<std::mutex> hold(skipped_lock);
    skipped.errors += one.errors;
    skipped.error = one.error;
    memcpy(skipped.error_why, one.error_why, sizeof skipped.error_why);
}
static void take_skipped(struct kgpu_execute *args)
{
    std::lock_guard<std::mutex> hold(skipped_lock);
    if (!skipped.errors) return; // 一次交里取两回：头一回取到的不能给盖掉
    args->errors += skipped.errors;
    args->error = skipped.error;
    memcpy(args->error_why, skipped.error_why, sizeof args->error_why);
    skipped.errors = skipped.error = 0;
    skipped.error_why[0] = 0;
}

static void encode(Encoding &job)
{
    struct kgpu_execute *args = &job.args;
    @autoreleasepool {
        const CFTimeInterval came = job.came;
        Cost whole("开头");
        Recorder own;
        Recorder &r = job.recorder ? *job.recorder : own;
        if (job.recorder) r.next_part(job.commands);
        const uint8_t *at = job.at, *end = job.end;
        std::vector<uint8_t> plain; // 摊开了的一条间接画（spell_out）：先做它里头的，做完回到 back_at
        const uint8_t *back_at = nullptr, *back_end = nullptr;
        if (job.alone && job.ticket) wait_sent(job.ticket - 1);
        const bool splitting = job.alone && submit_split();
        r.timing = job.alone && control_timing > 0;
        control_note("列表", 0, 0, 0, 0, 0, 0);
        r.commands = job.commands;
        if (job.from_heap) r.chain = [device() newFence];
        // 几次计算之间没隔屏障，先后 D3D12 不管（文档「Using Resource Barriers」：不放 UAV 屏障就可以按任何次序、也可以叠着做）。显卡照交的次序一个一个开工，
        // 前一个的组全放出去了才放后一个的：最长的那次排在最后，前面的做完了它还要单独做很久。所以先看这一串到哪，重的先交
        std::vector<Recorder::Later> run;
        size_t replay = 0;
        const uint8_t *run_end = at;
        bool gathering = false;
        Recorder::Later after = {};
        const bool sorting = (tidy() & 4) && !splitting && !(r.timing && control_split);
        for (;;) {
            const struct kgpu_op *op;
            const bool again = !gathering && replay < run.size();
            if (again) {
                op = run[replay].op;
                r.adopt(run[replay++]);
            } else {
                if (!gathering && !run.empty()) {
                    r.adopt(after);
                    run.clear();
                    replay = 0;
                }
                if (at + sizeof(struct kgpu_op) > end) {
                    if (!back_at) break;
                    at = run_end = back_at, end = back_end, back_at = nullptr;
                    continue;
                }
                op = (const struct kgpu_op *)at;
                if (op->bytes < sizeof *op || at + op->bytes > end) {
                    r.fail(args, 1, "命令串的长度不对");
                    break;
                }
                if (r.skipping && predicated(op->op)) {
                    at += op->bytes;
                    continue;
                }
                if (sorting && at >= run_end && r.compute_pipeline && plain_dispatch(op)) gathering = r.line_up(at, end, run_end);
                if (gathering && plain_dispatch(op)) {
                    run.push_back({ op, r.compute_pipeline, r.roots[1] });
                    at += op->bytes;
                    if (at < run_end) continue;
                    gathering = false;
                    after = { nullptr, r.compute_pipeline, r.roots[1] };
                    r.moved += (unsigned)run.size();
                    std::stable_sort(run.begin(), run.end(), [](const Recorder::Later &a, const Recorder::Later &b) { return (a.pipeline ? a.pipeline->weight : 0) > (b.pipeline ? b.pipeline->weight : 0); });
                    continue;
                }
            }
            if (whole.before >= 0) cost_turn(op->op < 64 ? op->op : 0); // 编到一半才开账的这一条不记
            switch (op->op) {
            case KGPU_OP_CLEAR_COLOR: {
                const struct kgpu_op_clear_color *clear = (const struct kgpu_op_clear_color *)op;
                id<MTLTexture> texture = borrow(clear->texture);
                Recorder::Wash w = { texture, clear->mip, clear->layer, (uint32_t)MAX(view_layers(texture, clear->mip, clear->layer, clear->layers), (NSUInteger)1), 0, {}, 0, 0 };
                for (int i = 0; i < 4; i++) w.value[i] = clear->rgba[i];
                if (!r.wash_rects(w, (const int32_t *)(clear + 1), clear->rect_count)) r.fail(args, op->op);
                break;
            }
            case KGPU_OP_CLEAR_DEPTH: {
                const struct kgpu_op_clear_depth *clear = (const struct kgpu_op_clear_depth *)op;
                id<MTLTexture> texture = borrow(clear->texture);
                if (!(clear->flags & 3)) break;
                Recorder::Wash w = { texture, clear->mip, clear->layer, (uint32_t)MAX(view_layers(texture, clear->mip, clear->layer, clear->layers), (NSUInteger)1), clear->flags & 3, {}, clear->depth, clear->stencil };
                if (!r.wash_rects(w, (const int32_t *)(clear + 1), clear->rect_count)) r.fail(args, op->op);
                break;
            }
            case KGPU_OP_STENCIL_REF:
                r.stencil_ref = ((const struct kgpu_op_stencil_ref *)op)->value;
                if (r.render) [r.render setStencilReferenceValue:r.stencil_ref];
                break;
            case KGPU_OP_DESCRIPTOR_HEAPS: {
                const struct kgpu_op_descriptor_heaps *set = (const struct kgpu_op_descriptor_heaps *)op;
                r.heaps[0] = set->resources ? (id<MTLBuffer>)borrow(set->resources) : nil;
                r.heaps[1] = set->samplers ? (id<MTLBuffer>)borrow(set->samplers) : nil;
                r.afresh[0] = r.afresh[1] = true;
                break;
            }
            case KGPU_OP_BARRIER: {
                const struct kgpu_op_barrier *b = (const struct kgpu_op_barrier *)op;
                control_note(r.render ? "画里屏障" : "屏障", 0, 0, b->transitions, b->writes, b->aliases, b->arguments);
                // 刚清过的要拿去读了、换成叠着放的另一样了：记着没做的清屏先做掉。不然清屏并进后面那趟画，那一趟里拿只读深度视图测深度、
                // 又当贴图读同一张的，读到的是没清的（探针 wash_read_depth）；叠着放的几样轮着清，次序会乱（wash_alias）
                if (b->drawn || b->aliases) r.rinse();
                // 一趟画的中间：前面的画往可读写资源里写的，屏障后面的画要读得到。Metal 一图块一图块地把整趟的画做完，后面的画会先读到别的图块
                // 还没写的（探针 wash_write_read），苹果的显卡上编码器里的屏障也管不了像素着色器写的，只能分成两趟。
                // 没写过的不用断。画过的目标要拿去读、换成叠着放的另一样的，程序接着多半就换目标，断了也不多花什么
                if (r.render && !r.one_pass_count() && ((r.drew_writes && (b->writes || b->transitions)) || b->drawn || b->aliases)) r.end_render();
                r.parted = r.render && (b->writes || b->transitions || r.parted);
                if (r.computer_encoder) { // 没有开着的计算编码器就不用记：下一个编码器开头本来就等
                    r.want_order = true;
                    if (b->arguments) r.fresh_arguments = true;
                }
                break;
            }
            case KGPU_OP_BLEND_FACTOR:
                memcpy(r.blend_color, ((const struct kgpu_op_blend_factor *)op)->rgba, sizeof r.blend_color);
                if (r.render) [r.render setBlendColorRed:r.blend_color[0] green:r.blend_color[1] blue:r.blend_color[2] alpha:r.blend_color[3]];
                break;
            case KGPU_OP_COPY_TEXTURE_TO_BUFFER:
            case KGPU_OP_COPY_BUFFER_TO_TEXTURE: {
                const struct kgpu_op_copy_texture_to_buffer *copy = (const struct kgpu_op_copy_texture_to_buffer *)op;
                id<MTLTexture> texture = borrow(copy->texture);
                MTLSize size = clamp_size(texture, copy->mip, copy->x, copy->y, copy->z, copy->width, copy->height, copy->depth);
                if (!size.width || !size.height || !size.depth) break;
                // 一维、二维的整片字节数 Metal 要给 0 或者按行算的；三维才是真的一片
                NSUInteger image = texture.textureType == MTLTextureType3D ? (NSUInteger)copy->image_bytes : 0;
                if (copy->plane == KGPU_PLANE_DEPTH24) {
                    if (!r.copy_deep24(copy, texture, size, op->op == KGPU_OP_COPY_TEXTURE_TO_BUFFER)) r.fail(args, op->op, "24 位深度和缓冲互拷没做成");
                    break;
                }
                if (op->op == KGPU_OP_COPY_TEXTURE_TO_BUFFER)
                    [r.blitter() copyFromTexture:texture sourceSlice:copy->layer sourceLevel:copy->mip sourceOrigin:MTLOriginMake(copy->x, copy->y, copy->z)
                                      sourceSize:size toBuffer:borrow(copy->buffer) destinationOffset:copy->buffer_offset
                          destinationBytesPerRow:copy->row_pitch destinationBytesPerImage:image options:one_face(texture, copy->plane)];
                else
                    [r.blitter() copyFromBuffer:borrow(copy->buffer) sourceOffset:copy->buffer_offset sourceBytesPerRow:copy->row_pitch
                            sourceBytesPerImage:image sourceSize:size toTexture:texture destinationSlice:copy->layer destinationLevel:copy->mip
                              destinationOrigin:MTLOriginMake(copy->x, copy->y, copy->z) options:one_face(texture, copy->plane)];
                break;
            }
            case KGPU_OP_QUERY: {
                const struct kgpu_op_query *q = (const struct kgpu_op_query *)op;
                KeainieQueryHeap *heap = borrow(q->heap);
                if (!heap || q->index >= heap->count) {
                    r.fail(args, op->op, "查询：查询堆或序号不对");
                    break;
                }
                if (heap->type == KGPU_QUERY_TIMESTAMP) {
                    if (q->begin) break;
                    const uint32_t slot = job.stamps[job.next_stamp++];
                    if (slot == NOWHERE) break; // 上一次采完到现在没有活：同一个时刻，不用再开一个过程
                    r.end_render();
                    r.end_blit();
                    r.end_compute();
                    r.rinse();
                    // 采样挂在一个小的拷贝过程上，不挂在计算过程上（手册 v5-60）：这台机器的系统上，同一个命令缓冲里普通的计算过程后面
                    // 跟一个带采样缓冲的计算过程，整个命令缓冲就失败（kIOGPUCommandBufferCallbackErrorOutOfMemory，里面的活全丢），
                    // 进程死后系统还可能收不回它名下的服务；tools/gpu-health/repro-timestamp-pass 是只用公开接口的最小重现。
                    // 拷贝过程前后跟计算、拷贝、渲染过程哪种都不出这个毛病。空的过程采不到，所以往 tick_buffer 里填 16 个字节
                    MTLBlitPassDescriptor *pass = [MTLBlitPassDescriptor blitPassDescriptor];
                    pass.sampleBufferAttachments[0].sampleBuffer = tick_samples(slot);
                    // 紧跟在拷贝过程后面、只在尾巴上采的，一个都采不到，全是 0（v5-72 在 Mac 上直接量的，像是两个拷贝过程被并成了一个）；
                    // 开头也采一次就采得到。开头那次没用，进废格子
                    pass.sampleBufferAttachments[0].startOfEncoderSampleIndex = r.copied ? tick_block - 1 : MTLCounterDontSample;
                    pass.sampleBufferAttachments[0].endOfEncoderSampleIndex = slot % tick_block;
                    id<MTLBlitCommandEncoder> encoder = [r.commands blitCommandEncoderWithDescriptor:pass];
                    r.one_shot(encoder, ^{
                        [encoder fillBuffer:tick_buffer() range:NSMakeRange(0, 16) value:0];
                    });
                    break;
                }
                if (heap->type != KGPU_QUERY_OCCLUSION) break; // 管线统计还没做：解析出来是 0
                if (!q->begin) {
                    if (r.render && r.counting) [r.render setVisibilityResultMode:MTLVisibilityResultModeDisabled offset:0];
                    r.counting = false;
                    break;
                }
                if (job.next_clear < job.clear_first.size() && job.clear_first[job.next_clear++]) { // 上次开始过、没解析：单独清 0
                    r.end_render();
                    [r.blitter() fillBuffer:heap->values range:NSMakeRange(q->index * 8, 8) value:0];
                }
                if (r.visibility != heap->values) {
                    r.end_render();
                    r.visibility = heap->values;
                }
                r.counting = true;
                r.counting_offset = q->index * 8;
                if (r.render) [r.render setVisibilityResultMode:MTLVisibilityResultModeCounting offset:r.counting_offset];
                break;
            }
            case KGPU_OP_RESOLVE_QUERY: {
                const struct kgpu_op_resolve_query *q = (const struct kgpu_op_resolve_query *)op;
                KeainieQueryHeap *heap = borrow(q->heap);
                if (!heap || q->first + q->count > heap->count || q->offset % 8) {
                    r.fail(args, op->op, "解析查询：范围或偏移不对");
                    break;
                }
                if (!q->count) break;
                uint32_t each = heap->type == KGPU_QUERY_STATISTICS ? 11 : 1;
                auto copy = [&](uint32_t from, uint32_t count, uint64_t to_offset) {
                    const uint32_t p[4] = { from, count, q->binary, heap->type == KGPU_QUERY_OCCLUSION };
                    id<MTLComputeCommandEncoder> encoder = r.computer();
                    [encoder setComputePipelineState:resolve_pipeline()];
                    [encoder setBuffer:heap->values offset:0 atIndex:0];
                    [encoder setBuffer:borrow(q->buffer) offset:to_offset atIndex:1];
                    [encoder setBytes:p length:sizeof p atIndex:2];
                    r.before_dispatch(true); // 解析查询：程序不知道有这一步，不会为它放屏障
                    [encoder dispatchThreads:MTLSizeMake(count, 1, 1) threadsPerThreadgroup:MTLSizeMake(MIN(count, 64u), 1, 1)];
                    r.after_dispatch(true, true);
                };
                if (heap->type == KGPU_QUERY_TIMESTAMP) {
                    // 在 GPU 上解析（拷贝过程的 resolveCounters）有时读到上一回的数：同一个命令缓冲里怎么排次序都不行，放进下一个命令缓冲、
                    // 用 MTLEvent 等也不行，只有命令缓冲跑完以后在 CPU 上解析一直对（v5-38 在 Mac 上直接试过，300 次错 10～20 次）。
                    // 所以程序给的缓冲 CPU 能写（上传、回读堆，苹果芯片上是共用内存）的，跑完以后在 CPU 上解析、写进去；
                    // 围栏在 wait_idle 之后才推，到那时已经写好。同一张列表里解析完马上拿 GPU 拷走的，拷到的是旧数（还没补）
                    id<MTLBuffer> to = borrow(q->buffer);
                    const std::vector<Tick> from(job.places.begin() + job.next_place, job.places.begin() + job.next_place + q->count);
                    job.next_place += q->count;
                    if (to.storageMode == MTLStorageModeShared) {
                        r.late.push_back({ from, to, q->offset });
                        break;
                    }
                    // 程序给的缓冲 CPU 写不了：只好在 GPU 上解析。号和格子不是挨着的（几号合用一格、乱着重采），一段一段地解析、抄，一个数就要
                    // 两个过程；所以每块里用到的头尾之间一次解析出来，已经在手里的数跟在后面，照表抄一遍
                    struct Place { uint64_t at, floor; };
                    std::map<uint32_t, std::array<uint32_t, 3>> spans; // 第几块 → 用到的最小、最大的格，放在中转的第几个
                    uint32_t kept = 0;
                    for (const Tick &one : from) {
                        if (one.slot == NOWHERE) {
                            kept++;
                            continue;
                        }
                        const uint32_t at = one.slot % tick_block;
                        auto &span = spans.try_emplace(one.slot / tick_block, std::array<uint32_t, 3>{ at, at, 0 }).first->second;
                        span[0] = MIN(span[0], at), span[1] = MAX(span[1], at);
                    }
                    uint32_t total = 0;
                    for (auto &[block, span] : spans) span[2] = total, total += (span[1] - span[0] + 1 + 31) & ~31u; // 解析到的地方按 256 字节对齐
                    id<MTLBuffer> middle = [device() newBufferWithLength:(total + kept + 1) * 8ull options:MTLResourceStorageModeShared];
                    id<MTLBuffer> places = [device() newBufferWithLength:q->count * sizeof(Place) options:MTLResourceStorageModeShared];
                    if (!middle || !places || !tick_pipeline()) {
                        r.fail(args, op->op, "解析时间戳：建不出中转缓冲");
                        break;
                    }
                    for (uint32_t i = 0, next = total; i < q->count; i++) {
                        const Tick &one = from[i];
                        if (one.slot == NOWHERE) ((uint64_t *)middle.contents)[next] = one.kept;
                        const uint64_t at = one.slot == NOWHERE ? next++ : spans[one.slot / tick_block][2] + one.slot % tick_block - spans[one.slot / tick_block][0];
                        ((Place *)places.contents)[i] = { at, job.alone ? one.when(0) : 0 };
                    }
                    // 下限要到交出去的时候才知道，那时再填。单独做的（诊断）中途就把命令缓冲交了，等不到那时；好在它开头就等前面的都交了，这时已经知道
                    if (!job.alone) r.floors.push_back({ from, places, offsetof(Place, floor) });
                    [r.blitter() fillBuffer:tick_buffer() range:NSMakeRange(8, 4) value:0]; // 排在前面采的后面
                    for (auto &[block, span] : spans)
                        [r.blitter() resolveCounters:tick_samples(block * tick_block) inRange:NSMakeRange(span[0], span[1] - span[0] + 1) destinationBuffer:middle destinationOffset:span[2] * 8ull];
                    id<MTLComputeCommandEncoder> encoder = r.computer();
                    [encoder setComputePipelineState:tick_pipeline()];
                    [encoder setBuffer:middle offset:0 atIndex:0];
                    [encoder setBuffer:to offset:q->offset atIndex:1];
                    [encoder setBuffer:places offset:0 atIndex:2];
                    r.before_dispatch(true); // 程序不知道有这一步，不会为它放屏障
                    [encoder dispatchThreads:MTLSizeMake(q->count, 1, 1) threadsPerThreadgroup:MTLSizeMake(MIN(q->count, 64u), 1, 1)];
                    r.after_dispatch(true, true);
                    break;
                }
                copy(q->first * each, q->count * each, q->offset);
                break;
            }
            case KGPU_OP_PRESENT: {
                const struct kgpu_op_present *present = (const struct kgpu_op_present *)op;
                KeainieWindow *window = borrow(present->window);
                id<MTLTexture> from = borrow(present->texture);
                if (!window || !from) break;
                if (submit_log()) {
                    fprintf(submit_log(), "帧\n");
                    fflush(submit_log());
                    control_frame();
                }
                r.end_render();
                r.end_blit();
                r.end_compute();
                r.rinse();
                CGSize size = CGSizeMake(from.width, from.height);
                if (!CGSizeEqualToSize(window->layer.drawableSize, size)) window->layer.drawableSize = size;
                window->layer.displaySyncEnabled = present->sync != 0;
                const CFTimeInterval asked = submit_log() ? CACurrentMediaTime() : 0;
                id<CAMetalDrawable> drawable = [window->layer nextDrawable];
                if (FILE *log = submit_log()) { // 同一个钟：几时来要的、等了多久、真的亮在屏幕上是几时（0 是没亮过，被后面的顶掉了）
                    static std::atomic<unsigned> count;
                    const unsigned n = ++count;
                    fprintf(log, "交帧 %u 同步 %u %.3f %.3f\n", n, present->sync, asked * 1e3, (CACurrentMediaTime() - asked) * 1e3);
                    [drawable addPresentedHandler:^(id<MTLDrawable> shown) { fprintf(log, "上屏 %u %.3f\n", n, shown.presentedTime * 1e3); }];
                }
                id<MTLRenderPipelineState> pipeline = present_pipeline(window->layer.pixelFormat);
                if (!drawable || !pipeline) break;
                MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
                pass.colorAttachments[0].texture = drawable.texture;
                pass.colorAttachments[0].loadAction = MTLLoadActionDontCare;
                pass.colorAttachments[0].storeAction = MTLStoreActionStore;
                id<MTLRenderCommandEncoder> encoder = [r.commands renderCommandEncoderWithDescriptor:pass];
                r.one_shot(encoder, ^{
                    [encoder setRenderPipelineState:pipeline];
                    [encoder setFragmentTexture:from atIndex:0];
                    [encoder drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
                });
                [r.commands presentDrawable:drawable];
                break;
            }
            case KGPU_OP_COPY_TEXTURE: {
                const struct kgpu_op_copy_texture *copy = (const struct kgpu_op_copy_texture *)op;
                id<MTLTexture> from = borrow(copy->from), to = borrow(copy->to);
                MTLSize size = clamp_size(from, copy->from_mip, copy->from_x, copy->from_y, copy->from_z, copy->width, copy->height, copy->depth);
                if (!size.width || !size.height || !size.depth) break;
                control_note("拷纹理", from.pixelFormat, to.pixelFormat, (uint32_t)size.width, (uint32_t)size.height, copy->to_x, copy->to_y);
                const NSUInteger samples = from.sampleCount; // 多重采样的进缓冲，一个像素的几个采样点挨着放，行距要乘上（native.mm 逐个采样点对过）
                if (samples != to.sampleCount) {
                    r.fail(args, op->op, "拷纹理：两边采样数不一样");
                    break;
                }
                if ((has_stencil(from.pixelFormat) && copy->from_plane) || (has_stencil(to.pixelFormat) && copy->to_plane)) {
                    const MTLSize there = clamp_size(to, copy->to_mip, copy->to_x, copy->to_y, 0, (uint32_t)size.width, (uint32_t)size.height, 1);
                    if (!there.width || !there.height) break;
                    if (!r.copy_face(from, copy->from_layer, copy->from_mip, MTLOriginMake(copy->from_x, copy->from_y, 0), size, copy->from_plane, to, copy->to_layer, copy->to_mip,
                                     MTLOriginMake(copy->to_x, copy->to_y, 0), there, copy->to_plane))
                        r.fail(args, op->op, "拷深度或模板那一面：中间那一块开不出来");
                    break;
                }
                uint32_t from_bytes = 0, from_block = 0, to_bytes = 0, to_block = 0;
                if (from.pixelFormat != to.pixelFormat && texel_shape(from.pixelFormat, from_bytes, from_block) &&
                    texel_shape(to.pixelFormat, to_bytes, to_block) && from_bytes == to_bytes) {
                    // 格式不一样：位照搬，不压缩那边的一个像素当压缩那边的一个块（文档「Block Compression」的格式转换表，探针 recast 17 行）。
                    // Metal 的纹理互拷要两边格式一样，所以经过一块缓冲
                    NSUInteger across = (size.width + from_block - 1) / from_block, down = (size.height + from_block - 1) / from_block;
                    MTLSize there = clamp_size(to, copy->to_mip, copy->to_x, copy->to_y, copy->to_z, (uint32_t)(across * to_block),
                                               (uint32_t)(down * to_block), (uint32_t)size.depth);
                    if (!there.width || !there.height || !there.depth) break;
                    NSUInteger pitch = across * from_bytes * samples, image = pitch * down;
                    id<MTLBuffer> between = [device() newBufferWithLength:image * size.depth options:MTLResourceStorageModePrivate];
                    if (!between) {
                        r.fail(args, op->op, "换格式拷纹理：中间那一块开不出来");
                        break;
                    }
                    [r.blitter() copyFromTexture:from sourceSlice:copy->from_layer sourceLevel:copy->from_mip
                                    sourceOrigin:MTLOriginMake(copy->from_x, copy->from_y, copy->from_z) sourceSize:size toBuffer:between
                               destinationOffset:0 destinationBytesPerRow:pitch destinationBytesPerImage:from.textureType == MTLTextureType3D ? image : 0];
                    [r.blitter() copyFromBuffer:between sourceOffset:0 sourceBytesPerRow:pitch
                            sourceBytesPerImage:to.textureType == MTLTextureType3D ? image : 0 sourceSize:there toTexture:to
                               destinationSlice:copy->to_layer destinationLevel:copy->to_mip
                              destinationOrigin:MTLOriginMake(copy->to_x, copy->to_y, copy->to_z)];
                    break;
                }
                [r.blitter() copyFromTexture:from sourceSlice:copy->from_layer sourceLevel:copy->from_mip
                                sourceOrigin:MTLOriginMake(copy->from_x, copy->from_y, copy->from_z) sourceSize:size toTexture:to
                            destinationSlice:copy->to_layer destinationLevel:copy->to_mip destinationOrigin:MTLOriginMake(copy->to_x, copy->to_y, copy->to_z)];
                break;
            }
            case KGPU_OP_PREDICATION: {
                const struct kgpu_op_predication *p = (const struct kgpu_op_predication *)op;
                r.skipping = false;
                if (!p->buffer) break;
                id<MTLBuffer> source = borrow(p->buffer);
                if (p->offset % 8 || source.length < p->offset + 8) {
                    r.fail(args, op->op, "条件：偏移不是 8 的倍数，或者过了缓冲的界");
                    break;
                }
                uint64_t value = 0;
                if (p->cpu_wrote) memcpy(&value, (const uint8_t *)source.contents + p->offset, 8);
                else if (r.seen) { // 上一段末尾抄出来的，已经做完了（见 execute）
                    const uint64_t *got = (const uint64_t *)r.seen.contents;
                    if (!(uint8_t)got[1]) { // 那一段显卡没做成，抄出来的不算数：宁可照画
                        r.seen = nil;
                        r.fail(args, op->op, "条件：前面那一段显卡没做成，读不到");
                        break;
                    }
                    value = got[0];
                }
                r.seen = nil;
                r.skipping = p->skip_when_not_zero ? value != 0 : value == 0;
                break;
            }
            case KGPU_OP_RESOLVE: {
                const struct kgpu_op_resolve *one = (const struct kgpu_op_resolve *)op;
                if (!r.resolve(one)) r.fail(args, op->op);
                break;
            }
            case KGPU_OP_SET_TARGETS: {
                if (control_listing && r.render) control_note("设目标", 0, 0, !memcmp(&r.targets, op, sizeof r.targets), r.width, r.height, r.targets.count);
                r.end_render();
                r.targets = *(const struct kgpu_op_set_targets *)op;
                r.width = r.height = 0;
                break;
            }
            case KGPU_OP_SET_PIPELINE: {
                // D3D12 一条列表里图形、计算的管线各记各的：SetPipelineState 给的是哪种就换哪种
                KeainiePipeline *pipeline = borrow(((const struct kgpu_op_set_pipeline *)op)->pipeline);
                bool built = pipeline && (pipeline.compute || pipeline.state); // 后台没建成的当没有管线：后面的画、算答错、不做
                if (pipeline && !built) {
                    if (pipeline->is_compute) r.unbuilt_compute_key = pipeline->shader_keys[0];
                    else {
                        r.unbuilt_graphics_key[0] = pipeline->shader_keys[0];
                        r.unbuilt_graphics_key[1] = pipeline->shader_keys[1];
                    }
                }
                if (pipeline && pipeline->is_compute) {
                    if (r.compute_pipeline != pipeline || !built) r.plans[1] = nullptr;
                    r.compute_pipeline = built ? pipeline : nil;
                } else {
                    if (r.pipeline != pipeline || !built) r.plans[0] = nullptr;
                    r.pipeline = built ? pipeline : nil;
                    if (r.pipeline) r.leave_bare(r.pipeline->samples);
                    r.apply_pipeline();
                }
                break;
            }
            case KGPU_OP_SET_ROOT: {
                const struct kgpu_op_set_root *set = (const struct kgpu_op_set_root *)op;
                KeainieRoot *signature = set->root ? (KeainieRoot *)borrow(set->root) : nil;
                Recorder::Root &root = r.roots[set->compute ? 1 : 0];
                if (!signature || root.signature != signature) root.reset(signature), r.plans[set->compute ? 1 : 0] = nullptr; // 重复设同一个：已经设好的根参数还在（探针 root_twice）
                break;
            }
            case KGPU_OP_ROOT_CONSTANTS: {
                const struct kgpu_op_root_constants *c = (const struct kgpu_op_root_constants *)op;
                Recorder::Root &root = r.roots[c->compute ? 1 : 0];
                if (c->parameter >= root.constants.size() || (uint64_t)c->offset + c->count > root.constants[c->parameter].size() ||
                    sizeof *c + 4ull * c->count > op->bytes) {
                    r.fail(args, op->op, "根常量：参数号或范围不对");
                    break;
                }
                uint32_t *to = root.constants[c->parameter].data() + c->offset;
                if (!memcmp(to, c + 1, 4 * (size_t)c->count)) break; // 设的还是原来那几个数
                memcpy(to, c + 1, 4 * (size_t)c->count);
                root.changed |= 1ull << (c->parameter & 63);
                break;
            }
            case KGPU_OP_ROOT_VIEW:
            case KGPU_OP_ROOT_TABLE: {
                const struct kgpu_op_root_value *v = (const struct kgpu_op_root_value *)op;
                Recorder::Root &root = r.roots[v->compute ? 1 : 0];
                if (v->parameter >= root.values.size()) {
                    r.fail(args, op->op, "根参数：参数号超出根签名");
                    break;
                }
                if (root.values[v->parameter] == v->value) break;
                root.values[v->parameter] = v->value;
                root.changed |= 1ull << (v->parameter & 63);
                break;
            }
            case KGPU_OP_DISPATCH: {
                const struct kgpu_op_dispatch *d = (const struct kgpu_op_dispatch *)op;
                if (!r.compute_pipeline) {
                    if (r.unbuilt_compute_key) {
                        char what[96];
                        snprintf(what, sizeof what, "算：计算管线没建成 cs=%016llx", (unsigned long long)r.unbuilt_compute_key);
                        r.fail(args, op->op, what);
                    } else r.fail(args, op->op, "算：没有计算管线（没建成或没设）");
                    break;
                }
                if (submit_log()) {
                    control_note("算", r.compute_pipeline->shader_keys[0], 0, d->x, d->y, d->z, 0);
                    if (control_hidden_compute(r.compute_pipeline)) break;
                }
                id<MTLComputeCommandEncoder> encoder = r.computer();
                r.apply_compute();
                if (!r.bind_compute()) {
                    r.fail(args, op->op);
                    break;
                }
                r.before_dispatch(r.order == 1 && r.last_pipeline != r.compute_pipeline);
                [encoder dispatchThreadgroups:MTLSizeMake(d->x, d->y, d->z) threadsPerThreadgroup:r.compute_pipeline->threads];
                r.after_dispatch(false, true);
                r.last_pipeline = r.compute_pipeline;
                break;
            }
            case KGPU_OP_CLEAR_VIEW: {
                const struct kgpu_op_clear_view *c = (const struct kgpu_op_clear_view *)op;
                const int32_t *rects = (const int32_t *)(c + 1);
                if (c->is_buffer) {
                    id<MTLBuffer> buffer = borrow(c->object);
                    if (!buffer || buffer == blank_buffer() || c->offset >= buffer.length) break;
                    NSUInteger bytes = (NSUInteger)MIN(c->bytes, (uint64_t)buffer.length - c->offset);
                    uint8_t pattern[16];
                    uint32_t one = clear_pattern(c->format, c->is_float, c->values, pattern);
                    bool flat = true;
                    for (uint32_t i = 1; i < one; i++) flat = flat && pattern[i] == pattern[0];
                    if (c->rect_count) r.fail(args, op->op, "清可读写缓冲带矩形：没做，整段清了");
                    if (!bytes) break;
                    if (flat && !(c->offset & 3) && !(bytes & 3)) { // 每个字节都一样（清成 0 是最常见的）：直接填
                        [r.blitter() fillBuffer:buffer range:NSMakeRange((NSUInteger)c->offset, bytes) value:pattern[0]];
                        break;
                    }
                    id<MTLBuffer> filled = [device() newBufferWithLength:(bytes + 15) & ~(NSUInteger)15 options:MTLResourceStorageModeShared];
                    if (!filled) {
                        r.fail(args, op->op, "清可读写缓冲：要填的那一块开不出来");
                        break;
                    }
                    uint8_t sixteen[16];
                    for (uint32_t i = 0; i < 16; i++) sixteen[i] = pattern[i % one];
                    memset_pattern16(filled.contents, sixteen, filled.length);
                    [r.blitter() copyFromBuffer:filled sourceOffset:0 toBuffer:buffer destinationOffset:(NSUInteger)c->offset size:bytes];
                    break;
                }
                id<MTLTexture> texture = borrow(c->object);
                if (!texture) break;
                struct {
                    uint32_t value[4], origin[4], size[4];
                } p = {};
                int kind = 0;
                id<MTLComputePipelineState> pipeline = clear_texture_values(c->format, c->is_float, c->values, p.value, kind) ? clear_pipeline(texture.textureType, kind) : nil;
                if (!pipeline) {
                    r.fail(args, op->op, "清可读写纹理：这种形状或格式没做");
                    break;
                }
                uint32_t width = (uint32_t)texture.width, height = (uint32_t)texture.height, deep = (uint32_t)texture.arrayLength, first = 0;
                if (texture.textureType == MTLTextureType3D) {
                    uint32_t all = (uint32_t)texture.depth;
                    first = MIN(c->first_slice, all);
                    deep = c->slices && c->slices != ~0u && c->slices < all - first ? c->slices : all - first;
                }
                id<MTLComputeCommandEncoder> encoder = r.computer();
                [encoder setComputePipelineState:pipeline];
                [encoder setTexture:texture atIndex:0];
                r.before_dispatch(true); // 清的前后都等：程序该放屏障，漏放的也不让它错；几块矩形写的是同一个数，之间不用等
                for (uint32_t i = 0; i < MAX(c->rect_count, 1u); i++) {
                    int64_t left = 0, top = 0, right = width, bottom = height;
                    if (c->rect_count) {
                        left = MAX(rects[i * 4], 0), top = MAX(rects[i * 4 + 1], 0);
                        right = MIN((int64_t)rects[i * 4 + 2], (int64_t)width), bottom = MIN((int64_t)rects[i * 4 + 3], (int64_t)height);
                    }
                    if (right <= left || bottom <= top || !deep) continue;
                    p.origin[0] = (uint32_t)left, p.origin[1] = (uint32_t)top, p.origin[2] = first;
                    p.size[0] = (uint32_t)(right - left), p.size[1] = (uint32_t)(bottom - top), p.size[2] = deep;
                    [encoder setBytes:&p length:sizeof p atIndex:0];
                    [encoder dispatchThreadgroups:MTLSizeMake((p.size[0] + 7) / 8, (p.size[1] + 7) / 8, deep) threadsPerThreadgroup:MTLSizeMake(8, 8, 1)];
                }
                r.after_dispatch(true, true);
                break;
            }
            case KGPU_OP_COPY_BUFFER: {
                const struct kgpu_op_copy_buffer *c = (const struct kgpu_op_copy_buffer *)op;
                [r.blitter() copyFromBuffer:borrow(c->from) sourceOffset:c->from_offset toBuffer:borrow(c->to) destinationOffset:c->to_offset size:c->bytes];
                break;
            }
            case KGPU_OP_VIEWPORT: {
                const struct kgpu_op_viewport *v = (const struct kgpu_op_viewport *)op;
                const bool changed = r.viewport_count != v->count; // 有几个视口也管着哪几个裁剪框算数
                if (v->count > KGPU_MAX_VIEWPORTS || op->bytes < sizeof *v + v->count * sizeof *r.viewports) break;
                memcpy(r.viewports, v + 1, v->count * sizeof *r.viewports);
                r.viewport_count = v->count;
                r.leave_bare(r.bare);
                r.apply_viewports();
                if (changed) r.apply_scissors();
                break;
            }
            case KGPU_OP_SCISSOR: {
                const struct kgpu_op_scissor *v = (const struct kgpu_op_scissor *)op;
                if (v->count > KGPU_MAX_VIEWPORTS || op->bytes < sizeof *v + v->count * sizeof *r.scissors) break;
                memcpy(r.scissors, v + 1, v->count * sizeof *r.scissors);
                r.scissor_count = v->count;
                r.apply_scissors();
                break;
            }
            case KGPU_OP_VERTEX_BUFFER: {
                const struct kgpu_op_vertex_buffer *v = (const struct kgpu_op_vertex_buffer *)op;
                if (v->slot >= KGPU_INPUT_SLOTS) {
                    r.fail(args, op->op, "顶点缓冲：槽号太大");
                    break;
                }
                uint64_t offset = 0;
                id<MTLBuffer> buffer = r.find_buffer(v->address, offset);
                if (v->address && !buffer) {
                    // 真 Windows：读出来是 0（探针 vbedge_past_end）。程序常这样做（起点落在一个小缓冲末尾后面、步长 0），不算没做成
                    r.vertices[v->slot] = { nil, 0, v->stride, 0 };
                    r.apply_vertex(v->slot);
                    break;
                }
                r.vertices[v->slot] = { buffer, offset, v->stride, v->size };
                r.apply_vertex(v->slot);
                break;
            }
            case KGPU_OP_INDEX_BUFFER: {
                const struct kgpu_op_index_buffer *v = (const struct kgpu_op_index_buffer *)op;
                uint64_t offset = 0;
                id<MTLBuffer> buffer = r.find_buffer(v->address, offset);
                if ((v->address && !buffer) || (v->index_bytes != 2 && v->index_bytes != 4)) {
                    r.index = {}; // 别留着上一回的
                    r.fail(args, op->op, "索引缓冲：地址或格式不对");
                    break;
                }
                r.index = { buffer, offset, v->index_bytes == 2 ? MTLIndexTypeUInt16 : MTLIndexTypeUInt32, v->index_bytes, v->size };
                break;
            }
            case KGPU_OP_DRAW_INDEXED: {
                const struct kgpu_op_draw_indexed *d = (const struct kgpu_op_draw_indexed *)op;
                bool known;
                MTLPrimitiveType type = primitive(d->topology, r.pipeline, known);
                if (submit_log() && r.pipeline) {
                    control_note("画索引", r.pipeline->shader_keys[0], r.pipeline->shader_keys[1], d->index_count, d->instance_count, d->start_index, r.pipeline->depth_how);
                    if (control_hidden(r.pipeline->shader_keys[0], r.pipeline->shader_keys[1])) break;
                }
                if (!r.ready_to_draw(known, true)) {
                    r.fail(args, op->op);
                    break;
                }
                if (r.pipeline->mesh) {
                    if (!r.draw_mesh(d->topology, d->index_count, d->instance_count, d->start_index, d->base_vertex, d->start_instance, true)) r.fail(args, op->op);
                    break;
                }
                r.note_cut(d->topology);
                [r.render drawIndexedPrimitives:type indexCount:d->index_count indexType:r.index.type indexBuffer:r.index.buffer
                              indexBufferOffset:r.index.offset + (uint64_t)d->start_index * r.index.bytes instanceCount:d->instance_count
                                     baseVertex:d->base_vertex baseInstance:d->start_instance];
                break;
            }
            case KGPU_OP_INDIRECT: {
                const struct kgpu_op_indirect *ind = (const struct kgpu_op_indirect *)op;
                static const uint32_t sizes[] = { 0, 16, 20, 12 }; // 一条参数几个字节
                const struct kgpu_indirect_extra *extra = extras(ind);
                if (ind->kind < 1 || ind->kind > 3 || ind->stride % 4 || ind->arguments_offset % 4 || !extra) {
                    r.fail(args, op->op, "间接调用：种类、步长或偏移不对");
                    break;
                }
                const id<MTLBuffer> given = borrow(ind->arguments);
                id<MTLBuffer> source = given; // 带计数的，后面换成整理过的
                uint32_t most = ind->max_count;
                if (spelled(ind, r.pipeline && r.pipeline->mesh)) { // 见 spell_out
                    id<MTLBuffer> counts = ind->count ? borrow(ind->count) : nil;
                    const uint32_t *words = nullptr, *count = nullptr;
                    if (ind->cpu_wrote) {
                        words = (const uint32_t *)((const uint8_t *)source.contents + ind->arguments_offset);
                        if (counts && counts.length >= ind->count_offset + 4) count = (const uint32_t *)((const uint8_t *)counts.contents + ind->count_offset);
                    } else if (r.seen) { // 上一段末尾抄出来的：[个数, 抄到了没有, 空, 空, 参数……]
                        const uint32_t *got = (const uint32_t *)r.seen.contents;
                        if (got[1]) count = got, words = got + 4;
                    }
                    if (!words && most) r.fail(args, op->op, "间接调用：前面那一段显卡没做成，读不到参数");
                    plain = spell_out(ind, words, words ? indirect_bytes(ind, source.length) : 0, !ind->count ? most : count ? *count : 0);
                    r.seen = nil;
                    if (submit_log()) r.kinds[op->op]++;
                    back_at = at + op->bytes, back_end = end;
                    at = run_end = plain.data(), end = at + plain.size();
                    continue;
                }
                uint32_t lead = 0; // 画、算的参数前面还有几个 32 位数
                for (uint32_t i = 0; i < ind->extra; i++) lead += extra_words(extra[i]);
                if (ind->extra) { // 过了缓冲界的不画
                    const uint64_t have = indirect_bytes(ind, source.length) / 4, size = lead + indirect_words(ind->kind);
                    most = have < size ? 0 : (uint32_t)MIN((uint64_t)most, (have - size) / (ind->stride / 4) + 1);
                }
                Recorder::Root &root = r.roots[ind->kind == KGPU_INDIRECT_DISPATCH ? 1 : 0];
                const auto done_with_constants = [&] { // 做完以后，换过的根常量全是 0（探针 args_constant_*）
                    for (uint32_t i = 0; i < ind->extra; i++)
                        if (extra[i].index < root.constants.size() && (uint64_t)extra[i].offset + extra[i].count <= root.constants[extra[i].index].size())
                            memset(root.constants[extra[i].index].data() + extra[i].offset, 0, 4 * (size_t)extra[i].count), root.changed |= 1ull << (extra[i].index & 63);
                    root.changed |= root.spread_for;
                    root.spread = nil, root.spread_for = 0;
                };
                const AtEnd<decltype(done_with_constants)> at_end { done_with_constants }; // 中途画不了退出去的也要还原，不然后面的画还用这一份
                if (!most) break;
                uint64_t first = ind->arguments_offset + 4 * (uint64_t)lead, step = ind->stride;
                if (splitting) {
                    // 细记录：先等前面的都做完，把头一条参数读出来记下（间接算的线程组个数是前面的着色器算的，算错了 GPU 要跑到天荒地老）。
                    // 间接算的个数大得离谱（一维超过 65535，D3D 一次 Dispatch 的上限）就跳过这一条，好接着往下看
                    r.end_render();
                    r.end_blit();
                    r.end_compute();
                    r.rinse();
                    id<MTLBuffer> copy = [device() newBufferWithLength:32 options:MTLResourceStorageModeShared];
                    id<MTLBlitCommandEncoder> blit = [r.commands blitCommandEncoder];
                    NSUInteger bytes = MIN((NSUInteger)20, source.length > first ? source.length - (NSUInteger)first : 0);
                    if (bytes) [blit copyFromBuffer:source sourceOffset:first toBuffer:copy destinationOffset:0 size:bytes & ~(NSUInteger)3];
                    [blit endEncoding];
                    [r.commands commit];
                    [r.commands waitUntilCompleted];
                    r.commands = [queue() commandBuffer];
                    const uint32_t *v = (const uint32_t *)copy.contents;
                    bool absurd = ind->kind == KGPU_INDIRECT_DISPATCH && (v[0] > 65535 || v[1] > 65535 || v[2] > 65535);
                    fprintf(submit_log(), "间接的参数 种类 %u 缓冲长 %lu 从 %llu：%u %u %u %u %u%s\n", ind->kind, (unsigned long)source.length, (unsigned long long)first, v[0], v[1], v[2],
                            v[3], v[4], absurd ? " 太大，跳过" : "");
                    fflush(submit_log());
                    if (absurd) break;
                }
                if (ind->count) {
                    id<MTLComputePipelineState> clamp = clamp_pipeline();
                    id<MTLBuffer> packed = [device() newBufferWithLength:(NSUInteger)most * sizes[ind->kind] options:MTLResourceStorageModePrivate];
                    if (!clamp || !packed) {
                        r.fail(args, op->op, "间接调用：整理参数的管线或缓冲建不出");
                        break;
                    }
                    const uint32_t p[4] = { ind->stride / 4, sizes[ind->kind] / 4, most, ind->kind == KGPU_INDIRECT_DISPATCH };
                    id<MTLComputeCommandEncoder> encoder = r.computer();
                    [encoder setComputePipelineState:clamp];
                    [encoder setBuffer:source offset:first atIndex:0];
                    [encoder setBuffer:borrow(ind->count) offset:ind->count_offset atIndex:1];
                    [encoder setBuffer:packed offset:0 atIndex:2];
                    [encoder setBytes:p length:sizeof p atIndex:3];
                    r.before_dispatch(true); // 参数、个数可能是前面的计算刚写的；程序不知道有这一步
                    [encoder dispatchThreadgroups:MTLSizeMake((most + 63) / 64, 1, 1) threadsPerThreadgroup:MTLSizeMake(64, 1, 1)];
                    r.after_dispatch(true, true);
                    r.fresh_arguments = true;
                    // 换了计算管线：程序自己的 Dispatch 每次都会重设，用不着记
                    source = packed;
                    first = 0;
                    step = sizes[ind->kind];
                }
                if (ind->extra && !r.spread_constants(root, ind, extra, given, most)) {
                    r.fail(args, op->op, "间接调用：根常量的号或范围不对，或者拼不出来");
                    break;
                }
                const auto turn = [&](uint32_t i) { root.spread_offset = 256 * (uint64_t)i, root.changed |= root.spread_for; }; // 轮到第几条
                if (ind->kind == KGPU_INDIRECT_DISPATCH) {
                    if (!r.compute_pipeline) {
                        r.fail(args, op->op, "间接算：没有计算管线（没建成或没设）");
                        break;
                    }
                    if (submit_log()) {
                        control_note("间接算", r.compute_pipeline->shader_keys[0], 0, ind->max_count, 0, 0, 0);
                        if (control_hidden_compute(r.compute_pipeline)) break;
                    }
                    if (control_listing) { // 列清单的那一帧：把头一条的组数抄出来，做完了写进交完记录
                        id<MTLBuffer> seen = [device() newBufferWithLength:16 options:MTLResourceStorageModeShared];
                        [r.blitter() copyFromBuffer:source sourceOffset:first toBuffer:seen destinationOffset:0 size:12];
                        const uint64_t key = r.compute_pipeline->shader_keys[0];
                        [r.commands addCompletedHandler:^(id<MTLCommandBuffer>) {
                            const uint32_t *n = (const uint32_t *)seen.contents;
                            fprintf(submit_log(), "组数 %016llx %u %u %u\n", (unsigned long long)key, n[0], n[1], n[2]);
                        }];
                    }
                    if (r.computer_encoder && r.order && r.fresh_arguments) r.end_compute(); // 见 compute_order：读错了组数是乱的，GPU 会卡死
                    id<MTLComputeCommandEncoder> encoder = r.computer();
                    r.apply_compute();
                    if (!r.bind_compute()) {
                        r.fail(args, op->op);
                        break;
                    }
                    r.before_dispatch(r.last_direct);
                    for (uint32_t i = 0; i < most; i++) {
                        if (ind->extra && (turn(i), !r.bind_compute())) {
                            r.fail(args, op->op);
                            break;
                        }
                        [encoder dispatchThreadgroupsWithIndirectBuffer:source indirectBufferOffset:first + i * step
                                                  threadsPerThreadgroup:r.compute_pipeline->threads];
                    }
                    r.after_dispatch(false, false);
                    break;
                }
                bool known;
                MTLPrimitiveType type = primitive(ind->topology, r.pipeline, known);
                bool indexed = ind->kind == KGPU_INDIRECT_DRAW_INDEXED;
                if (submit_log() && r.pipeline) {
                    control_note(indexed ? "间接画索引" : "间接画", r.pipeline->shader_keys[0], r.pipeline->shader_keys[1], ind->max_count, 0, 0, r.pipeline->depth_how);
                    if (control_hidden(r.pipeline->shader_keys[0], r.pipeline->shader_keys[1])) break;
                }
                if (!r.ready_to_draw(known, indexed)) {
                    r.fail(args, op->op);
                    break;
                }
                if (indexed) r.note_cut(ind->topology);
                for (uint32_t i = 0; i < most; i++) {
                    if (ind->extra && (turn(i), !r.ready_to_draw(known, indexed))) {
                        r.fail(args, op->op);
                        break;
                    }
                    if (indexed)
                        [r.render drawIndexedPrimitives:type indexType:r.index.type indexBuffer:r.index.buffer indexBufferOffset:r.index.offset
                                         indirectBuffer:source indirectBufferOffset:first + i * step];
                    else
                        [r.render drawPrimitives:type indirectBuffer:source indirectBufferOffset:first + i * step];
                }
                break;
            }
            case KGPU_OP_DRAW: {
                const struct kgpu_op_draw *d = (const struct kgpu_op_draw *)op;
                bool known;
                MTLPrimitiveType type = primitive(d->topology, r.pipeline, known);
                if (submit_log() && r.pipeline) {
                    control_note("画", r.pipeline->shader_keys[0], r.pipeline->shader_keys[1], d->vertex_count, d->instance_count, d->start_vertex, r.pipeline->depth_how);
                    if (control_hidden(r.pipeline->shader_keys[0], r.pipeline->shader_keys[1])) break;
                }
                if (!r.ready_to_draw(known, false)) {
                    r.fail(args, op->op);
                    break;
                }
                if (r.pipeline->mesh) {
                    if (!r.draw_mesh(d->topology, d->vertex_count, d->instance_count, d->start_vertex, 0, d->start_instance, false)) r.fail(args, op->op);
                    break;
                }
                [r.render drawPrimitives:type vertexStart:d->start_vertex vertexCount:d->vertex_count instanceCount:d->instance_count
                            baseInstance:d->start_instance];
                break;
            }
            default:
                r.fail(args, op->op, "不认的命令");
                break;
            }
            if (submit_log()) r.kinds[op->op < 64 ? op->op : 63]++;
            if (r.timing) {
                KeainiePipeline *g = r.pipeline, *c = r.compute_pipeline;
                if (op->op == KGPU_OP_DISPATCH && c) {
                    const struct kgpu_op_dispatch *d = (const struct kgpu_op_dispatch *)op;
                    r.timed_note("算", c->shader_keys[0], 0, (uint64_t)d->x * d->y * d->z, (uint64_t)c->threads.width * c->threads.height * c->threads.depth);
                    if (control_split) r.end_compute();
                } else if (op->op == KGPU_OP_INDIRECT) {
                    const struct kgpu_op_indirect *d = (const struct kgpu_op_indirect *)op;
                    if (r.computer_encoder) {
                        r.timed_note("间接算", c ? c->shader_keys[0] : 0, 0, d->max_count, 0);
                        if (control_split) r.end_compute();
                    } else r.timed_note("间接画", g ? g->shader_keys[0] : 0, g ? g->shader_keys[1] : 0, d->max_count, 0);
                } else if ((op->op == KGPU_OP_DRAW || op->op == KGPU_OP_DRAW_INDEXED) && g) {
                    const struct kgpu_op_draw *d = (const struct kgpu_op_draw *)op;
                    r.timed_note("画", g->shader_keys[0], g->shader_keys[1], d->vertex_count, d->instance_count);
                }
            }
            if (submit_log() && (op->op == KGPU_OP_DRAW || op->op == KGPU_OP_DRAW_INDEXED)) {
                const struct kgpu_op_draw *d = (const struct kgpu_op_draw *)op; // 两种画开头两项都是「几个顶点（索引）、几个实例」
                uint64_t size = (uint64_t)d->vertex_count * d->instance_count;
                if (size > r.big_draw && r.pipeline) {
                    r.big_draw = size;
                    snprintf(r.big_draw_what, sizeof r.big_draw_what, "vs=%016llx ps=%016llx %s %u 实例 %u", (unsigned long long)r.pipeline->shader_keys[0],
                             (unsigned long long)r.pipeline->shader_keys[1], op->op == KGPU_OP_DRAW ? "顶点" : "索引", d->vertex_count, d->instance_count);
                }
            }
            if (submit_log() && op->op == KGPU_OP_DISPATCH) {
                const struct kgpu_op_dispatch *d = (const struct kgpu_op_dispatch *)op;
                uint64_t size = (uint64_t)d->x * d->y * d->z;
                if (size > r.big_compute && r.compute_pipeline) {
                    r.big_compute = size;
                    snprintf(r.big_compute_what, sizeof r.big_compute_what, "cs=%016llx 组 %u,%u,%u", (unsigned long long)r.compute_pipeline->shader_keys[0], d->x, d->y, d->z);
                }
            }
            if (splitting && (op->op == KGPU_OP_DRAW || op->op == KGPU_OP_DRAW_INDEXED || op->op == KGPU_OP_INDIRECT || op->op == KGPU_OP_DISPATCH)) {
                char what[400];
                KeainiePipeline *g = r.pipeline, *c = r.compute_pipeline;
                unsigned long long gk[3] = { g ? g->shader_keys[0] : 0, g ? g->shader_keys[1] : 0, g ? g->shader_keys[2] : 0 }, ck = c ? c->shader_keys[0] : 0;
                if (op->op == KGPU_OP_DISPATCH) {
                    const struct kgpu_op_dispatch *d = (const struct kgpu_op_dispatch *)op;
                    snprintf(what, sizeof what, "算 cs=%016llx 组 %u,%u,%u 一组 %lu,%lu,%lu", ck, d->x, d->y, d->z, c ? (unsigned long)c->threads.width : 0,
                             c ? (unsigned long)c->threads.height : 0, c ? (unsigned long)c->threads.depth : 0);
                } else if (op->op == KGPU_OP_INDIRECT) {
                    const struct kgpu_op_indirect *d = (const struct kgpu_op_indirect *)op;
                    snprintf(what, sizeof what, "间接 种类 %u 最多 %u 步长 %u 带计数 %d cs=%016llx vs=%016llx ps=%016llx", d->kind, d->max_count, d->stride, d->count != 0, ck,
                             gk[0], gk[1]);
                } else if (op->op == KGPU_OP_DRAW) {
                    const struct kgpu_op_draw *d = (const struct kgpu_op_draw *)op;
                    snprintf(what, sizeof what, "画 vs=%016llx ps=%016llx gs=%016llx 顶点 %u 实例 %u 共 %u 层", gk[0], gk[1], gk[2], d->vertex_count, d->instance_count, r.pass_layers);
                } else {
                    const struct kgpu_op_draw_indexed *d = (const struct kgpu_op_draw_indexed *)op;
                    snprintf(what, sizeof what, "带索引画 vs=%016llx ps=%016llx gs=%016llx 索引 %u 实例 %u 共 %u 层", gk[0], gk[1], gk[2], d->index_count, d->instance_count,
                             r.pass_layers);
                }
                r.end_render();
                r.end_blit();
                r.end_compute();
                static std::atomic<uint64_t> serial;
                uint64_t n = ++serial;
                FILE *log = submit_log();
                fprintf(log, "分交 %llu %s\n", (unsigned long long)n, what);
                fflush(log);
                [r.commands addCompletedHandler:^(id<MTLCommandBuffer> ran) {
                    fprintf(log, "分完 %llu%s%s\n", (unsigned long long)n, ran.error ? " 错 " : "", ran.error ? ran.error.localizedDescription.UTF8String : "");
                    fflush(log);
                }];
                [r.commands commit];
                r.commands = [queue() commandBuffer];
            }
            // 一条没做成只跳过这一条，后面的照做：D3D12 上一个画、算出了问题不会把同一列表里别的带走。
            // 以前在这里整串停下，影之刃零主菜单每一帧前面有一条画不了，后面的背景就全没画（v5-63）
            if (!again) at += op->bytes;
        }
        if (job.peek && job.peek->op == KGPU_OP_INDIRECT) { // 摆法见用它的那边（KGPU_OP_INDIRECT）
            const struct kgpu_op_indirect *ind = (const struct kgpu_op_indirect *)job.peek;
            id<MTLBuffer> source = borrow(ind->arguments), counts = ind->count ? borrow(ind->count) : nil;
            const uint64_t have = indirect_bytes(ind, source.length);
            r.seen = [device() newBufferWithLength:16 + have options:MTLResourceStorageModeShared];
            memset(r.seen.contents, 0, 16);
            if (have) [r.blitter() copyFromBuffer:source sourceOffset:ind->arguments_offset toBuffer:r.seen destinationOffset:16 size:have];
            if (counts && counts.length >= ind->count_offset + 4) [r.blitter() copyFromBuffer:counts sourceOffset:ind->count_offset toBuffer:r.seen destinationOffset:0 size:4];
            [r.blitter() fillBuffer:r.seen range:NSMakeRange(4, 4) value:1];
        } else if (job.peek) {
            const struct kgpu_op_predication *condition = (const struct kgpu_op_predication *)job.peek;
            id<MTLBuffer> source = borrow(condition->buffer);
            if (source && !(condition->offset % 8) && source.length >= condition->offset + 8) {
                r.seen = [device() newBufferWithLength:16 options:MTLResourceStorageModeShared]; // 后 8 个字节：抄到了没有
                memset(r.seen.contents, 0, 16);
                [r.blitter() copyFromBuffer:source sourceOffset:condition->offset toBuffer:r.seen destinationOffset:0 size:8];
                [r.blitter() fillBuffer:r.seen range:NSMakeRange(8, 4) value:1];
            }
        }
        r.end_render();
        r.end_blit();
        r.end_compute();
        r.rinse();
        Cost tail("收尾");
        std::vector<Recorder::LateResolve> late = std::move(r.late);
        if (!job.ticket) { // Present：等画布可能等很久，编好了才占位置，不堵着别的队列后面的活
            std::lock_guard<std::mutex> order(commit_lock);
            job.ticket = ++committed;
            last_tick.slot = NOWHERE; // 上屏也是活：前后两次采样不是同一个时刻
            [r.commands enqueue];
        }
        const uint64_t ticket = job.ticket;
        if (FILE *log = submit_log()) {
            // 隔一秒以上记一回钟点：出了事好和系统日志对
            static std::atomic<uint64_t> stamped;
            if (uint64_t now = now_ns(), before = stamped; now - before > 1000000000 && stamped.compare_exchange_strong(before, now)) {
                time_t clock = time(nullptr);
                char text[16];
                strftime(text, sizeof text, "%H:%M:%S", localtime(&clock));
                fprintf(log, "时 %s 常驻 %zu 个\n", text, resident_count()); // 只涨不落就是有东西没放掉
            }
            // 交之前就写下去并刷盘：GPU 卡住时最后一行「交」没有对应的「完」，就是它
            // 大的才记是哪一条（画过一百万个顶点、算过一百万组）：卡住时多半是它
            if (r.moved) fprintf(log, "挪 %llu %u\n", (unsigned long long)ticket, r.moved);
            fprintf(log, "交 %llu 画 %u 带索引画 %u 间接 %u 算 %u 网格画%s%s%s%s%s%s\n", (unsigned long long)ticket, r.kinds[KGPU_OP_DRAW], r.kinds[KGPU_OP_DRAW_INDEXED],
                    r.kinds[KGPU_OP_INDIRECT], r.kinds[KGPU_OP_DISPATCH], r.mesh_note.empty() ? " 0" : r.mesh_note.c_str(), r.big_draw >= 1000000 ? " 大画 " : "",
                    r.big_draw >= 1000000 ? r.big_draw_what : "", r.big_compute >= 1000000 ? " 大算 " : "", r.big_compute >= 1000000 ? r.big_compute_what : "",
                    job.from_heap ? " 从堆取" : "");
            fflush(log);
        }
        const CFTimeInterval sent = came ? CACurrentMediaTime() : 0;
        [r.commands addCompletedHandler:^(id<MTLCommandBuffer> ran) {
            @autoreleasepool {
                if (FILE *log = submit_log()) {
                    // 时间线（毫秒，同一个钟）：命令串几时来的、几时交出去的，在 GPU 上几时到几时。看 GPU 空着的时候是在等谁
                    fprintf(log, "钟 %llu %.3f %.3f %.3f %.3f\n", (unsigned long long)ticket, came * 1e3, sent * 1e3, ran.GPUStartTime * 1e3, ran.GPUEndTime * 1e3);
                    fprintf(log, "完 %llu%s%s\n", (unsigned long long)ticket, ran.error ? " 错 " : "", ran.error ? ran.error.localizedDescription.UTF8String : "");
                    fflush(log);
                }
                // GPU 没做成（驱动出错、超时）：画的东西全没了，程序读回来是 0。说一行，不然只看得到「全是 0」
                // 个数和最近一次的原因下一次交命令时带回 Windows 那一半，记进调用记录（v5-60：只写在日志里的那一行没人看，游戏里每次都失败却查了三轮）
                if (ran.error) {
                    const char *why = ran.error.localizedDescription.UTF8String;
                    {
                        std::lock_guard<std::mutex> hold(failed_lock);
                        snprintf(failed_why, sizeof failed_why, "%s", why ? why : "");
                    }
                    if (failed_count++ < 3) fprintf(stderr, "keainie-d3d12: GPU 命令没做成：%s\n", why ? why : "");
                }
                // 时间戳在 GPU 上解析有时读到上一回的数，跑完以后在 CPU 上解析、直接写进程序的缓冲（见 KGPU_OP_RESOLVE_QUERY）
                if (!late.empty()) {
                    std::lock_guard<std::mutex> hold(tick_lock);
                    for (const Recorder::LateResolve &one : late) ticks_read(one.from.data(), one.from.size(), (uint8_t *)one.to.contents + one.offset);
                }
            } // 池子：解析时间戳每回答一个 NSData，当场还掉。不带的话系统过一阵也会收（量过，5 万个回调占用是平的），带着是让 mac.sh 那道检查干净
            ticket_done(ticket);
        }];
        if (!r.floors.empty()) wait_sent(ticket - 1); // 前面的都交了，它们的下限才都填好
        if (job.sent) *job.sent = gpu_now();
        for (const Recorder::LateResolve &one : r.floors)
            for (size_t i = 0; i < one.from.size(); i++) *(uint64_t *)((uint8_t *)one.to.contents + one.offset + i * 16) = one.from[i].when(0);
        ticket_sent(ticket);
        [r.commands commit];
        note_skipped(*args);
    }
}

// 分出去编时最多几条列表同时编。KEAINIE_D3D12_ENCODERS 可以改（比对、查毛病用）：1 是都在交的那个线程上一条一条编，更大的是总分出去
static unsigned encoders()
{
    static const unsigned count = [] {
        const char *text = getenv("KEAINIE_D3D12_ENCODERS");
        return text && *text ? (unsigned)MAX(atoi(text), 1) : MAX(MIN(std::thread::hardware_concurrency() / 3, 4u), 1u);
    }();
    return count;
}
// 命令串到多少字节才换线程编：太短的自己编比换一次线程还快。KEAINIE_D3D12_ENCODE_BYTES 可以改
static size_t encode_apart()
{
    static const size_t bytes = [] {
        const char *text = getenv("KEAINIE_D3D12_ENCODE_BYTES");
        return text && *text ? (size_t)atoll(text) : (size_t)2048;
    }();
    return bytes;
}
// 命令列表在交的那条线程上编，还是分给几条线程。分出去一条要慢一半以上（冷的缓存、小核、醒一次线程）：影之刃零的战斗里一帧当场编 14 毫秒，
// 分给四条合起来 23 毫秒，显卡反而多等 1 毫秒，还和程序自己的线程抢核，三轮来回切都是当场编的稳（58.8 对 57.4 帧，v5-90）。
// 所以跟得上就当场编；交的那条线程九成的时间都在编了，才分出去（一帧要编 19 毫秒的场面，v5-70）。
// 两种状态用同一把尺：当场编时量出一个字节的命令要多久，分出去以后照来了多少字节折算。
// 每条队列各有一条线程在交，各记各的。算的是处理器时间：编的途中等一下、被别的线程抢走一会儿，不是活多
static thread_local struct EncodeLoad {
    uint64_t since = 0, spent = 0, bytes = 0, timed = 0; // 这一段：从几时起、当场编花了多久、来了多少字节、其中当场编的
    double each = 0;                                     // 当场编一个字节几纳秒
    bool behind = false;

    void note(size_t size, uint64_t took, uint64_t now) // took 是 0：分出去编的
    {
        if (!since) since = now;
        bytes += size;
        if (took) spent += took, timed += size;
        if (now - since < 200000000) return;
        if (timed * 2 > bytes) each = (double)spent / (double)timed;
        behind = (double)bytes * each / (double)(now - since) > (behind ? 0.8 : 0.9);
        since = now, spent = bytes = timed = 0;
    }
    bool apart() const
    {
        static const bool told = getenv("KEAINIE_D3D12_ENCODERS") || getenv("KEAINIE_D3D12_ENCODE_BYTES");
        if (const int asked = control_encoders; asked > 0) return asked > 1;
        return encoders() > 1 && (told || behind);
    }
} encode_load;

// 新建的贴图清成 0（见 blank）：自己占一个号、占一个位置，后面交的都排在它后面。答最后一回清的是哪一号
static uint64_t settle_blanks()
{
    static uint64_t last; // commit_lock 管着
    std::unordered_map<void *, id<MTLTexture>> mine;
    id<MTLCommandBuffer> commands;
    uint64_t ticket;
    {
        std::lock_guard<std::mutex> order(commit_lock);
        if (!blank_count.load()) return last;
        {
            std::lock_guard<std::mutex> hold(blank_lock);
            mine.swap(blanks);
            blank_count = 0;
        }
        if (mine.empty()) return last;
        commands = [queue() commandBuffer];
        last = ticket = ++committed;
        last_tick.slot = NOWHERE;
        [commands enqueue];
    }
    static const NSUInteger ROOM = 4 << 20;
    static id<MTLBuffer> zeros = [] {
        id<MTLBuffer> made = [device() newBufferWithLength:ROOM options:MTLResourceStorageModeShared];
        memset(made.contents, 0, ROOM);
        resident(made), resident_commit();
        return made;
    }();
    id<MTLBlitCommandEncoder> blit = nil;
    for (const auto &one : mine) {
        id<MTLTexture> texture = one.second;
        const bool solid = texture.textureType == MTLTextureType3D, many = texture.sampleCount > 1;
        const MTLPixelFormat format = texture.pixelFormat;
        const bool stencil = has_stencil(format), deep = stencil || format == MTLPixelFormatDepth32Float || format == MTLPixelFormatDepth16Unorm;
        for (NSUInteger mip = 0; mip < texture.mipmapLevelCount; mip++) {
            const MTLSize size = MTLSizeMake(MAX(texture.width >> mip, (NSUInteger)1), MAX(texture.height >> mip, (NSUInteger)1), solid ? MAX(texture.depth >> mip, (NSUInteger)1) : 1);
            const NSUInteger layers = solid ? size.depth : texture.arrayLength;
            uint32_t bytes = 0, block = 0;
            if (many || !texel_shape(format, bytes, block)) { // 拷不进去的（多重采样、带模板）开一个空的渲染过程：一趟 35 微秒，比拷贵。一次清所有层；多重采样的一层一次
                if (!(texture.usage & MTLTextureUsageRenderTarget)) break;
                for (NSUInteger layer = 0; layer < (many ? layers : 1); layer++) {
                    MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
                    const auto whole = [&](MTLRenderPassAttachmentDescriptor *to) { to.texture = texture, to.level = mip, to.slice = layer, to.loadAction = MTLLoadActionClear, to.storeAction = MTLStoreActionStore; };
                    if (deep) whole(pass.depthAttachment), pass.depthAttachment.clearDepth = 0;
                    if (stencil) whole(pass.stencilAttachment), pass.stencilAttachment.clearStencil = 0;
                    if (!deep) whole(pass.colorAttachments[0]), pass.colorAttachments[0].clearColor = MTLClearColorMake(0, 0, 0, 0);
                    if (!many && layers > 1) pass.renderTargetArrayLength = layers;
                    [blit endEncoding], blit = nil;
                    [[commands renderCommandEncoderWithDescriptor:pass] endEncoding];
                }
                continue;
            }
            if (!blit) blit = [commands blitCommandEncoder];
            // 从一块 0 里反复拷：一回几行；几层加起来还放得下的三维贴图一回几层
            const NSUInteger pitch = size.width * bytes, rows = MIN(size.height, ROOM / pitch), sheets = solid && rows == size.height ? MIN(size.depth, ROOM / (pitch * rows)) : 1;
            for (NSUInteger layer = 0; layer < layers; layer += sheets)
                for (NSUInteger y = 0; y < size.height; y += rows)
                    [blit copyFromBuffer:zeros
                               sourceOffset:0
                          sourceBytesPerRow:pitch
                        sourceBytesPerImage:pitch * rows
                                 sourceSize:MTLSizeMake(size.width, MIN(rows, size.height - y), MIN(sheets, layers - layer))
                                  toTexture:texture
                           destinationSlice:solid ? 0 : layer
                           destinationLevel:mip
                          destinationOrigin:MTLOriginMake(0, y, solid ? layer : 0)];
        }
    }
    [blit endEncoding];
    FILE *log = submit_log();
    if (log) fprintf(log, "交 %llu 画 0 带索引画 0 间接 0 算 0 网格画 0 新贴图清零 %zu\n", (unsigned long long)ticket, mine.size()), fflush(log);
    [commands addCompletedHandler:^(id<MTLCommandBuffer> ran) {
        @autoreleasepool {
            if (log) fprintf(log, "完 %llu%s\n", (unsigned long long)ticket, ran.error ? " 错" : ""), fflush(log);
        }
        ticket_done(ticket);
    }];
    ticket_sent(ticket);
    [commands commit];
    return ticket;
}

// 交一段命令串：占号、占位置、编、交。recorder 不是空的，是一条列表分几段里的一段（见 execute）；peek 是这一段末尾要抄出来的（条件、间接的参数）
static void submit_part(struct kgpu_execute *args, const uint8_t *at, const uint8_t *end, Recorder *recorder, const struct kgpu_op *peek)
{
    @autoreleasepool {
        auto job = std::make_shared<Encoding>();
        job->came = submit_log() ? CACurrentMediaTime() : 0;
        job->at = at, job->end = end;
        job->recorder = recorder, job->peek = peek;
        auto each = [&](auto &&look) {
            for (const uint8_t *scan = job->at; scan + sizeof(struct kgpu_op) <= job->end;) {
                const struct kgpu_op *op = (const struct kgpu_op *)scan;
                if (op->bytes < sizeof *op || op->bytes > (size_t)(job->end - scan)) break;
                look(op);
                scan += op->bytes;
            }
        };
        bool work = peek != nullptr, queries = false, present = false, just_time = !peek;
        each([&](const struct kgpu_op *op) { // 先扫一遍：有没有活、用没用到从堆里取资源的管线、要等哪些后台建的管线
            work = work || !only_state(op->op);
            present = present || op->op == KGPU_OP_PRESENT;
            queries = queries || op->op == KGPU_OP_QUERY || op->op == KGPU_OP_RESOLVE_QUERY;
            if (op->op == KGPU_OP_QUERY) {
                const struct kgpu_op_query *q = (const struct kgpu_op_query *)op;
                KeainieQueryHeap *heap = borrow(q->heap);
                just_time = just_time && heap && heap->type == KGPU_QUERY_TIMESTAMP && !q->begin && q->index < heap->count;
            } else {
                just_time = just_time && only_state(op->op);
            }
            if (op->op != KGPU_OP_SET_PIPELINE) return;
            KeainiePipeline *pipeline = borrow(((const struct kgpu_op_set_pipeline *)op)->pipeline);
            if (!pipeline) return;
            if (!pipeline->vertex_heaps.empty() || !pipeline->fragment_heaps.empty() || !pipeline->compute_heaps.empty()) job->from_heap = true;
            if (pipeline->later) job->waiting.push_back(pipeline->later);
        });
        if (recorder) job->from_heap = recorder->from_heap = recorder->from_heap || job->from_heap;
        if (!work) return; // 号码答 0：这条队列最后交的还是上一个
        if (just_time && (tidy() & 8)) { // 只采时间的列表，前面那次采完到现在又没有活：合用那一格（早就跑完了的，下限就是现在），这一条就没有东西要交了
            std::lock_guard<std::mutex> order(commit_lock);
            if (last_tick.slot != NOWHERE) {
                const auto now = std::make_shared<std::atomic<uint64_t>>(gpu_now());
                each([&](const struct kgpu_op *op) {
                    const struct kgpu_op_query *q = (const struct kgpu_op_query *)op;
                    if (op->op == KGPU_OP_QUERY) tick_share(borrow(q->heap), q->index, last_tick.slot, now);
                });
                args->ticket = last_tick.ticket; // 那一号做完，这一条才算做完
                return;
            }
        }
        later_urgent(job->waiting); // 后台建的管线：这条命令串要用的先建好（没开始的插到最前，在建的等它）。先等再占位置，理由同 Present
        // 新建的贴图先清 0。经描述符堆取的 Metal 不替我们排先后，要等清的那一次真做完
        const uint64_t cleared = settle_blanks();
        if (!present) wait_after(job->from_heap ? MAX(args->after, cleared) : args->after, job->from_heap); // Present 只读后备缓冲，那是直接绑着画的，Metal 自己会排
        if (present && submit_log()) { // 记录开着：前面几条都交了再编上屏，「帧」那一行才分得清前后两帧
            uint64_t before;
            {
                std::lock_guard<std::mutex> order(commit_lock);
                before = committed;
            }
            wait_sent(before);
        }
        job->alone = submit_split() || control_timing > 0 || control_listing || swap_folder();
        const bool apart = !recorder && !job->alone && !present && encode_load.apart() && (size_t)(end - at) >= encode_apart();
        static dispatch_semaphore_t room;
        static dispatch_queue_t workers;
        if (apart) {
            static dispatch_once_t once;
            dispatch_once(&once, ^{
                room = dispatch_semaphore_create(MAX(encoders(), 2u));
                workers = dispatch_queue_create("keainie-d3d12-encode", dispatch_queue_attr_make_with_qos_class(DISPATCH_QUEUE_CONCURRENT, QOS_CLASS_USER_INTERACTIVE, 0));
            });
            dispatch_semaphore_wait(room, DISPATCH_TIME_FOREVER); // 先有了线程再占位置：占了位置的都在编，等「前面的都交了」就一定等得到
        }
        job->commands = [queue() commandBuffer];
        if (!present) {
            std::lock_guard<std::mutex> order(commit_lock);
            job->ticket = ++committed;
            if (job->from_heap) {
                std::lock_guard<std::mutex> hold(done_lock);
                heap_tickets.insert(job->ticket);
            }
            if (!job->alone) [job->commands enqueue];
            // 时间戳：文档「Timing」说采的是「前面的活都做完」的时刻。上一次采完到现在一条活都没有，就是同一个时刻，合用一格（虚幻的分段计时
            // 一帧采 190 次，三次里两次是这样）
            // 一条列表的头尾各采一次、中间还夹着只采时间的列表也常见：前一条列表采的那次还没跑完，这一条开头又没有活，也是同一个时刻。
            // 已经跑完的不合（程序等到了再交，隔了多久就该看见多久，探针 stamp_apart）
            uint64_t ran;
            {
                std::lock_guard<std::mutex> hold(done_lock);
                ran = done;
            }
            if (last_tick.ticket <= ran || job->alone || !(tidy() & 8)) last_tick.slot = NOWHERE;
            if (!queries) last_tick.slot = NOWHERE; // 走到这里就是有活
            else {
                each([&](const struct kgpu_op *op) {
                    if (op->op == KGPU_OP_QUERY) {
                        const struct kgpu_op_query *q = (const struct kgpu_op_query *)op;
                        KeainieQueryHeap *heap = borrow(q->heap);
                        if (!heap || q->index >= heap->count) return;
                        if (heap->type == KGPU_QUERY_TIMESTAMP) {
                            if (q->begin) return;
                            const bool same = last_tick.slot != NOWHERE && (tidy() & 1);
                            const bool before = same && last_tick.ticket != job->ticket;
                            if (before && !job->sent) job->sent = std::make_shared<std::atomic<uint64_t>>(0);
                            if (same) tick_share(heap, q->index, last_tick.slot, before ? job->sent : nullptr);
                            else last_tick = { job->ticket, tick_take(heap, q->index, job->ticket, ran) };
                            job->stamps.push_back(same ? NOWHERE : last_tick.slot);
                            return;
                        }
                        last_tick.slot = NOWHERE;
                        if (heap->type != KGPU_QUERY_OCCLUSION || !q->begin) return;
                        job->clear_first.push_back(heap->dirty[q->index]);
                        heap->dirty[q->index] = 1;
                        return;
                    }
                    if (!only_state(op->op)) last_tick.slot = NOWHERE;
                    if (op->op == KGPU_OP_RESOLVE_QUERY) {
                        const struct kgpu_op_resolve_query *q = (const struct kgpu_op_resolve_query *)op;
                        KeainieQueryHeap *heap = borrow(q->heap);
                        if (!heap || q->first + q->count > heap->count || q->offset % 8) return;
                        if (heap->type == KGPU_QUERY_TIMESTAMP) {
                            job->places.insert(job->places.end(), heap->ticks.begin() + q->first, heap->ticks.begin() + q->first + q->count);
                            std::lock_guard<std::mutex> hold(tick_lock);
                            for (uint32_t i = 0; i < q->count; i++)
                                if (heap->ticks[q->first + i].slot != NOWHERE) tick_slots[heap->ticks[q->first + i].slot].read = job->ticket;
                        }
                        if (heap->type != KGPU_QUERY_OCCLUSION) return;
                        for (uint32_t i = 0; i < q->count; i++) heap->dirty[q->first + i] = 0;
                    }
                });
                // 这一条从头到尾没有活、下限又要等交的时候才填：后一条别再接着合用同一格，它的下限会填得更早，倒过来了
                if (job->sent && last_tick.ticket != job->ticket) last_tick.slot = NOWHERE;
            }
        }
        if (apart) {
            args->ticket = job->ticket;
            encode_load.note((size_t)(end - at), 0, now_ns());
            job->copy.assign(job->at, job->end);
            job->at = job->copy.data(), job->end = job->at + job->copy.size();
            dispatch_async(workers, ^{
                encode(*job);
                dispatch_semaphore_signal(room);
            });
        } else {
            const uint64_t began = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID);
            encode(*job);
            if (!present && !job->alone) encode_load.note((size_t)(end - at), MAX(clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) - began, 1ull), now_ns());
            args->ticket = job->ticket;
            take_skipped(args);
        }
    }
}

// 交一条列表。D3D12 的每条列表开头什么都没设（文档「Creating and recording command lists and bundles」），谁也不看前一条留下的状态，
// 所以几条可以同时翻成 Metal：在队列里先占好位置（MTLCommandBuffer 的 enqueue，文档说 GPU 照占位置的先后做），再各找一个线程去编，
// 哪条先编完都行。什么时候分见 EncodeLoad
static unsigned execute(void *raw)
{
    struct kgpu_execute *args = (struct kgpu_execute *)raw;
    args->hung = 0;
    args->ticket = 0;
    args->why[0] = 0;
    args->errors = args->error = 0;
    args->error_why[0] = 0;
    args->failed = failed_count.load();
    take_skipped(args);
    if (args->failed) {
        std::lock_guard<std::mutex> hold(failed_lock);
        memcpy(args->why, failed_why, sizeof args->why);
    }
    if (gpu_hung.load()) { // 卡住以后什么都不再交
        args->hung = 1;
        return STATUS_SUCCESS;
    }
    hang_watch_start();
    @autoreleasepool {
        resident_commit();
        const uint8_t *at = (const uint8_t *)(uintptr_t)args->stream, *const end = at + args->bytes;
        // SetPredication 的条件是显卡算出来的（多半是解析出来的遮挡查询）：Metal 没有「条件不成立就不做」，只能把前面的先做完，读回来再决定
        // 后面做不做。所以在那里切开，一段一段交，段段都正经占号、占位置：
        // 占着一个号等显卡的话，别的队列排在后面的列表和这里会互相等（v5-75 审查量到的），卡住的保险也不知道显卡上有活。
        // 慢在来回等这一趟；画得多的程序值得改成把画的参数清成 0（BACKLOG）
        // 间接画要先知道参数才编得了的也一样（见 spelled）
        std::unique_ptr<Recorder> recorder;
        bool mesh = false;
        for (const uint8_t *scan = at; scan + sizeof(struct kgpu_op) <= end;) {
            const struct kgpu_op *op = (const struct kgpu_op *)scan;
            if (op->bytes < sizeof *op || op->bytes > (size_t)(end - scan)) break;
            const struct kgpu_op_predication *p = (const struct kgpu_op_predication *)op;
            const struct kgpu_op_indirect *ind = (const struct kgpu_op_indirect *)op;
            if (op->op == KGPU_OP_SET_PIPELINE) {
                __unsafe_unretained KeainiePipeline *pipeline = borrow(((const struct kgpu_op_set_pipeline *)op)->pipeline);
                if (pipeline && !pipeline->is_compute) mesh = pipeline->mesh;
            }
            if ((op->op == KGPU_OP_PREDICATION && p->buffer && !p->cpu_wrote) || (op->op == KGPU_OP_INDIRECT && !ind->cpu_wrote && ind->max_count && spelled(ind, mesh))) {
                if (!recorder) recorder = std::make_unique<Recorder>();
                submit_part(args, at, scan, recorder.get(), op);
                at = scan;
                if (!wait_done(args->ticket)) {
                    args->hung = 1;
                    return STATUS_SUCCESS;
                }
            }
            scan += op->bytes;
        }
        submit_part(args, at, end, recorder.get(), nullptr);
    }
    return STATUS_SUCCESS;
}

static unsigned wait_idle(void *raw)
{
    uint64_t target;
    if (raw) {
        target = ((struct kgpu_wait *)raw)->ticket;
    } else {
        std::lock_guard<std::mutex> order(commit_lock);
        target = committed;
    }
    std::unique_lock<std::mutex> hold(done_lock);
    done_changed.wait(hold, [&] { return done >= target || gpu_hung.load(); });
    if (raw) ((struct kgpu_wait *)raw)->hung = done < target;
    return STATUS_SUCCESS;
}

typedef unsigned (*entry)(void *);
// 每个入口自己带一个池子：调进来的是 Windows 程序的线程，一直没有池子，随手放进池子的缓冲、字符串就到线程退出才还，
// 游戏的线程不退出，程序放掉的缓冲内存一直占着（探针 freed_buffers，v5-91）。查法：OBJC_DEBUG_MISSING_POOLS=YES
template <entry run> static unsigned pooled(void *args)
{
    @autoreleasepool {
        return run(args);
    }
}
extern "C" __attribute__((visibility("default"))) const entry __wine_unix_call_funcs[KGPU_CALL_COUNT] = {
    pooled<device_info>, pooled<texture_create>, pooled<buffer_create>, pooled<release_object>, pooled<execute>, pooled<wait_idle>,
    pooled<pipeline_create>, pooled<root_create>, pooled<sampler_create>, pooled<heap_create>, pooled<allocation_info>, pooled<texture_view>,
    pooled<query_heap_create>, pooled<gpu_clock>, pooled<window_attach>, pooled<describe>, pooled<heap_memory>, pooled<texture_bytes>,
    pooled<texture_shared>, pooled<shared_event>,
};
static_assert(KGPU_DEVICE_INFO == 0 && KGPU_TEXTURE_CREATE == 1 && KGPU_BUFFER_CREATE == 2 && KGPU_RELEASE == 3 && KGPU_EXECUTE == 4 &&
                  KGPU_WAIT_IDLE == 5 && KGPU_PIPELINE_CREATE == 6 && KGPU_ROOT_CREATE == 7 && KGPU_SAMPLER_CREATE == 8 &&
                  KGPU_HEAP_CREATE == 9 && KGPU_ALLOCATION_INFO == 10 && KGPU_TEXTURE_VIEW == 11 && KGPU_QUERY_HEAP_CREATE == 12 && KGPU_CLOCK == 13 &&
                  KGPU_WINDOW_ATTACH == 14 && KGPU_DESCRIBE == 15 && KGPU_HEAP_MEMORY == 16 && KGPU_TEXTURE_BYTES == 17,
              "表的次序要和 kgpu_call 一样");
