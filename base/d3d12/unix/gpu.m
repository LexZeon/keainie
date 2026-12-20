// SPDX-License-Identifier: MIT
// Keainie 自己写的 D3D12 → Metal，Mac 那一半（约定见 ../kgpu.h）。只用 Metal 的公开接口（<Metal/Metal.h>）。
// 编成 dxgi.so、d3d12.so 两份（同一份代码），放在 dll 旁边的 <处理器>-unix 里；dll 照 Wine 的 unix 库那套办法过桥：
// 表 __wine_unix_call_funcs 里第几项就是 kgpu_call 的第几个，每项 `NTSTATUS (*)(void *)`。
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include "../kgpu.h"

#define STATUS_SUCCESS 0u
#define STATUS_INVALID_PARAMETER 0xC000000Du
#define STATUS_NO_MEMORY 0xC0000017u
#define STATUS_NOT_SUPPORTED 0xC00000BBu

static id<MTLDevice> device(void)
{
    static id<MTLDevice> one;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ one = MTLCreateSystemDefaultDevice(); });
    return one;
}

static id<MTLCommandQueue> queue(void)
{
    static id<MTLCommandQueue> one;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ one = [device() newCommandQueue]; });
    return one;
}

// 最后交出去的那个命令缓冲：等它画完，前面的也都画完了（同一个队列按次序）
static id<MTLCommandBuffer> last_committed;
static NSLock *last_lock;

static uint64_t give(id object) { return (uint64_t)(uintptr_t)(__bridge_retained void *)object; }
static id borrow(uint64_t handle) { return (__bridge id)(void *)(uintptr_t)handle; }

static unsigned device_info(void *raw)
{
    struct kgpu_device_info *info = raw;
    memset(info, 0, sizeof *info);
    id<MTLDevice> dev = device();
    if (!dev) return STATUS_SUCCESS;
    info->found = 1;
    NSString *name = dev.name;
    NSUInteger length = MIN(name.length, (NSUInteger)127);
    [name getCharacters:info->name range:NSMakeRange(0, length)];
    info->recommended_bytes = dev.recommendedMaxWorkingSetSize;
    info->registry_id = dev.registryID;
    info->unified_memory = dev.hasUnifiedMemory;
    info->argument_buffers = (uint32_t)dev.argumentBuffersSupport;
    return STATUS_SUCCESS;
}

// DXGI_FORMAT 的数 → Metal 的像素格式。数照公开文档「DXGI_FORMAT enumeration」；先放探针和最常见的几种，用到再加。
static MTLPixelFormat pixel_format(uint32_t dxgi)
{
    switch (dxgi) {
    case 2: return MTLPixelFormatRGBA32Float;    // R32G32B32A32_FLOAT
    case 10: return MTLPixelFormatRGBA16Float;   // R16G16B16A16_FLOAT
    case 24: return MTLPixelFormatRGB10A2Unorm;  // R10G10B10A2_UNORM
    case 28: return MTLPixelFormatRGBA8Unorm;    // R8G8B8A8_UNORM
    case 29: return MTLPixelFormatRGBA8Unorm_sRGB;
    case 41: return MTLPixelFormatR32Float;      // R32_FLOAT
    case 61: return MTLPixelFormatR8Unorm;       // R8_UNORM
    case 87: return MTLPixelFormatBGRA8Unorm;    // B8G8R8A8_UNORM
    case 91: return MTLPixelFormatBGRA8Unorm_sRGB;
    default: return MTLPixelFormatInvalid;
    }
}

static unsigned texture_create(void *raw)
{
    struct kgpu_texture_create *args = raw;
    args->texture = 0;
    MTLPixelFormat format = pixel_format(args->dxgi_format);
    if (format == MTLPixelFormatInvalid || args->dimension != 2) return STATUS_NOT_SUPPORTED;
    MTLTextureDescriptor *desc = [MTLTextureDescriptor new];
    desc.textureType = args->depth_or_layers > 1 ? MTLTextureType2DArray : MTLTextureType2D;
    desc.pixelFormat = format;
    desc.width = args->width;
    desc.height = args->height;
    desc.arrayLength = MAX(args->depth_or_layers, 1u);
    desc.mipmapLevelCount = MAX(args->mips, 1u);
    desc.storageMode = MTLStorageModePrivate;
    MTLTextureUsage use = MTLTextureUsageShaderRead;
    if (args->use & KGPU_USE_RENDER_TARGET) use |= MTLTextureUsageRenderTarget;
    if (args->use & KGPU_USE_SHADER_WRITE) use |= MTLTextureUsageShaderWrite;
    desc.usage = use;
    id<MTLTexture> texture = [device() newTextureWithDescriptor:desc];
    if (!texture) return STATUS_NO_MEMORY;
    args->texture = give(texture);
    return STATUS_SUCCESS;
}

static unsigned buffer_create(void *raw)
{
    struct kgpu_buffer_create *args = raw;
    args->buffer = args->contents = 0;
    MTLResourceOptions options = args->cpu_visible ? MTLResourceStorageModeShared : MTLResourceStorageModePrivate;
    id<MTLBuffer> buffer = [device() newBufferWithLength:MAX(args->bytes, (uint64_t)1) options:options];
    if (!buffer) return STATUS_NO_MEMORY;
    if (args->cpu_visible) args->contents = (uint64_t)(uintptr_t)buffer.contents;
    args->buffer = give(buffer);
    return STATUS_SUCCESS;
}

static unsigned release_object(void *raw)
{
    struct kgpu_release *args = raw;
    if (args->object) CFRelease((void *)(uintptr_t)args->object);
    return STATUS_SUCCESS;
}

static unsigned execute(void *raw)
{
    struct kgpu_execute *args = raw;
    args->error = 0;
    @autoreleasepool {
        id<MTLCommandBuffer> commands = [queue() commandBuffer];
        id<MTLBlitCommandEncoder> blit = nil;
        const uint8_t *at = (const uint8_t *)(uintptr_t)args->stream, *end = at + args->bytes;
        while (at + sizeof(struct kgpu_op) <= end) {
            const struct kgpu_op *op = (const struct kgpu_op *)at;
            if (op->bytes < sizeof *op || at + op->bytes > end) { args->error = 1; break; }
            switch (op->op) {
            case KGPU_OP_CLEAR_COLOR: {
                const struct kgpu_op_clear_color *clear = (const void *)op;
                if (blit) { [blit endEncoding]; blit = nil; }
                // 清屏就是一个只有「载入时清掉」、什么都不画的渲染过程
                MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
                pass.colorAttachments[0].texture = borrow(clear->texture);
                pass.colorAttachments[0].level = clear->mip;
                pass.colorAttachments[0].slice = clear->layer;
                pass.colorAttachments[0].loadAction = MTLLoadActionClear;
                pass.colorAttachments[0].storeAction = MTLStoreActionStore;
                pass.colorAttachments[0].clearColor = MTLClearColorMake(clear->rgba[0], clear->rgba[1], clear->rgba[2], clear->rgba[3]);
                [[commands renderCommandEncoderWithDescriptor:pass] endEncoding];
                break;
            }
            case KGPU_OP_COPY_TEXTURE_TO_BUFFER: {
                const struct kgpu_op_copy_texture_to_buffer *copy = (const void *)op;
                if (!blit) blit = [commands blitCommandEncoder];
                [blit copyFromTexture:borrow(copy->texture) sourceSlice:copy->layer sourceLevel:copy->mip
                         sourceOrigin:MTLOriginMake(copy->x, copy->y, 0) sourceSize:MTLSizeMake(copy->width, copy->height, 1)
                             toBuffer:borrow(copy->buffer) destinationOffset:copy->buffer_offset
                    destinationBytesPerRow:copy->row_pitch destinationBytesPerImage:(NSUInteger)copy->row_pitch * copy->height];
                break;
            }
            case KGPU_OP_COPY_BUFFER_TO_TEXTURE: {
                const struct kgpu_op_copy_texture_to_buffer *copy = (const void *)op;
                if (!blit) blit = [commands blitCommandEncoder];
                [blit copyFromBuffer:borrow(copy->buffer) sourceOffset:copy->buffer_offset sourceBytesPerRow:copy->row_pitch
                    sourceBytesPerImage:(NSUInteger)copy->row_pitch * copy->height sourceSize:MTLSizeMake(copy->width, copy->height, 1)
                              toTexture:borrow(copy->texture) destinationSlice:copy->layer destinationLevel:copy->mip
                      destinationOrigin:MTLOriginMake(copy->x, copy->y, 0)];
                break;
            }
            default:
                args->error = op->op;
                break;
            }
            if (args->error) break;
            at += op->bytes;
        }
        if (blit) [blit endEncoding];
        [commands commit];
        [last_lock lock];
        last_committed = commands;
        [last_lock unlock];
    }
    return args->error ? STATUS_INVALID_PARAMETER : STATUS_SUCCESS;
}

static unsigned wait_idle(void *raw)
{
    (void)raw;
    [last_lock lock];
    id<MTLCommandBuffer> last = last_committed;
    [last_lock unlock];
    [last waitUntilCompleted];
    return STATUS_SUCCESS;
}

__attribute__((constructor)) static void start(void) { last_lock = [NSLock new]; }

typedef unsigned (*entry)(void *);
__attribute__((visibility("default"))) const entry __wine_unix_call_funcs[KGPU_CALL_COUNT] = {
    [KGPU_DEVICE_INFO] = device_info, [KGPU_TEXTURE_CREATE] = texture_create, [KGPU_BUFFER_CREATE] = buffer_create,
    [KGPU_RELEASE] = release_object,  [KGPU_EXECUTE] = execute,               [KGPU_WAIT_IDLE] = wait_idle,
};
