// SPDX-License-Identifier: MIT
// DXIL 翻译的测试：不经 Wine、不经我们的 d3d12，直接拿 Metal 编翻出来的着色器，做 D3D12 探针里的三题，
// 打出和探针一样的行，和真 Windows 的答案逐字比：
//   三角形（triangle_draw、triangle_pixels）：顶点缓冲、输入布局、插值；
//   方块（quad_draw、quad_pixels）：按顶点号摆位置、根常量（常量缓冲）、纹理加采样器；
//   计算（compute_write）：线程号、常量缓冲、写结构缓冲。
// 着色器用仓库里的（tools/d3d12-probe/shaders/*_dxil.h，真 Windows 上 dxc 编的）；资源放在翻译给的号上。
//   test_shaders [真 Windows 的答案.tsv]
// 给了答案就逐字比，都对退出 0；没 Metal 设备退出 77（当跳过）。
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include "dxil.h"
#include "../../../tools/d3d12-probe/shaders/triangle_dxil.h"
#include "../../../tools/d3d12-probe/shaders/quad_dxil.h"
#include "../../../tools/d3d12-probe/shaders/compute_dxil.h"
#include <cstdio>
#include <string>
#include <vector>

static id<MTLDevice> device;
static id<MTLCommandQueue> queue;
static std::vector<std::string> lines;

static id<MTLFunction> compile(const char *what, const uint8_t *bytes, size_t size, kdxil::Shader &shader)
{
    std::string error;
    if (!kdxil::translate(bytes, size, shader, error)) {
        fprintf(stderr, "%s：翻不了：%s\n", what, error.c_str());
        return nil;
    }
    for (const std::string &missing : shader.missing) fprintf(stderr, "%s：还不会：%s\n", what, missing.c_str());
    if (!shader.missing.empty()) return nil;
    NSError *failed = nil;
    id<MTLLibrary> library = [device newLibraryWithSource:[NSString stringWithUTF8String:shader.msl.c_str()] options:nil error:&failed];
    if (!library) {
        fprintf(stderr, "%s：Metal 编不过：%s\n%s", what, failed.localizedDescription.UTF8String, shader.msl.c_str());
        return nil;
    }
    return [library newFunctionWithName:@"keainie_main"];
}

static const kdxil::Resource *find(const kdxil::Shader &shader, kdxil::ResourceClass cls, unsigned reg)
{
    for (const kdxil::Resource &r : shader.resources)
        if (r.cls == cls && r.lower == reg) return &r;
    return nullptr;
}

static id<MTLTexture> target_texture()
{
    MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm width:64 height:64 mipmapped:NO];
    td.usage = MTLTextureUsageRenderTarget;
    td.storageMode = MTLStorageModePrivate;
    return [device newTextureWithDescriptor:td];
}

// 64x64 的渲染目标清黑、画、拷回来，打两行：盖到的像素数、几个点
static void draw_and_read(const char *prefix, id<MTLRenderPipelineState> pipeline, const int (*points)[2], size_t count,
                          void (^draw)(id<MTLRenderCommandEncoder>))
{
    id<MTLTexture> target = target_texture();
    id<MTLBuffer> readback = [device newBufferWithLength:256 * 64 options:MTLResourceStorageModeShared];
    id<MTLCommandBuffer> commands = [queue commandBuffer];
    MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
    pass.colorAttachments[0].texture = target;
    pass.colorAttachments[0].loadAction = MTLLoadActionClear;
    pass.colorAttachments[0].storeAction = MTLStoreActionStore;
    pass.colorAttachments[0].clearColor = MTLClearColorMake(0, 0, 0, 1);
    id<MTLRenderCommandEncoder> encoder = [commands renderCommandEncoderWithDescriptor:pass];
    [encoder setRenderPipelineState:pipeline];
    [encoder setViewport:(MTLViewport){ 0, 0, 64, 64, 0, 1 }];
    [encoder setCullMode:MTLCullModeNone];
    draw(encoder);
    [encoder endEncoding];
    id<MTLBlitCommandEncoder> blit = [commands blitCommandEncoder];
    [blit copyFromTexture:target sourceSlice:0 sourceLevel:0 sourceOrigin:MTLOriginMake(0, 0, 0) sourceSize:MTLSizeMake(64, 64, 1)
                 toBuffer:readback destinationOffset:0 destinationBytesPerRow:256 destinationBytesPerImage:256 * 64];
    [blit endEncoding];
    [commands commit];
    [commands waitUntilCompleted];
    const uint8_t *bytes = (const uint8_t *)readback.contents;
    unsigned covered = 0;
    for (int y = 0; y < 64; y++)
        for (int x = 0; x < 64; x++) {
            const uint8_t *p = bytes + y * 256 + x * 4;
            if (p[0] || p[1] || p[2]) covered++;
        }
    char line[512];
    snprintf(line, sizeof line, "D3D12/%s_draw\tclose=00000000 wait=0 covered=%u removed=00000000", prefix, covered);
    lines.push_back(line);
    std::string said;
    for (size_t i = 0; i < count; i++) {
        const uint8_t *p = bytes + points[i][1] * 256 + points[i][0] * 4;
        char one[64];
        snprintf(one, sizeof one, "%s(%d,%d)=%u,%u,%u,%u", said.empty() ? "" : " ", points[i][0], points[i][1], p[0], p[1], p[2], p[3]);
        said += one;
    }
    lines.push_back(std::string("D3D12/") + prefix + "_pixels\t" + said);
}

static bool triangle()
{
    kdxil::Shader vs, ps;
    id<MTLFunction> vertex = compile("triangle_vs", triangle_vs_dxil, sizeof triangle_vs_dxil, vs);
    id<MTLFunction> fragment = compile("triangle_ps", triangle_ps_dxil, sizeof triangle_ps_dxil, ps);
    if (!vertex || !fragment) return false;
    // 输入布局照探针：POSITION 3 个浮点在 0，COLOR 4 个浮点在 12，一个顶点 28 字节。按语义名对到签名里的那一项
    MTLVertexDescriptor *layout = [MTLVertexDescriptor vertexDescriptor];
    for (const kdxil::Element &e : vs.inputs) {
        bool position = e.semantic == "POSITION";
        layout.attributes[e.id].format = position ? MTLVertexFormatFloat3 : MTLVertexFormatFloat4;
        layout.attributes[e.id].offset = position ? 0 : 12;
        layout.attributes[e.id].bufferIndex = 16;
    }
    layout.layouts[16].stride = 28;
    MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
    desc.vertexFunction = vertex;
    desc.fragmentFunction = fragment;
    desc.vertexDescriptor = layout;
    desc.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA8Unorm;
    NSError *failed = nil;
    id<MTLRenderPipelineState> pipeline = [device newRenderPipelineStateWithDescriptor:desc error:&failed];
    if (!pipeline) {
        fprintf(stderr, "三角形的管线建不出：%s\n", failed.localizedDescription.UTF8String);
        return false;
    }
    const float data[3][7] = {
        { -0.5f, -0.5f, 0.0f, 1.0f, 0.0f, 0.0f, 1.0f },
        { 0.0f, 0.5f, 0.0f, 0.0f, 1.0f, 0.0f, 1.0f },
        { 0.5f, -0.5f, 0.0f, 0.0f, 0.0f, 1.0f, 1.0f },
    };
    id<MTLBuffer> vertices = [device newBufferWithBytes:data length:sizeof data options:MTLResourceStorageModeShared];
    static const int points[][2] = { { 32, 32 }, { 32, 40 }, { 20, 46 }, { 32, 20 }, { 44, 46 }, { 5, 5 }, { 16, 47 }, { 47, 47 } };
    draw_and_read("triangle", pipeline, points, 8, ^(id<MTLRenderCommandEncoder> encoder) {
        [encoder setVertexBuffer:vertices offset:0 atIndex:16];
        [encoder drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
    });
    return true;
}

static bool quad()
{
    kdxil::Shader vs, ps;
    id<MTLFunction> vertex = compile("quad_vs", quad_vs_dxil, sizeof quad_vs_dxil, vs);
    id<MTLFunction> fragment = compile("quad_ps", quad_ps_dxil, sizeof quad_ps_dxil, ps);
    if (!vertex || !fragment) return false;
    const kdxil::Resource *tint = find(ps, kdxil::CLASS_CBV, 0), *picture = find(ps, kdxil::CLASS_SRV, 0), *nearest = find(ps, kdxil::CLASS_SAMPLER, 0);
    if (!tint || !picture || !nearest) {
        fprintf(stderr, "方块的像素着色器里没找到 b0、t0、s0\n");
        return false;
    }
    MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
    desc.vertexFunction = vertex;
    desc.fragmentFunction = fragment;
    desc.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA8Unorm;
    NSError *failed = nil;
    id<MTLRenderPipelineState> pipeline = [device newRenderPipelineStateWithDescriptor:desc error:&failed];
    if (!pipeline) {
        fprintf(stderr, "方块的管线建不出：%s\n", failed.localizedDescription.UTF8String);
        return false;
    }
    // 4x4 纹理，像素 (x,y) = (64x, 64y, 200, 255)；点采样、夹边；根常量 (0.5, 1, 1, 1)
    MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm width:4 height:4 mipmapped:NO];
    id<MTLTexture> texture = [device newTextureWithDescriptor:td];
    uint8_t texels[4][4][4];
    for (int y = 0; y < 4; y++)
        for (int x = 0; x < 4; x++) texels[y][x][0] = (uint8_t)(64 * x), texels[y][x][1] = (uint8_t)(64 * y), texels[y][x][2] = 200, texels[y][x][3] = 255;
    [texture replaceRegion:MTLRegionMake2D(0, 0, 4, 4) mipmapLevel:0 withBytes:texels bytesPerRow:16];
    MTLSamplerDescriptor *sd = [MTLSamplerDescriptor new];
    sd.minFilter = sd.magFilter = MTLSamplerMinMagFilterNearest;
    sd.sAddressMode = sd.tAddressMode = MTLSamplerAddressModeClampToEdge;
    id<MTLSamplerState> sampler = [device newSamplerStateWithDescriptor:sd];
    static const float colour[4] = { 0.5f, 1.0f, 1.0f, 1.0f };
    unsigned cb = tint->slot, tex = picture->slot, smp = nearest->slot;
    static const int points[][2] = { { 9, 9 }, { 20, 9 }, { 33, 20 }, { 54, 9 }, { 9, 54 }, { 54, 54 }, { 31, 32 }, { 4, 4 } };
    draw_and_read("quad", pipeline, points, 8, ^(id<MTLRenderCommandEncoder> encoder) {
        [encoder setFragmentBytes:colour length:sizeof colour atIndex:cb];
        [encoder setFragmentTexture:texture atIndex:tex];
        [encoder setFragmentSamplerState:sampler atIndex:smp];
        [encoder drawPrimitives:MTLPrimitiveTypeTriangleStrip vertexStart:0 vertexCount:4];
    });
    return true;
}

static bool compute()
{
    kdxil::Shader cs;
    id<MTLFunction> function = compile("compute_cs", compute_cs_dxil, sizeof compute_cs_dxil, cs);
    if (!function) return false;
    const kdxil::Resource *params = find(cs, kdxil::CLASS_CBV, 0), *output = find(cs, kdxil::CLASS_UAV, 0);
    if (!params || !output) {
        fprintf(stderr, "计算着色器里没找到 b0、u0\n");
        return false;
    }
    NSError *failed = nil;
    id<MTLComputePipelineState> pipeline = [device newComputePipelineStateWithFunction:function error:&failed];
    if (!pipeline) {
        fprintf(stderr, "计算管线建不出：%s\n", failed.localizedDescription.UTF8String);
        return false;
    }
    const unsigned count = 128;
    id<MTLBuffer> values = [device newBufferWithLength:count * 4 options:MTLResourceStorageModeShared];
    memset(values.contents, 0, count * 4);
    const uint32_t constants[4] = { 3, 7, 0, 0 };
    id<MTLCommandBuffer> commands = [queue commandBuffer];
    id<MTLComputeCommandEncoder> encoder = [commands computeCommandEncoder];
    [encoder setComputePipelineState:pipeline];
    [encoder setBytes:constants length:sizeof constants atIndex:params->slot];
    [encoder setBuffer:values offset:0 atIndex:output->slot];
    [encoder dispatchThreadgroups:MTLSizeMake(2, 1, 1) threadsPerThreadgroup:MTLSizeMake(cs.threads[0], cs.threads[1], cs.threads[2])];
    [encoder endEncoding];
    [commands commit];
    [commands waitUntilCompleted];
    const uint32_t *v = (const uint32_t *)values.contents;
    uint32_t sum = 0, mixed = 0;
    for (unsigned i = 0; i < count; i++) sum += v[i], mixed = mixed * 31 + v[i];
    char line[512];
    snprintf(line, sizeof line, "D3D12/compute_write\tclose=00000000 wait=0 [0]=%u [1]=%u [63]=%u [64]=%u [127]=%u sum=%u mixed=%08x removed=00000000", v[0], v[1],
             v[63], v[64], v[127], sum, mixed);
    lines.push_back(line);
    return true;
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        device = MTLCreateSystemDefaultDevice();
        if (!device) {
            printf("没有 Metal 设备，跳过\n");
            return 77;
        }
        queue = [device newCommandQueue];
        bool built = triangle();
        built = quad() && built;
        built = compute() && built;
        for (const std::string &line : lines) printf("%s\n", line.c_str());
        if (!built) return 1;
        if (argc < 2) return 0;
        FILE *f = fopen(argv[1], "rb");
        std::string text;
        char chunk[4096];
        size_t got;
        while (f && (got = fread(chunk, 1, sizeof chunk, f)) > 0) text.append(chunk, got);
        if (f) fclose(f);
        int wrong = 0;
        for (const std::string &line : lines)
            if (text.find(line + "\n") == std::string::npos) {
                printf("和真 Windows 不一样：%s\n", line.c_str());
                wrong++;
            }
        printf("着色器 %d / %zu\n", (int)lines.size() - wrong, lines.size());
        return wrong ? 1 : 0;
    }
}
