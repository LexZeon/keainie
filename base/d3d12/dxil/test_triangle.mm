// SPDX-License-Identifier: MIT
// DXIL 翻译的测试：不经 Wine、不经我们的 d3d12，直接拿 Metal 编翻出来的两段着色器，画 D3D12 探针里那个三角形，
// 打出和探针一样的两行（triangle_draw 的盖到的像素数、triangle_pixels 的几个点），和真 Windows 的答案比。
// 着色器用仓库里那两段（tools/d3d12-probe/shaders/triangle_dxil.h，真 Windows 上 dxc 编的）。
//   test_triangle [真 Windows 的答案.tsv]
// 给了答案就逐字比这两行，对上退出 0；没 Metal 设备退出 77（当跳过）。
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include "dxil.h"
#include "../../../tools/d3d12-probe/shaders/triangle_dxil.h"
#include <cstdio>
#include <string>
#include <vector>

static std::vector<uint8_t> slurp(const char *path)
{
    std::vector<uint8_t> bytes;
    FILE *f = fopen(path, "rb");
    if (!f) return bytes;
    uint8_t buffer[4096];
    size_t got;
    while ((got = fread(buffer, 1, sizeof buffer, f)) > 0) bytes.insert(bytes.end(), buffer, buffer + got);
    fclose(f);
    return bytes;
}

static id<MTLFunction> compile(id<MTLDevice> device, const char *path, const uint8_t *bytes, size_t size, kdxil::Shader &shader)
{
    std::string error;
    if (!kdxil::translate(bytes, size, shader, error)) {
        fprintf(stderr, "%s：翻不了：%s\n", path, error.c_str());
        return nil;
    }
    for (const std::string &what : shader.missing) fprintf(stderr, "%s：还不会：%s\n", path, what.c_str());
    if (!shader.missing.empty()) return nil;
    NSError *failed = nil;
    id<MTLLibrary> library = [device newLibraryWithSource:[NSString stringWithUTF8String:shader.msl.c_str()] options:nil error:&failed];
    if (!library) {
        fprintf(stderr, "%s：Metal 编不过：%s\n%s", path, failed.localizedDescription.UTF8String, shader.msl.c_str());
        return nil;
    }
    return [library newFunctionWithName:@"keainie_main"];
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        if (!device) {
            printf("没有 Metal 设备，跳过\n");
            return 77;
        }
        kdxil::Shader vs, ps;
        id<MTLFunction> vertex = compile(device, "triangle_vs", triangle_vs_dxil, sizeof triangle_vs_dxil, vs);
        id<MTLFunction> fragment = compile(device, "triangle_ps", triangle_ps_dxil, sizeof triangle_ps_dxil, ps);
        if (!vertex || !fragment) return 1;

        // 输入布局照探针：POSITION 3 个浮点在 0，COLOR 4 个浮点在 12，一个顶点 28 字节。按语义名对到签名里的那一项
        MTLVertexDescriptor *layout = [MTLVertexDescriptor vertexDescriptor];
        for (const kdxil::Element &e : vs.inputs) {
            bool position = e.semantic == "POSITION";
            layout.attributes[e.id].format = position ? MTLVertexFormatFloat3 : MTLVertexFormatFloat4;
            layout.attributes[e.id].offset = position ? 0 : 12;
            layout.attributes[e.id].bufferIndex = 0;
        }
        layout.layouts[0].stride = 28;
        MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
        desc.vertexFunction = vertex;
        desc.fragmentFunction = fragment;
        desc.vertexDescriptor = layout;
        desc.colorAttachments[0].pixelFormat = MTLPixelFormatRGBA8Unorm;
        NSError *failed = nil;
        id<MTLRenderPipelineState> pipeline = [device newRenderPipelineStateWithDescriptor:desc error:&failed];
        if (!pipeline) {
            fprintf(stderr, "管线建不出：%s\n", failed.localizedDescription.UTF8String);
            return 1;
        }
        const float data[3][7] = {
            { -0.5f, -0.5f, 0.0f, 1.0f, 0.0f, 0.0f, 1.0f },
            { 0.0f, 0.5f, 0.0f, 0.0f, 1.0f, 0.0f, 1.0f },
            { 0.5f, -0.5f, 0.0f, 0.0f, 0.0f, 1.0f, 1.0f },
        };
        id<MTLBuffer> vertices = [device newBufferWithBytes:data length:sizeof data options:MTLResourceStorageModeShared];
        MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm width:64 height:64 mipmapped:NO];
        td.usage = MTLTextureUsageRenderTarget;
        td.storageMode = MTLStorageModePrivate;
        id<MTLTexture> target = [device newTextureWithDescriptor:td];
        id<MTLBuffer> readback = [device newBufferWithLength:256 * 64 options:MTLResourceStorageModeShared];
        id<MTLCommandQueue> queue = [device newCommandQueue];
        id<MTLCommandBuffer> commands = [queue commandBuffer];
        MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
        pass.colorAttachments[0].texture = target;
        pass.colorAttachments[0].loadAction = MTLLoadActionClear;
        pass.colorAttachments[0].storeAction = MTLStoreActionStore;
        pass.colorAttachments[0].clearColor = MTLClearColorMake(0, 0, 0, 1);
        id<MTLRenderCommandEncoder> draw = [commands renderCommandEncoderWithDescriptor:pass];
        [draw setRenderPipelineState:pipeline];
        [draw setViewport:(MTLViewport){ 0, 0, 64, 64, 0, 1 }];
        [draw setCullMode:MTLCullModeNone];
        [draw setVertexBuffer:vertices offset:0 atIndex:0];
        [draw drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
        [draw endEncoding];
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
        char lines[2][512];
        snprintf(lines[0], sizeof lines[0], "D3D12/triangle_draw\tclose=00000000 wait=0 covered=%u removed=00000000", covered);
        static const int points[][2] = { { 32, 32 }, { 32, 40 }, { 20, 46 }, { 32, 20 }, { 44, 46 }, { 5, 5 }, { 16, 47 }, { 47, 47 } };
        std::string said;
        for (const auto &point : points) {
            const uint8_t *p = bytes + point[1] * 256 + point[0] * 4;
            char one[64];
            snprintf(one, sizeof one, "%s(%d,%d)=%u,%u,%u,%u", said.empty() ? "" : " ", point[0], point[1], p[0], p[1], p[2], p[3]);
            said += one;
        }
        snprintf(lines[1], sizeof lines[1], "D3D12/triangle_pixels\t%s", said.c_str());
        printf("%s\n%s\n", lines[0], lines[1]);
        if (argc < 2) return 0;
        std::vector<uint8_t> answers = slurp(argv[1]);
        std::string text(answers.begin(), answers.end());
        int wrong = 0;
        for (const char *line : lines)
            if (text.find(std::string(line) + "\n") == std::string::npos) {
                printf("和真 Windows 不一样：%s\n", line);
                wrong++;
            }
        printf("三角形 %d / 2\n", 2 - wrong);
        return wrong ? 1 : 0;
    }
}
