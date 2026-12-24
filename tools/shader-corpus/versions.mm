// SPDX-License-Identifier: MIT
// 每份译文最低用哪一版 Metal 着色语言编得过，比翻译器报的（.out 头一行的 v=）低多少、快多少。苹果的编译器版本越新越贵：
// 光声明一种贴图类型，3.2 版要 50 毫秒，2.3 版 11 毫秒（手册 v5-90），所以翻译器该报用得到的最低一版。改了翻译器报版本的那段以后跑它。
// 用法：versions [--times 每样编几遍取最快的，默认 2] [--all 报得正好的也打] <文件.out>…     （.out 是 translate 写的，也收光是着色语言的 .metal，当成报了 3.2）
// 一行一个还能更低的：报的那版几毫秒 → 最低那版几毫秒。最后是合计和各版几个。编得过的版本不等于意思一样（有的写法新版才保证），改之前先看文档。
// 报的那一版自己都编不过的打出原因，退出 1。一个一个编，几万份的先抽样。
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <chrono>
#include <cstdio>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>

struct Version { unsigned number; MTLLanguageVersion language; };
static const Version versions[] = { { 23, MTLLanguageVersion2_3 }, { 24, MTLLanguageVersion2_4 }, { 30, MTLLanguageVersion3_0 }, { 31, MTLLanguageVersion3_1 }, { 32, MTLLanguageVersion3_2 } };

// 编几遍，答最快一遍的毫秒数；编不过答 -1。每遍加一行随机注释，系统存在磁盘上的帮不上
static double build(id<MTLDevice> device, const std::string &source, MTLLanguageVersion language, int times, NSString **why)
{
    double best = -1;
    for (int i = 0; i < times; i++) {
        MTLCompileOptions *options = [MTLCompileOptions new];
        options.languageVersion = language;
        const std::string text = source + "\n// " + std::to_string(arc4random()) + std::to_string(arc4random()) + "\n";
        NSError *error = nil;
        const auto start = std::chrono::steady_clock::now();
        id<MTLLibrary> library = [device newLibraryWithSource:@(text.c_str()) options:options error:&error];
        const double took = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - start).count();
        if (!library) {
            if (why) *why = error.localizedDescription;
            return -1;
        }
        if (best < 0 || took < best) best = took;
    }
    return best;
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        int times = 2, count = 0, bad = 0, lower = 0, at_version[5] = {};
        bool all = false;
        double told_ms = 0, lowest_ms = 0;
        std::vector<const char *> files;
        for (int i = 1; i < argc; i++) {
            if (!strcmp(argv[i], "--times") && i + 1 < argc) times = atoi(argv[++i]);
            else if (!strcmp(argv[i], "--all")) all = true;
            else if (!strncmp(argv[i], "--", 2)) files.clear(), i = argc;
            else files.push_back(argv[i]);
        }
        if (files.empty() || times < 1) {
            fprintf(stderr, "用法：versions [--times N] [--all] <文件.out>…\n");
            return 2;
        }
        id<MTLDevice> device = MTLCreateSystemDefaultDevice();
        if (!device) {
            printf("没有 Metal 设备\n");
            return 77;
        }
        for (const char *path : files) @autoreleasepool {
            std::ifstream file(path);
            std::stringstream whole;
            whole << file.rdbuf();
            std::string source = whole.str();
            unsigned told = 32;
            if (!source.compare(0, 3, "ok=")) {
                const size_t first = source.find('\n'), second = first == std::string::npos ? first : source.find('\n', first + 1);
                if (second == std::string::npos || source.compare(0, 5, "ok=1 ") || source.compare(first + 1, second - first, "missing=\n")) continue; // 没翻成的、缺东西的
                const size_t v = source.find(" v=");
                if (v != std::string::npos && v < first) told = (unsigned)atoi(source.c_str() + v + 3);
                source = source.substr(second + 1);
            }
            if (source.empty()) continue;
            int which = 0;
            while (which < 4 && versions[which].number != told) which++;
            NSString *why = nil;
            const double now = build(device, source, versions[which].language, times, &why);
            count++;
            if (now < 0) {
                bad++;
                printf("报的 %u.%u 版编不过 %s\n%s\n", told / 10, told % 10, path, [why substringToIndex:MIN(why.length, 600u)].UTF8String);
                continue;
            }
            int lowest = 0;
            double best = -1;
            while (lowest < which && (best = build(device, source, versions[lowest].language, times, nullptr)) < 0) lowest++;
            if (lowest == which) best = now;
            told_ms += now;
            lowest_ms += best;
            at_version[lowest]++;
            lower += lowest < which;
            if (all || lowest < which)
                printf("%7.1f（%u.%u）→ %7.1f（%u.%u） %s\n", now, versions[which].number / 10, versions[which].number % 10, best, versions[lowest].number / 10, versions[lowest].number % 10, path);
        }
        printf("%d 份，还能更低的 %d 份，编不过 %d 份；合计 %.0f → %.0f 毫秒；最低要", count, lower, bad, told_ms, lowest_ms);
        for (int i = 0; i < 5; i++) printf(" %u.%u 版 %d 份", versions[i].number / 10, versions[i].number % 10, at_version[i]);
        printf("\n");
        return bad ? 1 : 0;
    }
}
