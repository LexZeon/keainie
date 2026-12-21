// SPDX-License-Identifier: MIT
// 查这台 Mac 的 GPU 这会儿好不好：八种大小的缓冲各填一次，再跑一次最小的计算着色器，每样说「好」或「坏」。
// 全好退出 0，有一样坏退出 1。只用公开的 Metal 接口，不认芯片型号。
// 为什么要有（手册 v5-43～58）：大批编着色器的程序被强停以后，整机的 GPU 会进一种坏状态（命令被拒，Internal Error 0x206），
// 连这么小的程序都做不成，要重启才好。跑比对、跑游戏之前之后各查一次，别把机器的毛病当成代码的。
#import <Metal/Metal.h>
#include <cstdio>
#include <initializer_list>

int main()
{
    int bad = 0;
    id<MTLDevice> device = MTLCreateSystemDefaultDevice();
    if (!device) {
        printf("没有 Metal 设备\n");
        return 1;
    }
    id<MTLCommandQueue> queue = [device newCommandQueue];
    for (unsigned size : { 64u, 128u, 256u, 512u, 1024u, 2048u, 4096u, 65536u }) {
        @autoreleasepool {
            id<MTLBuffer> buffer = [device newBufferWithLength:size options:0];
            id<MTLCommandBuffer> commands = [queue commandBuffer];
            id<MTLBlitCommandEncoder> blit = [commands blitCommandEncoder];
            [blit fillBuffer:buffer range:NSMakeRange(0, size) value:7];
            [blit endEncoding];
            [commands commit];
            [commands waitUntilCompleted];
            bool ok = !commands.error && buffer && ((unsigned char *)buffer.contents)[size - 1] == 7;
            printf("%6u 字节：%s\n", size, ok ? "好" : "坏");
            bad += !ok;
        }
    }
    NSError *error = nil;
    id<MTLLibrary> library =
        [device newLibraryWithSource:@"kernel void k(device uint *o [[buffer(0)]], uint i [[thread_position_in_grid]]) { o[i] = i + 1; }" options:nil error:&error];
    id<MTLFunction> function = [library newFunctionWithName:@"k"];
    id<MTLComputePipelineState> pipeline = function ? [device newComputePipelineStateWithFunction:function error:&error] : nil;
    if (!pipeline) {
        printf("计算：坏（建不出管线：%s）\n", error ? error.localizedDescription.UTF8String : "没有说原因");
        return 1;
    }
    id<MTLBuffer> buffer = [device newBufferWithLength:256 options:0];
    id<MTLCommandBuffer> commands = [queue commandBuffer];
    id<MTLComputeCommandEncoder> compute = [commands computeCommandEncoder];
    [compute setComputePipelineState:pipeline];
    [compute setBuffer:buffer offset:0 atIndex:0];
    [compute dispatchThreads:MTLSizeMake(64, 1, 1) threadsPerThreadgroup:MTLSizeMake(64, 1, 1)];
    [compute endEncoding];
    [commands commit];
    [commands waitUntilCompleted];
    unsigned last = ((unsigned *)buffer.contents)[63];
    bool ok = !commands.error && last == 64;
    printf("计算：%s，[63]=%u\n", ok ? "好" : (commands.error ? commands.error.localizedDescription.UTF8String : "坏"), last);
    bad += !ok;
    return bad ? 1 : 0;
}
