// SPDX-License-Identifier: MIT
// 离线把一批存下来的着色器（DXBC 容器里的 DXIL，一个文件一个）用我们的翻译器翻成 Metal 着色语言，每个写一份结果。
// 不开 Windows 程序、不用 GPU：翻译器改了以后，全量再翻一遍只要一分钟，和上一遍逐字节比（diff -r）就知道改动碰到了哪些着色器。
// 着色器从哪来：跑程序时给 KEAINIE_D3D12_DUMP=<Windows 文件夹>，我们的 d3d12 把管线没建成的那些着色器存进去。
// 存下来的是别人的程序的一部分，只放本机，不进仓库。
// 用法：translate <输出目录> <着色器文件>…
// 每个着色器写 <输出目录>/<文件名>.out：
//   第 1 行  ok=1 err= v=32 commutes=0   翻没翻成、出错的原因、要哪一版 Metal 着色语言（32 是 3.2）、换着次序做也一样的是哪种原子加 1
//   第 2 行  missing=甲|乙|        翻译器还不会的东西；空的就是全会
//   第 3 行起  翻出来的 Metal 着色语言
// 最后在标准输出打一行：翻译一共花的秒数（只算翻译，不算读写文件）。
#include "dxil.h"
#include <chrono>
#include <cstdio>
#include <string>
#include <vector>

int main(int argc, char **argv)
{
    if (argc < 3) {
        fprintf(stderr, "用法：translate <输出目录> <着色器文件>…\n");
        return 2;
    }
    std::string out = argv[1];
    double total = 0;
    int failed = 0;
    for (int i = 2; i < argc; i++) {
        FILE *file = fopen(argv[i], "rb");
        if (!file) {
            fprintf(stderr, "打不开 %s\n", argv[i]);
            failed++;
            continue;
        }
        std::vector<unsigned char> bytes;
        unsigned char block[65536];
        size_t got;
        while ((got = fread(block, 1, sizeof block, file)) > 0) bytes.insert(bytes.end(), block, block + got);
        fclose(file);
        auto started = std::chrono::steady_clock::now();
        kdxil::Shader shader;
        std::string error;
        bool ok = kdxil::translate(bytes.data(), bytes.size(), shader, error);
        total += std::chrono::duration<double>(std::chrono::steady_clock::now() - started).count();
        std::string name = argv[i];
        name = name.substr(name.rfind('/') + 1);
        FILE *to = fopen((out + "/" + name + ".out").c_str(), "wb");
        if (!to) {
            fprintf(stderr, "写不了 %s/%s.out\n", out.c_str(), name.c_str());
            return 1;
        }
        fprintf(to, "ok=%d err=%s v=%u commutes=%u\nmissing=", ok, error.c_str(), shader.msl_version, shader.commutes);
        for (const std::string &one : shader.missing) fprintf(to, "%s|", one.c_str());
        fprintf(to, "\n%s", shader.msl.c_str());
        fclose(to);
    }
    printf("%.3f\n", total);
    return failed ? 1 : 0;
}
