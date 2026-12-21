// SPDX-License-Identifier: MIT
// 最小重现（手册 v5-60）：同一个命令缓冲里，普通的计算过程后面跟一个「带时间戳采样缓冲」的计算过程，整个命令缓冲就失败
// （kIOGPUCommandBufferCallbackErrorOutOfMemory，里面的活全丢）；前面再有一个采样过程时，进程死后系统还可能收不回它名下的服务
// （着色器编译服务一直占着内存，重启才清）。我们的 D3D12 原来就是这样采时间戳的，影之刃零每次开都踩中；改成把采样挂在拷贝过程上就没事。
// 留着这个程序：换了系统版本以后跑一遍，看毛病还在不在；改采时间戳的做法以前先在这里试次序。只用公开的 Metal 接口。
// 用法：repro-timestamp-pass [--order 次序，默认 scs] [--repeat 几遍，默认 1] [--separate 每个过程各用一个命令缓冲] [--hold 跑完等几秒再退，默认 0]
//   次序是一串字母：s 采样挂在计算过程上，S 采样挂在拷贝过程上，c 普通计算过程（调一次），e 普通计算过程（只设管线、绑，不调），
//                   b 普通拷贝过程，r 普通渲染过程（清一张小纹理）
// 命令缓冲都跑成了退出 0，有失败的退出 1 并说原因。要看「收不收回」，套着 guard.sh 跑并带 --hold：
//   tools/gpu-health/guard.sh --seconds 3 -- target/gpu-health/repro-timestamp-pass --order scs --hold 60
// 这台机器上量到的（2026-12-20）：cs、es、scs、sbcs 失败；sc、se、ss、cc、bs、sb、rs、sbs、srs 成；采样挂在拷贝过程上的 cS、bS、rS、ScS、SbS、SrS、ScbS、
// ScbrS 连跑 200 遍都成；scs 跑完被杀，试了十来次有 3 次系统收不回，不是每次都出。
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <unistd.h>

static id<MTLComputePipelineState> make(id<MTLDevice> device, NSString *source, NSString *name)
{
    NSError *error = nil;
    id<MTLLibrary> library = [device newLibraryWithSource:source options:nil error:&error];
    return library ? [device newComputePipelineStateWithFunction:[library newFunctionWithName:name] error:&error] : nil;
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        const char *order = "scs";
        int repeat = 1, hold = 0;
        const unsigned count = 4096;
        bool separate = false;
        for (int i = 1; i < argc; i++) {
            bool more = i + 1 < argc;
            if (!strcmp(argv[i], "--order") && more) order = argv[++i];
            else if (!strcmp(argv[i], "--repeat") && more) repeat = atoi(argv[++i]);
            else if (!strcmp(argv[i], "--hold") && more) hold = atoi(argv[++i]);
            else if (!strcmp(argv[i], "--separate")) separate = true;
            else {
                fprintf(stderr, "用法：repro-timestamp-pass [--order scs] [--repeat N] [--separate] [--hold 秒]\n");
                return 2;
            }
        }
        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        id<MTLCommandQueue> queue = [device newCommandQueue];
        id<MTLCounterSet> timestamps;
        for (id<MTLCounterSet> set in device.counterSets)
            if ([set.name isEqualToString:MTLCommonCounterSetTimestamp]) timestamps = set;
        MTLCounterSampleBufferDescriptor *desc = [MTLCounterSampleBufferDescriptor new];
        desc.counterSet = timestamps;
        desc.sampleCount = count;
        desc.storageMode = MTLStorageModeShared;
        NSError *error = nil;
        id<MTLCounterSampleBuffer> samples = timestamps ? [device newCounterSampleBufferWithDescriptor:desc error:&error] : nil;
        id<MTLComputePipelineState> tick = make(device, @"kernel void tick(device uint *t [[buffer(0)]]) { t[0] += 1u; }", @"tick");
        id<MTLComputePipelineState> work = make(device, @"kernel void work(device uint *t [[buffer(0)]], uint g [[thread_position_in_grid]]) { t[g] = g; }", @"work");
        id<MTLBuffer> tick_buffer = [device newBufferWithLength:16 options:MTLResourceStorageModePrivate];
        id<MTLBuffer> work_buffer = [device newBufferWithLength:4096 options:MTLResourceStorageModePrivate];
        id<MTLBuffer> other = [device newBufferWithLength:4096 options:MTLResourceStorageModePrivate];
        MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatRGBA8Unorm width:16 height:16 mipmapped:NO];
        td.usage = MTLTextureUsageRenderTarget;
        td.storageMode = MTLStorageModePrivate;
        id<MTLTexture> target = [device newTextureWithDescriptor:td];
        if (!samples || !tick || !work || !tick_buffer || !work_buffer || !other || !target) {
            printf("准备不成（这台机器没有时间戳采样，或者建不出管线）\n");
            return 2;
        }
        unsigned index = 0;
        int failed = 0;
        NSString *problem = nil;
        for (int n = 0; n < repeat; n++) {
            NSMutableArray<id<MTLCommandBuffer>> *all = [NSMutableArray array];
            id<MTLCommandBuffer> commands = [queue commandBuffer];
            [all addObject:commands];
            for (const char *at = order; *at; at++) {
                if (separate && at != order) {
                    [commands commit];
                    commands = [queue commandBuffer];
                    [all addObject:commands];
                }
                if (*at == 's') {
                    MTLComputePassDescriptor *pass = [MTLComputePassDescriptor computePassDescriptor];
                    pass.sampleBufferAttachments[0].sampleBuffer = samples;
                    pass.sampleBufferAttachments[0].startOfEncoderSampleIndex = MTLCounterDontSample;
                    pass.sampleBufferAttachments[0].endOfEncoderSampleIndex = index++ % count;
                    id<MTLComputeCommandEncoder> encoder = [commands computeCommandEncoderWithDescriptor:pass];
                    [encoder setComputePipelineState:tick];
                    [encoder setBuffer:tick_buffer offset:0 atIndex:0];
                    [encoder dispatchThreads:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(1, 1, 1)];
                    [encoder endEncoding];
                } else if (*at == 'S') {
                    MTLBlitPassDescriptor *pass = [MTLBlitPassDescriptor blitPassDescriptor];
                    pass.sampleBufferAttachments[0].sampleBuffer = samples;
                    pass.sampleBufferAttachments[0].startOfEncoderSampleIndex = MTLCounterDontSample;
                    pass.sampleBufferAttachments[0].endOfEncoderSampleIndex = index++ % count;
                    id<MTLBlitCommandEncoder> blit = [commands blitCommandEncoderWithDescriptor:pass];
                    [blit fillBuffer:tick_buffer range:NSMakeRange(0, 16) value:0];
                    [blit endEncoding];
                } else if (*at == 'c' || *at == 'e') {
                    id<MTLComputeCommandEncoder> encoder = [commands computeCommandEncoder];
                    [encoder setComputePipelineState:work];
                    [encoder setBuffer:work_buffer offset:0 atIndex:0];
                    if (*at == 'c') [encoder dispatchThreadgroups:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(64, 1, 1)];
                    [encoder endEncoding];
                } else if (*at == 'b') {
                    id<MTLBlitCommandEncoder> blit = [commands blitCommandEncoder];
                    [blit copyFromBuffer:work_buffer sourceOffset:0 toBuffer:other destinationOffset:0 size:4096];
                    [blit endEncoding];
                } else if (*at == 'r') {
                    MTLRenderPassDescriptor *pass = [MTLRenderPassDescriptor renderPassDescriptor];
                    pass.colorAttachments[0].texture = target;
                    pass.colorAttachments[0].loadAction = MTLLoadActionClear;
                    pass.colorAttachments[0].storeAction = MTLStoreActionStore;
                    [[commands renderCommandEncoderWithDescriptor:pass] endEncoding];
                } else {
                    fprintf(stderr, "次序里不认识的字母：%c\n", *at);
                    return 2;
                }
            }
            [commands commit];
            for (id<MTLCommandBuffer> one in all) {
                [one waitUntilCompleted];
                if (one.status != MTLCommandBufferStatusCompleted) {
                    failed++;
                    if (one.error) problem = one.error.localizedDescription;
                }
            }
        }
        if (failed) printf("次序 %s 跑 %d 遍：%d 个命令缓冲失败，%s\n", order, repeat, failed, problem ? problem.UTF8String : "没给原因");
        else printf("次序 %s 跑 %d 遍：都成了\n", order, repeat);
        fflush(stdout);
        if (hold > 0) sleep((unsigned)hold);
        return failed ? 1 : 0;
    }
}
