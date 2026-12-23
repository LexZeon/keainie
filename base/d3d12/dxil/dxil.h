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

// 着色器用到的一种资源（DXIL 说明「Resource Metadata」，`!dx.resources` 里的一项），和翻出来的 Metal 里放在第几号
enum ResourceClass { CLASS_SRV = 0, CLASS_UAV = 1, CLASS_CBV = 2, CLASS_SAMPLER = 3 };
struct Resource {
    ResourceClass cls = CLASS_SRV;
    unsigned id = 0;           // 同一类里的第几个（CreateHandle 的 rangeId）
    unsigned space = 0, lower = 0, count = 1; // 寄存器空间、起始寄存器、几个（0xffffffff 是不限）
    unsigned shape = 0;        // DXIL 的 ResourceKind：2 是二维纹理、11 是原始缓冲、12 是结构缓冲、13 是常量缓冲……
    unsigned element = 0;      // 纹理、类型缓冲里一个元素的分量类型（同 Element::component_type）
    unsigned stride = 0;       // 结构缓冲一项几个字节；常量缓冲是总字节数
    bool buffer = false;       // 在 Metal 里是缓冲（[[buffer]]），否则是纹理（[[texture]]）或采样器（[[sampler]]）
    unsigned slot = 0;         // Metal 里的号：缓冲、纹理、采样器各自从 0 数
    bool sized = false;        // 着色器问了这个缓冲有多大（GetDimensions）：绑的时候把视图的字节数填进 TYPED_SHIFT_SLOT 那个数组
    std::string heap;          // 着色器模型 6.6 从描述符堆里按下标取的（ResourceDescriptorHeap[i]）：描述符那一格的写法；不绑，经堆读
    bool depth = false;        // 被比较采样（SampleCmp）过：声明成 Metal 的深度纹理，只有深度纹理有 sample_compare；读出来只有一个分量
    int more = -1;             // 不直接绑、放进参数缓冲（MORE_SLOT）的第几项：第 16 个起的采样器、第 9 张起的可读写纹理；-1 是直接绑
};

// 无绑定（着色器模型 6.6）：描述符堆在 GPU 上是一串 32 字节的格子（kgpu.h 的 kgpu_descriptor），开头 8 字节是纹理、采样器的
// gpuResourceID 或缓冲的 GPU 地址，第 24 字节起是视图的字节数，第 28 字节起是种类、格式、mip、类型缓冲凑整多出来的元素数。
// 着色器按资源的样子用几种视角读同一块堆，每种视角占一个缓冲槽，从 HEAP_SLOT_TOP 往下排（像素、计算着色器；顶点着色器还不支持）
constexpr unsigned HEAP_SLOT_TOP = 28, HEAP_SLOT_BOTTOM = 16;
struct HeapView {
    unsigned slot = 0;
    bool samplers = false; // 采样器堆，否则是资源堆（CBV、SRV、UAV）
};

// 类型缓冲（Buffer<T>）在 Metal 里是纹理缓冲，起点要按 16 字节对齐，D3D12 只按一个元素对齐：
// 视图从凑整的地方起，多出来的几个元素经这个缓冲槽告诉着色器（一个 uint 数组，按纹理槽排）
constexpr unsigned TYPED_SHIFT_SLOT = 30;
// 同一个数组从这一格起放原始、结构缓冲视图的字节数（按缓冲槽排）；顶点缓冲占了 16 到 29 号槽，没有别的空槽
constexpr unsigned BUFFER_SIZE_BASE = 64;
// Metal 一个阶段只能直接绑 16 个采样器、一个函数只能直接绑 8 张可读写纹理（D3D12 都能多得多）：多出来的放进参数缓冲
// （一个接一个的 gpuResourceID，每项 8 字节，按 Resource::more 排；参数缓冲里的没有这么小的上限），像素、计算着色器用这个缓冲槽（顶点缓冲只绑在顶点阶段）
constexpr unsigned DIRECT_SAMPLERS = 16;
constexpr unsigned DIRECT_READ_WRITE_TEXTURES = 8;
constexpr unsigned MORE_SAMPLERS_SLOT = 29;

struct Shader {
    Stage stage = STAGE_PIXEL;
    unsigned major = 6, minor = 0;
    std::string entry;            // 着色器里的函数名
    std::vector<Element> inputs, outputs;
    std::vector<Resource> resources; // 翻出来的 Metal 函数按 slot 收这些资源
    unsigned threads[3] = { 1, 1, 1 }; // 计算着色器一组几个线程
    std::string msl;              // Metal 着色语言源码，入口函数叫 keainie_main
    std::vector<std::string> missing; // 还不会翻的东西，一样一行；不空就别用 msl
    std::vector<HeapView> heap_views; // 着色器从描述符堆里取资源：这几个缓冲槽绑上当前的堆
    // 至少要哪一版 Metal 着色语言（大版本 * 10 + 小版本）。编译时照这个设，不用系统默认的最新版：
    // 苹果的编译器每用到一种纹理类型都要付一笔固定开销，新版更贵（v5-45 量的：同一批游戏着色器平均 3.1 版 198 毫秒、3.2 版 269、默认的 4.1 版 535）。
    // 3.1 有纹理原子和 64 位纹理；带内存序和范围的 atomic_thread_fence 要 3.2
    unsigned msl_version = 31;
    bool writes = false; // 往可读写资源里写（普通的写、原子、计数器）
    // 往资源里写的全是同一种原子操作（0 加、1 与、2 或、3 异或、4 到 7 取小取大）、又不看原值：这里是那一种的号加 1，几次换着次序做，做完都一样。
    // 别的写法（普通的写、比较交换、换、计数器、几种混着）、不写资源的是 0。也读可读写资源的是 0，只有一种读不碍事：取小取大之前先看一眼
    // 要写的那一格，拿它和要写进去的数比，比不过就不写（看到旧的顶多白写一次）
    unsigned commutes = 0;
    bool early = false; // 像素着色器带 [earlydepthstencil]：先测深度模板再跑
    // 几何着色器（DXIL 说明「Geometry Shader」那一串属性）
    unsigned gs_input = 0;        // 输入图元：1 点、2 线、3 三角形（DXIL 的 InputPrimitive；带邻接的还不会）
    unsigned gs_max_vertices = 0; // 最多出几个顶点
    unsigned gs_topology = 0;     // 出什么：1 点列表、3 线条带、5 三角形条带（D3D_PRIMITIVE_TOPOLOGY 的数）
    unsigned gs_instances = 1;    // [instance(n)]：每个图元跑几遍
    // 翻成普通函数（mesh_entry 用）：放进 name_space 里，入口要的资源参数（带 [[...]]）记在 params，函数本身的参数去掉 [[...]]
    bool as_function = false;
    bool layer_from_primitive = false; // 见 Options
    std::string name_space;
    std::vector<std::string> params;
};

struct Options {
    bool function = false;  // 翻成普通函数，不是入口（顶点、几何着色器拼成网格着色器时用）
    std::string name_space; // 放进哪个命名空间
    unsigned first_buffer = 0, first_texture = 0, first_sampler = 0; // 资源的 Metal 号从这里数起（两个着色器拼在一起时不重号）
    // 像素着色器读的层号（SV_RenderTargetArrayIndex）从前面网格着色器每个图元的 klayer 拿，不拿光栅化用的那个：
    // D3D 里层号过了界画到第 0 层，像素着色器读到的还是几何着色器写的数（探针 layers_over、layers_volume_view）
    bool layer_from_primitive = false;
    bool wide_texture_atomics = true; // 这块显卡的纹理上能不能做 64 位的取大、取小
};

// 翻成功答 true；读坏了（不是 DXIL、位码对不上）答 false，error 说为什么
bool translate(const void *bytes, size_t size, Shader &shader, std::string &error, const Options &options = Options());

// 带几何着色器的管线：Metal 没有几何着色器，拿网格着色器做（一个线程组管一个输入图元乘一个几何实例）：
// 线程组里自己按索引从顶点缓冲读顶点（输入布局在建管线时才知道）、调顶点着色器、再调几何着色器，出的三角形条带拆成三角形交给光栅化。
// vs、gs 是按 Options::function 翻的（命名空间 kvs、kgs，gs 的资源号接在 vs 后面）。不会的写进 missing
struct MeshInput {
    std::string semantic;
    unsigned index = 0, format = 0, slot = 0, offset = 0; // 语义编号、DXGI_FORMAT、第几个顶点缓冲（Metal 那边排过的号）、字节
    bool per_instance = false;
    unsigned step = 0;
};
std::string mesh_entry(const Shader &vs, const Shader &gs, const std::vector<MeshInput> &inputs, std::vector<std::string> &missing);
// 网格着色器读顶点缓冲、索引缓冲、画的参数用的缓冲槽（资源用 0 到 15）
constexpr unsigned MESH_VERTEX_SLOT = 16, MESH_VERTEX_SLOTS = 12, MESH_INDEX_SLOT = 28, MESH_DRAW_SLOT = 29;
// 画的时候经 MESH_DRAW_SLOT 交给网格着色器的参数（和 mesh_entry 写出来的 KeainieDraw 一样摆）
struct MeshDraw {
    uint32_t prims, instances, first_instance, indexed; // 一个实例几个输入图元、几个实例
    uint32_t first, index32, strip, layers;             // layers：这个渲染过程一共几层（层号过界当 0，D3D 的规矩；Metal 不管，写出界会把 GPU 卡死）
    int32_t base_vertex;
    uint32_t index_offset;                              // 索引缓冲从第几个字节起
    uint32_t index_size, viewports;                     // 索引缓冲视图几个字节；设了几个视口（视口号过界当 0）
    uint32_t strides[MESH_VERTEX_SLOTS], offsets[MESH_VERTEX_SLOTS];
    uint32_t sizes[MESH_VERTEX_SLOTS];                  // 顶点缓冲视图几个字节：读过了界答 0（D3D 的输入装配就是这样）
};

} // namespace kdxil
