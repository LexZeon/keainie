// SPDX-License-Identifier: MIT
// Keainie 自己写的 D3D12 → Metal，Mac 那一半（约定见 ../kgpu.h）。只用 Metal 的公开接口（<Metal/Metal.h>）。
// 编成 dxgi.so、d3d12.so 两份（同一份代码），放在 dll 旁边的 <处理器>-unix 里；dll 照 Wine 的 unix 库那套办法过桥：
// 表 __wine_unix_call_funcs 里第几项就是 kgpu_call 的第几个，每项 `NTSTATUS (*)(void *)`。
// Objective-C++：着色器翻译（../dxil，C++）直接在这里调。
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include "../kgpu.h"
#include "../dxil/dxil.h"
#include <map>
#include <mutex>
#include <strings.h>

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
static std::mutex last_lock;

static uint64_t give(id object) { return (uint64_t)(uintptr_t)(__bridge_retained void *)object; }
static id borrow(uint64_t handle) { return (__bridge id)(void *)(uintptr_t)handle; }

// GPU 虚拟地址 → 缓冲：D3D12 的顶点缓冲、常量缓冲都按地址给，这里认回是哪个缓冲、偏多少
struct Range {
    uint64_t bytes;
    void *buffer; // 不持有：缓冲放掉时从表里拿掉
};
static std::map<uint64_t, Range> by_address;
static std::mutex address_lock;

static id<MTLBuffer> find_buffer(uint64_t address, uint64_t &offset)
{
    std::lock_guard<std::mutex> hold(address_lock);
    auto at = by_address.upper_bound(address);
    if (at == by_address.begin()) return nil;
    --at;
    if (address - at->first >= at->second.bytes) return nil;
    offset = address - at->first;
    return (__bridge id<MTLBuffer>)at->second.buffer;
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
        { 24, MTLVertexFormatUInt1010102Normalized, 4 },
        { 28, MTLVertexFormatUChar4Normalized, 4 }, { 30, MTLVertexFormatUChar4, 4 }, { 31, MTLVertexFormatChar4Normalized, 4 },
        { 32, MTLVertexFormatChar4, 4 },
        { 34, MTLVertexFormatHalf2, 4 },   { 35, MTLVertexFormatUShort2Normalized, 4 }, { 36, MTLVertexFormatUShort2, 4 },
        { 37, MTLVertexFormatShort2Normalized, 4 }, { 38, MTLVertexFormatShort2, 4 },
        { 41, MTLVertexFormatFloat, 4 },   { 42, MTLVertexFormatUInt, 4 },   { 43, MTLVertexFormatInt, 4 },
        { 54, MTLVertexFormatHalf, 2 },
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

static unsigned texture_create(void *raw)
{
    struct kgpu_texture_create *args = (struct kgpu_texture_create *)raw;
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
    struct kgpu_buffer_create *args = (struct kgpu_buffer_create *)raw;
    args->buffer = args->contents = args->gpu_address = 0;
    MTLResourceOptions options = args->cpu_visible ? MTLResourceStorageModeShared : MTLResourceStorageModePrivate;
    id<MTLBuffer> buffer = [device() newBufferWithLength:MAX(args->bytes, (uint64_t)1) options:options];
    if (!buffer) return STATUS_NO_MEMORY;
    if (args->cpu_visible) args->contents = (uint64_t)(uintptr_t)buffer.contents;
    args->gpu_address = buffer.gpuAddress;
    args->buffer = give(buffer);
    {
        std::lock_guard<std::mutex> hold(address_lock);
        by_address[args->gpu_address] = { MAX(args->bytes, (uint64_t)1), (__bridge void *)buffer };
    }
    return STATUS_SUCCESS;
}

static unsigned release_object(void *raw)
{
    struct kgpu_release *args = (struct kgpu_release *)raw;
    if (!args->object) return STATUS_SUCCESS;
    id object = borrow(args->object);
    if ([object conformsToProtocol:@protocol(MTLBuffer)]) {
        std::lock_guard<std::mutex> hold(address_lock);
        auto at = by_address.find(((id<MTLBuffer>)object).gpuAddress);
        if (at != by_address.end() && at->second.buffer == (__bridge void *)object) by_address.erase(at);
    }
    object = nil;
    CFRelease((void *)(uintptr_t)args->object);
    return STATUS_SUCCESS;
}

// ---- 管线状态 ----

// 类名在 build.sh 里按 dll 改成各自的（KeainiePipeline_d3d12 这样），两份 .so 同在一个进程也不撞
@interface KeainiePipeline : NSObject
@property(strong) id<MTLRenderPipelineState> state;
@property MTLCullMode cull;
@property MTLWinding front;
@property MTLTriangleFillMode fill;
@property MTLDepthClipMode clip;
@end
@implementation KeainiePipeline
@end

static void say(struct kgpu_pipeline_create *args, NSString *what)
{
    snprintf(args->error, sizeof args->error, "%s", what.UTF8String);
}

static id<MTLFunction> shader_function(struct kgpu_pipeline_create *args, const char *which, uint64_t bytes, uint64_t size, kdxil::Shader &shader)
{
    std::string error;
    if (!kdxil::translate((const void *)(uintptr_t)bytes, (size_t)size, shader, error)) {
        say(args, [NSString stringWithFormat:@"%s 翻不了：%s", which, error.c_str()]);
        return nil;
    }
    if (!shader.missing.empty()) {
        NSMutableString *all = [NSMutableString stringWithFormat:@"%s 翻译还不会：", which];
        for (const std::string &what : shader.missing) [all appendFormat:@"%s；", what.c_str()];
        say(args, all);
        return nil;
    }
    NSError *failed = nil;
    id<MTLLibrary> library = [device() newLibraryWithSource:[NSString stringWithUTF8String:shader.msl.c_str()] options:nil error:&failed];
    if (!library) {
        say(args, [NSString stringWithFormat:@"%s 翻出来的 Metal 编不过：%@", which, failed.localizedDescription]);
        return nil;
    }
    return [library newFunctionWithName:@"keainie_main"];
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

static unsigned pipeline_create(void *raw)
{
    struct kgpu_pipeline_create *args = (struct kgpu_pipeline_create *)raw;
    args->pipeline = 0;
    args->error[0] = 0;
    @autoreleasepool {
        kdxil::Shader vs, ps;
        if (!args->vs) {
            say(args, @"没有顶点着色器");
            return STATUS_NOT_SUPPORTED;
        }
        id<MTLFunction> vertex = shader_function(args, "顶点着色器", args->vs, args->vs_bytes, vs);
        if (!vertex) return STATUS_NOT_SUPPORTED;
        id<MTLFunction> fragment = nil;
        if (args->ps) {
            fragment = shader_function(args, "像素着色器", args->ps, args->ps_bytes, ps);
            if (!fragment) return STATUS_NOT_SUPPORTED;
        }
        // 输入布局：每一项按语义名（不分大小写）和编号对到顶点着色器的输入签名，签名第几项就是 Metal 的第几号属性
        MTLVertexDescriptor *layout = [MTLVertexDescriptor vertexDescriptor];
        const struct kgpu_input_element *elements = (const struct kgpu_input_element *)(uintptr_t)args->elements;
        uint32_t next_offset[KGPU_MAX_VERTEX_SLOTS] = {};
        bool slot_used[KGPU_MAX_VERTEX_SLOTS] = {};
        for (uint32_t i = 0; i < args->element_count; i++) {
            const struct kgpu_input_element &e = elements[i];
            const char *name = (const char *)(uintptr_t)e.semantic;
            uint32_t bytes;
            MTLVertexFormat format = vertex_format(e.dxgi_format, bytes);
            if (e.slot >= KGPU_MAX_VERTEX_SLOTS || format == MTLVertexFormatInvalid) {
                say(args, [NSString stringWithFormat:@"输入布局 %s：槽 %u 或格式 %u 还不认", name, e.slot, e.dxgi_format]);
                return STATUS_NOT_SUPPORTED;
            }
            uint32_t offset = e.offset == 0xffffffffu ? next_offset[e.slot] : e.offset;
            next_offset[e.slot] = offset + bytes;
            const kdxil::Element *match = nullptr;
            for (const kdxil::Element &input : vs.inputs) {
                unsigned index = input.indices.empty() ? 0 : input.indices[0];
                if (!strcasecmp(input.semantic.c_str(), name) && index == e.semantic_index) match = &input;
            }
            if (!match) continue; // 着色器不读的项：D3D12 允许布局里多给
            MTLVertexAttributeDescriptor *attribute = layout.attributes[match->id];
            attribute.format = format;
            attribute.offset = offset;
            attribute.bufferIndex = KGPU_VERTEX_BUFFER_BASE + e.slot;
            MTLVertexBufferLayoutDescriptor *buffer = layout.layouts[KGPU_VERTEX_BUFFER_BASE + e.slot];
            // 步长在 IASetVertexBuffers 时才给：用 Metal 的动态步长，画的时候和缓冲一起设
            buffer.stride = MTLBufferLayoutStrideDynamic;
            if (e.per_instance) {
                buffer.stepFunction = e.step_rate ? MTLVertexStepFunctionPerInstance : MTLVertexStepFunctionConstant;
                buffer.stepRate = e.step_rate;
            }
            slot_used[e.slot] = true;
        }
        for (const kdxil::Element &input : vs.inputs) {
            if (input.system_value != 0) continue; // 系统值（顶点号、实例号）不从缓冲来
            if (layout.attributes[input.id].format == MTLVertexFormatInvalid) {
                say(args, [NSString stringWithFormat:@"顶点着色器要的输入 %s%u 输入布局里没有", input.semantic.c_str(),
                                                     input.indices.empty() ? 0 : input.indices[0]]);
                return STATUS_INVALID_PARAMETER;
            }
        }
        MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
        desc.vertexFunction = vertex;
        desc.fragmentFunction = fragment;
        desc.vertexDescriptor = layout;
        desc.rasterSampleCount = MAX(args->sample_count, 1u);
        for (uint32_t i = 0; i < args->target_count && i < KGPU_MAX_TARGETS; i++) {
            MTLPixelFormat format = pixel_format(args->target_formats[i]);
            if (args->target_formats[i] && format == MTLPixelFormatInvalid) {
                say(args, [NSString stringWithFormat:@"渲染目标格式 %u 还不认", args->target_formats[i]]);
                return STATUS_NOT_SUPPORTED;
            }
            desc.colorAttachments[i].pixelFormat = format;
            desc.colorAttachments[i].writeMask = write_mask(args->write_masks[i]);
        }
        switch (args->topology_type) {
        case 1: desc.inputPrimitiveTopology = MTLPrimitiveTopologyClassPoint; break;
        case 2: desc.inputPrimitiveTopology = MTLPrimitiveTopologyClassLine; break;
        case 3: desc.inputPrimitiveTopology = MTLPrimitiveTopologyClassTriangle; break;
        default: break;
        }
        NSError *failed = nil;
        id<MTLRenderPipelineState> state = [device() newRenderPipelineStateWithDescriptor:desc error:&failed];
        if (!state) {
            say(args, [NSString stringWithFormat:@"Metal 建不出管线：%@", failed.localizedDescription]);
            return STATUS_INVALID_PARAMETER;
        }
        KeainiePipeline *pipeline = [KeainiePipeline new];
        pipeline.state = state;
        pipeline.cull = args->cull_mode == 2 ? MTLCullModeFront : args->cull_mode == 3 ? MTLCullModeBack : MTLCullModeNone;
        // D3D12 默认顺时针是正面（FrontCounterClockwise = FALSE）
        pipeline.front = args->front_counter_clockwise ? MTLWindingCounterClockwise : MTLWindingClockwise;
        pipeline.fill = args->wireframe ? MTLTriangleFillModeLines : MTLTriangleFillModeFill;
        pipeline.clip = args->depth_clip ? MTLDepthClipModeClip : MTLDepthClipModeClamp;
        args->pipeline = give(pipeline);
        (void)slot_used;
    }
    return STATUS_SUCCESS;
}

// ---- 执行一串命令 ----

// 录下来的状态：D3D12 的状态跟着命令列表走，Metal 的跟着编码器走；换编码器时把记下的再设一遍
struct Recorder {
    id<MTLCommandBuffer> commands;
    id<MTLRenderCommandEncoder> render;
    id<MTLBlitCommandEncoder> blit;
    kgpu_op_set_targets targets = {};
    KeainiePipeline *pipeline = nil;
    bool has_viewport = false, has_scissor = false;
    MTLViewport viewport = {};
    kgpu_op_scissor scissor = {};
    struct Vertex {
        id<MTLBuffer> buffer;
        uint64_t offset;
        uint32_t stride;
    } vertices[KGPU_MAX_VERTEX_SLOTS] = {};
    uint32_t width = 0, height = 0; // 当前渲染目标的大小（裁剪要夹在里面）

    void end_render()
    {
        if (render) [render endEncoding];
        render = nil;
    }
    void end_blit()
    {
        if (blit) [blit endEncoding];
        blit = nil;
    }
    id<MTLBlitCommandEncoder> blitter()
    {
        end_render();
        if (!blit) blit = [commands blitCommandEncoder];
        return blit;
    }
    void apply_scissor()
    {
        if (!render) return;
        MTLScissorRect rect = { 0, 0, width, height };
        if (has_scissor) {
            int32_t left = MAX(scissor.left, 0), top = MAX(scissor.top, 0);
            int32_t right = MIN(scissor.right, (int32_t)width), bottom = MIN(scissor.bottom, (int32_t)height);
            rect.x = (NSUInteger)MIN(left, (int32_t)width);
            rect.y = (NSUInteger)MIN(top, (int32_t)height);
            rect.width = right > left ? (NSUInteger)(right - left) : 0;
            rect.height = bottom > top ? (NSUInteger)(bottom - top) : 0;
        }
        [render setScissorRect:rect];
    }
    void apply_pipeline()
    {
        if (!render || !pipeline) return;
        [render setRenderPipelineState:pipeline.state];
        [render setCullMode:pipeline.cull];
        [render setFrontFacingWinding:pipeline.front];
        [render setTriangleFillMode:pipeline.fill];
        [render setDepthClipMode:pipeline.clip];
    }
    void apply_vertex(uint32_t slot)
    {
        if (!render || !vertices[slot].buffer) return;
        [render setVertexBuffer:vertices[slot].buffer offset:vertices[slot].offset attributeStride:vertices[slot].stride
                        atIndex:KGPU_VERTEX_BUFFER_BASE + slot];
    }
    // 画之前要有渲染编码器：按记下的渲染目标开一个（内容保留着画上去）
    bool renderer()
    {
        if (render) return true;
        end_blit();
        if (!targets.count) return false;
        MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
        for (uint32_t i = 0; i < targets.count && i < KGPU_MAX_TARGETS; i++) {
            if (!targets.textures[i]) continue;
            id<MTLTexture> texture = borrow(targets.textures[i]);
            pass.colorAttachments[i].texture = texture;
            pass.colorAttachments[i].level = targets.mips[i];
            pass.colorAttachments[i].slice = targets.layers[i];
            pass.colorAttachments[i].loadAction = MTLLoadActionLoad;
            pass.colorAttachments[i].storeAction = MTLStoreActionStore;
            if (!width) {
                width = (uint32_t)MAX(texture.width >> targets.mips[i], (NSUInteger)1);
                height = (uint32_t)MAX(texture.height >> targets.mips[i], (NSUInteger)1);
            }
        }
        render = [commands renderCommandEncoderWithDescriptor:pass];
        if (!render) return false;
        if (has_viewport) [render setViewport:viewport];
        apply_scissor();
        apply_pipeline();
        for (uint32_t slot = 0; slot < KGPU_MAX_VERTEX_SLOTS; slot++) apply_vertex(slot);
        return true;
    }
};

static MTLPrimitiveType primitive(uint32_t topology, bool &known)
{
    known = true;
    switch (topology) {
    case 1: return MTLPrimitiveTypePoint;
    case 2: return MTLPrimitiveTypeLine;
    case 3: return MTLPrimitiveTypeLineStrip;
    case 4: return MTLPrimitiveTypeTriangle;
    case 5: return MTLPrimitiveTypeTriangleStrip;
    default: known = false; return MTLPrimitiveTypeTriangle;
    }
}

static unsigned execute(void *raw)
{
    struct kgpu_execute *args = (struct kgpu_execute *)raw;
    args->error = 0;
    @autoreleasepool {
        Recorder r;
        r.commands = [queue() commandBuffer];
        const uint8_t *at = (const uint8_t *)(uintptr_t)args->stream, *end = at + args->bytes;
        while (at + sizeof(struct kgpu_op) <= end) {
            const struct kgpu_op *op = (const struct kgpu_op *)at;
            if (op->bytes < sizeof *op || at + op->bytes > end) {
                args->error = 1;
                break;
            }
            switch (op->op) {
            case KGPU_OP_CLEAR_COLOR: {
                const struct kgpu_op_clear_color *clear = (const struct kgpu_op_clear_color *)op;
                r.end_render();
                r.end_blit();
                // 清屏就是一个只有「载入时清掉」、什么都不画的渲染过程
                MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
                pass.colorAttachments[0].texture = borrow(clear->texture);
                pass.colorAttachments[0].level = clear->mip;
                pass.colorAttachments[0].slice = clear->layer;
                pass.colorAttachments[0].loadAction = MTLLoadActionClear;
                pass.colorAttachments[0].storeAction = MTLStoreActionStore;
                pass.colorAttachments[0].clearColor = MTLClearColorMake(clear->rgba[0], clear->rgba[1], clear->rgba[2], clear->rgba[3]);
                [[r.commands renderCommandEncoderWithDescriptor:pass] endEncoding];
                break;
            }
            case KGPU_OP_COPY_TEXTURE_TO_BUFFER: {
                const struct kgpu_op_copy_texture_to_buffer *copy = (const struct kgpu_op_copy_texture_to_buffer *)op;
                [r.blitter() copyFromTexture:borrow(copy->texture) sourceSlice:copy->layer sourceLevel:copy->mip
                                sourceOrigin:MTLOriginMake(copy->x, copy->y, 0) sourceSize:MTLSizeMake(copy->width, copy->height, 1)
                                    toBuffer:borrow(copy->buffer) destinationOffset:copy->buffer_offset
                      destinationBytesPerRow:copy->row_pitch destinationBytesPerImage:(NSUInteger)copy->row_pitch * copy->height];
                break;
            }
            case KGPU_OP_COPY_BUFFER_TO_TEXTURE: {
                const struct kgpu_op_copy_texture_to_buffer *copy = (const struct kgpu_op_copy_texture_to_buffer *)op;
                [r.blitter() copyFromBuffer:borrow(copy->buffer) sourceOffset:copy->buffer_offset sourceBytesPerRow:copy->row_pitch
                        sourceBytesPerImage:(NSUInteger)copy->row_pitch * copy->height sourceSize:MTLSizeMake(copy->width, copy->height, 1)
                                  toTexture:borrow(copy->texture) destinationSlice:copy->layer destinationLevel:copy->mip
                          destinationOrigin:MTLOriginMake(copy->x, copy->y, 0)];
                break;
            }
            case KGPU_OP_SET_TARGETS: {
                r.end_render();
                r.targets = *(const struct kgpu_op_set_targets *)op;
                r.width = r.height = 0;
                break;
            }
            case KGPU_OP_SET_PIPELINE:
                r.pipeline = borrow(((const struct kgpu_op_set_pipeline *)op)->pipeline);
                r.apply_pipeline();
                break;
            case KGPU_OP_VIEWPORT: {
                const struct kgpu_op_viewport *v = (const struct kgpu_op_viewport *)op;
                r.viewport = { v->x, v->y, v->width, v->height, v->min_depth, v->max_depth };
                r.has_viewport = true;
                if (r.render) [r.render setViewport:r.viewport];
                break;
            }
            case KGPU_OP_SCISSOR:
                r.scissor = *(const struct kgpu_op_scissor *)op;
                r.has_scissor = true;
                r.apply_scissor();
                break;
            case KGPU_OP_VERTEX_BUFFER: {
                const struct kgpu_op_vertex_buffer *v = (const struct kgpu_op_vertex_buffer *)op;
                if (v->slot >= KGPU_MAX_VERTEX_SLOTS) {
                    args->error = op->op;
                    break;
                }
                uint64_t offset = 0;
                id<MTLBuffer> buffer = v->address ? find_buffer(v->address, offset) : nil;
                if (v->address && !buffer) {
                    args->error = op->op;
                    break;
                }
                r.vertices[v->slot] = { buffer, offset, v->stride };
                r.apply_vertex(v->slot);
                break;
            }
            case KGPU_OP_DRAW: {
                const struct kgpu_op_draw *d = (const struct kgpu_op_draw *)op;
                bool known;
                MTLPrimitiveType type = primitive(d->topology, known);
                if (!known || !r.pipeline || !r.renderer()) {
                    args->error = op->op;
                    break;
                }
                [r.render drawPrimitives:type vertexStart:d->start_vertex vertexCount:d->vertex_count instanceCount:d->instance_count
                            baseInstance:d->start_instance];
                break;
            }
            default:
                args->error = op->op;
                break;
            }
            if (args->error) break;
            at += op->bytes;
        }
        r.end_render();
        r.end_blit();
        [r.commands commit];
        std::lock_guard<std::mutex> hold(last_lock);
        last_committed = r.commands;
    }
    return args->error ? STATUS_INVALID_PARAMETER : STATUS_SUCCESS;
}

static unsigned wait_idle(void *raw)
{
    (void)raw;
    id<MTLCommandBuffer> last;
    {
        std::lock_guard<std::mutex> hold(last_lock);
        last = last_committed;
    }
    [last waitUntilCompleted];
    return STATUS_SUCCESS;
}

typedef unsigned (*entry)(void *);
extern "C" __attribute__((visibility("default"))) const entry __wine_unix_call_funcs[KGPU_CALL_COUNT] = {
    device_info, texture_create, buffer_create, release_object, execute, wait_idle, pipeline_create,
};
static_assert(KGPU_DEVICE_INFO == 0 && KGPU_TEXTURE_CREATE == 1 && KGPU_BUFFER_CREATE == 2 && KGPU_RELEASE == 3 && KGPU_EXECUTE == 4 &&
                  KGPU_WAIT_IDLE == 5 && KGPU_PIPELINE_CREATE == 6,
              "表的次序要和 kgpu_call 一样");
