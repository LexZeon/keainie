// SPDX-License-Identifier: MIT
// DXIL → Metal 着色语言（里程碑 M7b）。读 DXBC 容器里的 DXIL 段（LLVM 3.7 的位码），出一份 Metal 着色语言的源码和输入输出的样子。
// 依据只有公开文档：LLVM 的「LLVM Bitcode File Format」「LLVM Language Reference」，DirectXShaderCompiler 仓库里公开的 DXIL 说明（docs/DXIL.rst）。
// 不看微软的实现源码。放在 Mac 那一半：在 Mac 上直接编、直接测，不经 Wine；以后 Mac 那一半搬进原生进程，翻译也跟着原生。
#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

namespace kdxil {

enum Stage { STAGE_PIXEL = 0, STAGE_VERTEX = 1, STAGE_GEOMETRY = 2, STAGE_HULL = 3, STAGE_DOMAIN = 4, STAGE_COMPUTE = 5 };

// 签名里的一项（DXIL 说明「Signature Element」）
struct Element {
    unsigned id = 0;
    std::string semantic;          // 原样（D3D 按不分大小写比）
    std::vector<unsigned> indices; // 语义编号，几行就几个
    unsigned component_type = 0;   // 9 是 32 位浮点、4 是 32 位有符号、5 是 32 位无符号……（DXIL 的 ComponentType）
    unsigned system_value = 0;     // 0 是普通的、3 是 SV_Position、16 是 SV_Target……（DXIL 的 SemanticKind）
    unsigned interpolation = 0;    // 2 线性、4 线性不带透视……（DXIL 的 InterpolationMode）
    unsigned rows = 1, columns = 4, start_row = 0, start_column = 0;
};

struct Shader {
    Stage stage = STAGE_PIXEL;
    unsigned major = 6, minor = 0;
    std::string entry;            // 着色器里的函数名
    std::vector<Element> inputs, outputs;
    std::string msl;              // Metal 着色语言源码，入口函数叫 keainie_main
    std::vector<std::string> missing; // 还不会翻的东西，一样一行；不空就别用 msl
};

// 翻成功答 true；读坏了（不是 DXIL、位码对不上）答 false，error 说为什么
bool translate(const void *bytes, size_t size, Shader &shader, std::string &error);

} // namespace kdxil
