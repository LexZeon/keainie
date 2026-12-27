// SPDX-License-Identifier: MIT
// 照 Metal 的 MTLHeap、MTLBuffer.contents 和 getrusage(2)。不提交 GPU 工作。
// 对照 kk_private.h 和 mtl_heap.m，选同样的共享堆，另测合并写和匿名页。
#import <Metal/Metal.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <time.h>

enum { block = 128 * 1024, blocks = 512 };
static unsigned char push[2048], root[2240];

static void measure(const char *kind, unsigned char **mem, unsigned p, unsigned r) {
    unsigned step = (p + r + 63) & ~63u;
    unsigned n = (block + step - p - r) / step;
    for (int pass = 1; pass <= 3; pass++) {
        struct rusage a, b;
        getrusage(RUSAGE_SELF, &a);
        uint64_t start = clock_gettime_nsec_np(CLOCK_MONOTONIC);
        for (unsigned i = 0; i < blocks; ++i) {
            for (unsigned j = 0; j < n; ++j) {
                unsigned char *dst = mem[i] + j * step;
                push[0] = j;
                root[0] = i;
                memcpy(dst, push, p);
                memcpy(dst+p, root, r);
            }
        }
        uint64_t ns = clock_gettime_nsec_np(CLOCK_MONOTONIC) - start;
        getrusage(RUSAGE_SELF, &b);
        unsigned sum = 0;
        for (unsigned i = 0; i < blocks; ++i)
            sum += mem[i][(n-1)*step] + mem[i][p];
        printf("%s %u+%u 第%d遍 %u笔 %.1f ns/笔 minflt=%ld sum=%u\n",
               kind, p, r, pass, n*blocks, (double)ns/(n*blocks), b.ru_minflt-a.ru_minflt, sum);
    }
}

static int test(id<MTLDevice> dev, unsigned p, unsigned r, int mode) {
    unsigned char *mem[blocks];
    if (!dev) {
        void *ptr = mmap(NULL, block*blocks, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANON, -1, 0);
        if (ptr == MAP_FAILED) return 1;
        for (unsigned i = 0; i < blocks; ++i) mem[i] = (unsigned char *)ptr + i*block;
        measure("匿名", mem, p, r);
        return munmap(ptr, block*blocks);
    }
    MTLHeapDescriptor *desc = [MTLHeapDescriptor new];
    desc.type = MTLHeapTypePlacement;
    desc.resourceOptions = MTLResourceStorageModeShared | MTLResourceHazardTrackingModeUntracked |
        (mode ? MTLResourceCPUCacheModeWriteCombined : MTLResourceCPUCacheModeDefaultCache);
    desc.size = block;
    NSMutableArray * __attribute__((objc_precise_lifetime)) keep = [NSMutableArray new];
    for (unsigned i = 0; i < blocks; ++i) {
        id<MTLHeap> heap = [dev newHeapWithDescriptor:desc];
        id<MTLBuffer> buf = [heap newBufferWithLength:block options:desc.resourceOptions offset:0];
        if (!(mem[i] = buf.contents)) return 1;
        [keep addObject:heap];
        [keep addObject:buf];
    }
    measure(mode ? "合并写" : "默认", mem, p, r);
    return 0;
}

int main(void) {
    @autoreleasepool {
        id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
        if (!dev) puts("无 Metal 设备，只测匿名页");
        for (int m = -1; m < (dev ? 2 : 0); ++m) {
            id<MTLDevice> d = m < 0 ? nil : dev;
            if (test(d, 2048, 2240, m) || test(d, 80, 2240, m) || test(d, 80, 40, m)) return 1;
        }
    }
    return 0;
}
