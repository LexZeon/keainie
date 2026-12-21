// SPDX-License-Identifier: MIT
// 不开任何 Windows 程序，量「一个进程大批编着色器、建管线」对整机的影响：自己生成着色器（每个带随机数，系统的磁盘缓存帮不上），
// 几个线程同时编、建计算管线，建好的管线一直留着（游戏也是留着的）。套着 guard.sh 跑，看系统的着色器编译服务涨多少、内核报不报。
// 用法：stress <个数> [--threads 几个线程同时编，默认 8] [--statements 每个着色器几条语句，默认 400]
//              [--render 建渲染管线（顶点加片元），不给就是计算管线] [--keep-libraries 建完管线还留着库] [--drop-pipelines 管线建完就放] [--report 每几个打一行，默认 50] [--die-at K 建到第 K 个时自己强停（kill -9，模仿被强退）] [--hold 秒 建完以后留多久再退]
// 每 50 个（--report 改）打一行「建了 N 个 用时 S 秒」。只用公开的 Metal 接口。
#import <Metal/Metal.h>
#include <atomic>
#include <chrono>
#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <thread>
#include <unistd.h>
#include <vector>

static std::string source(unsigned index, unsigned statements, unsigned nonce)
{
    std::string text = "#include <metal_stdlib>\nusing namespace metal;\n// " + std::to_string(nonce) + " " + std::to_string(index) +
                       "\nkernel void work(device float *o [[buffer(0)]], uint i [[thread_position_in_grid]])\n{\n    float v0 = float(i) + " +
                       std::to_string(index % 997) + ".0f;\n";
    for (unsigned k = 1; k <= statements; k++)
        text += "    float v" + std::to_string(k) + " = v" + std::to_string(k - 1) + " * 1.0001f + sin(v" + std::to_string(k > 3 ? k - 3 : 0) + ");\n";
    text += "    o[i] = v" + std::to_string(statements) + ";\n}\n";
    text += "struct Out { float4 position [[position]]; float seed; };\nvertex Out vs(uint id [[vertex_id]])\n{\n    Out o;\n"
            "    o.position = float4(float(id & 1) * 4.0f - 1.0f, float(id >> 1) * 4.0f - 1.0f, 0.0f, 1.0f);\n    o.seed = float(id) + " +
            std::to_string(index % 991) + ".0f;\n    return o;\n}\nfragment float4 fs(Out in [[stage_in]])\n{\n    float v0 = in.seed;\n";
    for (unsigned k = 1; k <= statements; k++)
        text += "    float v" + std::to_string(k) + " = v" + std::to_string(k - 1) + " * 1.0001f + sin(v" + std::to_string(k > 3 ? k - 3 : 0) + ");\n";
    text += "    return float4(v" + std::to_string(statements) + ");\n}\n";
    return text;
}

int main(int argc, char **argv)
{
    if (argc < 2) {
        fprintf(stderr, "用法：stress <个数> [--threads N] [--statements N] [--keep-libraries] [--drop-pipelines] [--die-at K] [--hold 秒]\n");
        return 2;
    }
    unsigned total = (unsigned)atoi(argv[1]), threads = 8, statements = 400, die_at = 0, hold = 0, report = 50;
    bool keep_libraries = false, drop_pipelines = false, render = false;
    for (int i = 2; i < argc; i++) {
        bool more = i + 1 < argc;
        if (!strcmp(argv[i], "--threads") && more) threads = (unsigned)atoi(argv[++i]);
        else if (!strcmp(argv[i], "--statements") && more) statements = (unsigned)atoi(argv[++i]);
        else if (!strcmp(argv[i], "--die-at") && more) die_at = (unsigned)atoi(argv[++i]);
        else if (!strcmp(argv[i], "--hold") && more) hold = (unsigned)atoi(argv[++i]);
        else if (!strcmp(argv[i], "--report") && more) report = (unsigned)atoi(argv[++i]);
        else if (!strcmp(argv[i], "--keep-libraries")) keep_libraries = true;
        else if (!strcmp(argv[i], "--drop-pipelines")) drop_pipelines = true;
        else if (!strcmp(argv[i], "--render")) render = true;
        else {
            fprintf(stderr, "不认得 %s\n", argv[i]);
            return 2;
        }
    }
    id<MTLDevice> device = MTLCreateSystemDefaultDevice();
    if (!device) {
        fprintf(stderr, "没有 Metal 设备\n");
        return 1;
    }
    unsigned nonce = arc4random();
    std::atomic<unsigned> next{0}, built{0}, failed{0};
    std::mutex lock;
    NSMutableArray *pipelines = [NSMutableArray array], *libraries = [NSMutableArray array];
    auto start = std::chrono::steady_clock::now();
    std::vector<std::thread> workers;
    for (unsigned t = 0; t < (threads ? threads : 1); t++)
        workers.emplace_back([&] {
            for (;;) {
                unsigned index = next++;
                if (index >= total) return;
                @autoreleasepool {
                    NSError *error = nil;
                    id<MTLLibrary> library = [device newLibraryWithSource:@(source(index, statements, nonce).c_str()) options:nil error:&error];
                    id pipeline = nil;
                    if (render) {
                        MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
                        desc.vertexFunction = [library newFunctionWithName:@"vs"];
                        desc.fragmentFunction = [library newFunctionWithName:@"fs"];
                        desc.colorAttachments[0].pixelFormat = MTLPixelFormatBGRA8Unorm;
                        if (desc.vertexFunction && desc.fragmentFunction) pipeline = [device newRenderPipelineStateWithDescriptor:desc error:&error];
                    } else {
                        id<MTLFunction> function = [library newFunctionWithName:@"work"];
                        if (function) pipeline = [device newComputePipelineStateWithFunction:function error:&error];
                    }
                    if (!pipeline) {
                        if (!failed++) fprintf(stderr, "第 %u 个没建成：%s\n", index, error ? error.localizedDescription.UTF8String : "没有说原因");
                        continue;
                    }
                    unsigned count;
                    {
                        std::lock_guard<std::mutex> hold_lock(lock);
                        if (!drop_pipelines) [pipelines addObject:pipeline];
                        if (keep_libraries) [libraries addObject:library];
                        count = ++built;
                    }
                    if (count % (report ? report : 1) == 0 || count == total) {
                        double seconds = std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count();
                        printf("建了 %u 个 用时 %.1f 秒\n", count, seconds);
                        fflush(stdout);
                    }
                    if (die_at && count == die_at) {
                        printf("照 --die-at 强停自己\n");
                        fflush(stdout);
                        kill(getpid(), SIGKILL);
                    }
                }
            }
        });
    for (auto &worker : workers) worker.join();
    printf("完：建成 %u 个，没建成 %u 个\n", built.load(), failed.load());
    fflush(stdout);
    if (hold) sleep(hold);
    return failed ? 1 : 0;
}
