// SPDX-License-Identifier: MIT
// 把 translate 写出来的 .out 里的 Metal 着色语言交给系统编（程序运行时走的就是这条路：newLibraryWithSource），
// 看哪些编不过、每个花多久。翻译器改了生成的代码以后跑一遍：编不过的要是多了，就是改坏了；时间是「着色器第一次用」的那笔钱。
// 只用公开的 Metal 接口。缺东西的（第 2 行 missing= 不空）和没翻成的跳过。
// 用法：compile [--jobs 几个线程同时编，默认 1] [--pipeline 计算着色器再建一次计算管线] [--fresh 让系统的磁盘缓存帮不上]
//               [--each 每个打一行时间] [--size 按体积优化] <文件.out>…
//   --jobs 1 量的是一个一个编的时间；程序里是十几个线程一起编，要看那样多久就给 --jobs 14
//   系统会把编过的存在磁盘上，同样的源码第二次不到 2 毫秒；要量真编的时间给 --fresh（源码开头加一行随机注释）
// 输出：编不过的每个打文件名和头 600 个字的原因；最后一行是个数、线程时间合计、平均、最慢、墙钟、编不过几个。
// 都编过退出 0，有编不过的退出 1。
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <fstream>
#include <mutex>
#include <sstream>
#include <string>
#include <vector>

static double seconds_since(std::chrono::steady_clock::time_point from)
{
    return std::chrono::duration<double>(std::chrono::steady_clock::now() - from).count();
}

// 系统的话前面常常是几百行警告：挑头一条真正的错和它底下那行代码
static NSString *why(NSError *error)
{
    if (!error) return @"没给原因";
    NSArray<NSString *> *lines = [error.localizedDescription componentsSeparatedByString:@"\n"];
    for (NSUInteger i = 0; i < lines.count; i++)
        if ([lines[i] containsString:@"error:"]) return i + 1 < lines.count ? [NSString stringWithFormat:@"%@\n%@", lines[i], lines[i + 1]] : lines[i];
    return error.localizedDescription.length > 600 ? [error.localizedDescription substringToIndex:600] : error.localizedDescription;
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        int jobs = 1;
        bool pipeline = false, fresh = false, each = false, by_size = false;
        std::vector<const char *> files;
        for (int i = 1; i < argc; i++) {
            if (!strcmp(argv[i], "--jobs") && i + 1 < argc) jobs = atoi(argv[++i]);
            else if (!strcmp(argv[i], "--pipeline")) pipeline = true;
            else if (!strcmp(argv[i], "--fresh")) fresh = true;
            else if (!strcmp(argv[i], "--each")) each = true;
            else if (!strcmp(argv[i], "--size")) by_size = true;
            else if (!strncmp(argv[i], "--", 2)) {
                fprintf(stderr, "用法：compile [--jobs N] [--pipeline] [--fresh] [--each] [--size] <文件.out>…\n");
                return 2;
            } else files.push_back(argv[i]);
        }
        if (jobs < 1) jobs = 1;
        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        if (!device) {
            printf("没有 Metal 设备\n");
            return 77;
        }
        std::mutex print;
        std::atomic<size_t> next{ 0 };
        std::atomic<int> compiled{ 0 }, failed{ 0 }, pipelines{ 0 }, pipelines_failed{ 0 };
        __block double thread_seconds = 0, worst = 0, pipeline_seconds = 0;
        std::mutex *print_lock = &print;
        std::atomic<size_t> *cursor = &next;
        std::atomic<int> *compiled_at = &compiled, *failed_at = &failed, *pipelines_at = &pipelines, *pipelines_failed_at = &pipelines_failed;
        const std::vector<const char *> *all = &files;
        auto wall = std::chrono::steady_clock::now();
        dispatch_apply((size_t)jobs, dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^(size_t) {
            for (;;) {
                size_t at = (*cursor)++;
                if (at >= all->size()) return;
                @autoreleasepool {
                    const char *path = (*all)[at];
                    std::ifstream file(path);
                    std::stringstream whole;
                    whole << file.rdbuf();
                    std::string text = whole.str();
                    size_t first = text.find('\n');
                    size_t second = first == std::string::npos ? first : text.find('\n', first + 1);
                    if (second == std::string::npos || text.compare(0, 5, "ok=1 ") || text.compare(first + 1, second - first, "missing=\n")) continue;
                    std::string source = text.substr(second + 1);
                    size_t version_at = text.find(" v=");
                    unsigned version = version_at != std::string::npos && version_at < first ? (unsigned)atoi(text.c_str() + version_at + 3) : 0;
                    MTLCompileOptions *options = [MTLCompileOptions new];
                    if (version) options.languageVersion = (MTLLanguageVersion)(((version / 10) << 16) | (version % 10));
                    if (by_size) options.optimizationLevel = MTLLibraryOptimizationLevelSize;
                    if (fresh) source = "// " + std::to_string(arc4random()) + std::to_string(at) + "\n" + source;
                    auto started = std::chrono::steady_clock::now();
                    NSError *error = nil;
                    id<MTLLibrary> library = [device newLibraryWithSource:[NSString stringWithUTF8String:source.c_str()] options:options error:&error];
                    id<MTLFunction> function = [library newFunctionWithName:@"keainie_main"];
                    double took = seconds_since(started);
                    double pipeline_took = 0;
                    bool pipeline_tried = false, pipeline_ok = false;
                    if (pipeline && function && function.functionType == MTLFunctionTypeKernel) {
                        auto pipeline_started = std::chrono::steady_clock::now();
                        NSError *pipeline_error = nil;
                        pipeline_ok = [device newComputePipelineStateWithFunction:function error:&pipeline_error] != nil;
                        pipeline_took = seconds_since(pipeline_started);
                        pipeline_tried = true;
                        if (!pipeline_ok) error = pipeline_error;
                    }
                    std::lock_guard<std::mutex> hold(*print_lock);
                    (*compiled_at)++;
                    thread_seconds += took;
                    if (took > worst) worst = took;
                    if (pipeline_tried) {
                        (*pipelines_at)++;
                        pipeline_seconds += pipeline_took;
                        if (!pipeline_ok) (*pipelines_failed_at)++;
                    }
                    if (!function || (pipeline_tried && !pipeline_ok)) {
                        if (!function) (*failed_at)++;
                        printf("%s %s\n%s\n", function ? "管线建不成" : "编不过", path, why(error).UTF8String);
                    }
                    if (each) printf("每个 %s %.1f 毫秒%s\n", path, took * 1000, pipeline_tried ? [NSString stringWithFormat:@" 管线 %.1f 毫秒", pipeline_took * 1000].UTF8String : "");
                }
            }
        });
        int n = compiled.load();
        printf("%d 个，%d 个线程：线程时间合计 %.2f 秒，平均 %.1f 毫秒，最慢 %.0f 毫秒，墙钟 %.2f 秒，编不过 %d 个\n", n, jobs, thread_seconds,
               thread_seconds * 1000 / (n ? n : 1), worst * 1000, seconds_since(wall), failed.load());
        if (pipeline)
            printf("计算管线 %d 个：线程时间合计 %.2f 秒，平均 %.1f 毫秒，建不成 %d 个\n", pipelines.load(), pipeline_seconds,
                   pipeline_seconds * 1000 / (pipelines.load() ? pipelines.load() : 1), pipelines_failed.load());
        return failed.load() || pipelines_failed.load() ? 1 : 0;
    }
}
